// คลาสหลอกสำหรับตอนคอมไพล์เท่านั้น ตอนรันจะใช้คลาสจริงของ Android
plugins { id("com.android.library") }
android {
    namespace = "dev.loma.hidden"
    compileSdk = 36
    defaultConfig { minSdk = 30 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
