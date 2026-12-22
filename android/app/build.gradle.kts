import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.loma.android"
    compileSdk = 36
    ndkVersion = "29.0.14206865"
    defaultConfig {
        applicationId = "dev.loma.android"
        minSdk = 30
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.isIncludeAndroidResources = true }
}

kotlin { compilerOptions { jvmTarget.set(JvmTarget.JVM_17) } }

// ---- แกนกลาง Rust: คอมไพล์และสร้างตัวเชื่อม Kotlin ทุกครั้งที่ build ----

val repo = rootDir.parentFile
val rustSources = fileTree(repo) { include("Cargo.*", "crates/**"); exclude("**/target/**") }

abstract class CargoTask @Inject constructor(private val exec: ExecOperations, private val files: FileSystemOperations) :
    DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val repo: DirectoryProperty
    @get:OutputDirectory abstract val output: DirectoryProperty

    protected fun cargo(vararg args: String, env: Map<String, String> = emptyMap()) {
        exec.exec {
            workingDir = repo.get().asFile
            environment(env)
            commandLine("cargo", *args)
        }
    }

    protected fun collect(from: String, into: String) {
        files.copy { from(repo.file(from)); into(output.dir(into)) }
    }
}

abstract class RustAndroid @Inject constructor(e: ExecOperations, f: FileSystemOperations) : CargoTask(e, f) {
    @get:Input abstract val linker: Property<String>

    @TaskAction fun build() {
        cargo(
            "build", "--release", "-p", "loma-ffi", "--lib", "--target", "aarch64-linux-android",
            env = mapOf(
                "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" to linker.get(),
                // Android รุ่นใหม่บางเครื่องใช้หน้าหน่วยความจำ 16 KB
                "CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS" to "-Clink-arg=-Wl,-z,max-page-size=16384 -Cstrip=symbols",
            ),
        )
        collect("target/aarch64-linux-android/release/libloma_ffi.so", "arm64-v8a")
    }
}

/** สร้างตัวเชื่อมจากไลบรารีของเครื่องที่ build ซึ่งใช้รันเทสต์ด้วย */
abstract class RustBindings @Inject constructor(e: ExecOperations, f: FileSystemOperations) : CargoTask(e, f) {
    @TaskAction fun build() {
        cargo("build", "-p", "loma-ffi", "--lib")
        cargo(
            "run", "-q", "-p", "loma-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
            "generate", "--library", "target/debug/libloma_ffi.so", "--language", "kotlin", "--no-format",
            "--out-dir", output.get().asFile.path,
        )
    }
}

val rustAndroid = tasks.register<RustAndroid>("rustAndroid") {
    sources.from(rustSources)
    repo = project.rootDir.parentFile
    linker = provider {
        android.ndkDirectory.resolve("toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android30-clang").path
    }
}
val rustBindings = tasks.register<RustBindings>("rustBindings") {
    sources.from(rustSources)
    repo = project.rootDir.parentFile
    mustRunAfter(rustAndroid) // cargo ล็อกโฟลเดอร์ target อยู่แล้ว
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(rustAndroid, RustAndroid::output)
        variant.sources.java?.addGeneratedSourceDirectory(rustBindings, RustBindings::output)
    }
}

tasks.withType<Test>().configureEach {
    dependsOn(rustBindings)
    systemProperty("jna.library.path", repo.resolve("target/debug").path)
    systemProperty("robolectric.graphicsMode", "NATIVE")
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.camera:camera-camera2:1.5.0")
    implementation("androidx.camera:camera-lifecycle:1.5.0")
    implementation("androidx.camera:camera-view:1.5.0")
    implementation("com.google.zxing:core:3.5.3")
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    testImplementation("junit:junit:4.13.2")
    testImplementation("net.java.dev.jna:jna:5.19.1")
    testImplementation("org.robolectric:robolectric:4.16")
    testImplementation("androidx.test:core:1.7.0")
}
