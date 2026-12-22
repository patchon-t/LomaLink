package dev.loma.android

import android.Manifest
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.loma.core.LomaException
import dev.loma.core.Peer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        SyncService.start(this)
        setContent {
            LomaTheme {
                Surface(Modifier.fillMaxSize()) { App(Loma.get(this)) }
            }
        }
    }
}

@Composable
private fun LomaTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val colors = when {
        Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> darkColorScheme()
        else -> lightColorScheme()
    }
    MaterialTheme(colors, content = content)
}

@Composable
private fun App(loma: Loma) {
    var scanning by rememberSaveable { mutableStateOf(false) }
    var joining by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val camera = rememberLauncherForActivityResult(RequestPermission()) { granted ->
        if (granted) scanning = true else message = "ต้องอนุญาตกล้องเพื่อสแกน QR จับคู่"
    }

    if (scanning) {
        BackHandler { scanning = false }
        Scanner(onCancel = { scanning = false }) { code ->
            scanning = false
            joining = true
            scope.launch {
                message = withContext(Dispatchers.IO) { join(loma, code) }
                joining = false
            }
        }
    } else {
        Home(loma, joining) {
            val allowed = context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
            if (allowed) scanning = true else camera.launch(Manifest.permission.CAMERA)
        }
    }
    message?.let { text ->
        AlertDialog(
            onDismissRequest = { message = null },
            confirmButton = { TextButton({ message = null }) { Text("ตกลง") } },
            text = { Text(text) },
        )
    }
}

private fun join(loma: Loma, code: String): String = try {
    "จับคู่กับ ${loma.join(code)} แล้ว"
} catch (_: LomaException.BadCode) {
    "QR นี้ไม่ใช่รหัสจับคู่ของ Loma"
} catch (_: LomaException.Unreachable) {
    "ต่ออีกเครื่องไม่ได้ เช็กว่าอยู่ Wi-Fi เดียวกัน และไฟร์วอลล์ของคอมพิวเตอร์เปิดพอร์ต 47823"
} catch (_: LomaException) {
    "จับคู่ไม่สำเร็จ QR อาจหมดอายุหรือถูกใช้แล้ว ลองสร้างใหม่ด้วย loma pair"
} catch (_: IllegalStateException) {
    "Loma ยังไม่ทำงาน ปิดแล้วเปิดแอปใหม่"
}

@Composable
private fun Home(loma: Loma, joining: Boolean, onPair: () -> Unit) {
    val state by loma.state.collectAsStateWithLifecycle()
    var removing by remember { mutableStateOf<Peer?>(null) }
    Column(
        Modifier.verticalScroll(rememberScrollState()).safeDrawingPadding().padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Loma", style = MaterialTheme.typography.headlineLarge)
        state.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }

        Text("เครื่องของคุณ", style = MaterialTheme.typography.titleMedium)
        if (state.peers.isEmpty()) {
            Text("ยังไม่มีเครื่องอื่น เปิดเทอร์มินัลบน Ubuntu พิมพ์ loma pair แล้วสแกน QR ที่ขึ้นมา")
        }
        for (peer in state.peers) {
            Card(Modifier.fillMaxWidth()) {
                Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(peer.name, style = MaterialTheme.typography.titleMedium)
                        Text(if (peer.connected) "เชื่อมอยู่" else "กำลังหา")
                    }
                    TextButton({ removing = peer }) { Text("ถอดออก") }
                }
            }
        }
        Button(onPair, Modifier.fillMaxWidth(), enabled = !joining && state.running) {
            if (joining) CircularProgressIndicator(Modifier.padding(end = 12.dp)) else Text("สแกน QR เพื่อจับคู่")
        }

        Setup()
    }
    removing?.let { peer ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("ถอด ${peer.name} ออก?") },
            text = { Text("สองเครื่องจะหยุดใช้คลิปบอร์ดร่วมกัน ต้องสแกน QR ใหม่เพื่อเชื่อมอีกครั้ง") },
            confirmButton = { TextButton({ loma.remove(peer); removing = null }) { Text("ถอดออก") } },
            dismissButton = { TextButton({ removing = null }) { Text("ยกเลิก") } },
        )
    }
}

@Composable
private fun Setup() {
    val context = LocalContext.current
    var check by remember { mutableStateOf(SetupStatus.of(context)) }
    LifecycleResumeEffect(Unit) {
        check = SetupStatus.of(context)
        onPauseOrDispose {}
    }
    val notify = rememberLauncherForActivityResult(RequestPermission()) { check = SetupStatus.of(context) }
    var explain by remember { mutableStateOf(false) }

    Text("ตั้งค่า", style = MaterialTheme.typography.titleMedium)
    Step(
        "ส่งอัตโนมัติเมื่อก๊อป",
        "เปิดบริการช่วยการเข้าถึง \"Loma ส่งอัตโนมัติ\" ถ้าไม่เปิดยังรับข้อความได้ และส่งด้วยปุ่มใน Quick Settings ได้",
        check.watcher,
    ) { explain = true }
    if (Build.VERSION.SDK_INT >= 33) {
        Step("การแจ้งเตือน", "แสดงสถานะการเชื่อมต่อ", check.notifications) {
            notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
    Step(
        "ทำงานเบื้องหลัง",
        "ให้ระบบไม่ปิด Loma เพื่อประหยัดแบตเตอรี่ บน ColorOS ให้เข้าข้อมูลแอป > การใช้แบตเตอรี่ " +
            "แล้วอนุญาตกิจกรรมเบื้องหลังและการเปิดอัตโนมัติด้วย",
        check.battery,
    ) { context.openAppSettings() }

    if (explain) {
        AlertDialog(
            onDismissRequest = { explain = false },
            title = { Text("ก่อนเปิดบริการนี้") },
            text = {
                Text(
                    "Loma ใช้บริการนี้เพื่อรู้ว่าคุณเพิ่งกดคัดลอก โดยดูข้อความบนปุ่มที่กดและข้อความแจ้งเตือนสั้น ๆ " +
                        "แล้วทิ้งทันที ไม่ขอสิทธิ์อ่านเนื้อหาหน้าจอ และข้อความที่ก๊อปจะส่งไปเฉพาะเครื่องที่คุณจับคู่ไว้\n\n" +
                        "แอปธนาคารบางตัวอาจไม่ยอมเปิดขณะเปิดบริการนี้ ปิดได้ทุกเมื่อในหน้าตั้งค่าเดียวกัน",
                )
            },
            confirmButton = {
                TextButton({
                    explain = false
                    context.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                }) { Text("ไปหน้าตั้งค่า") }
            },
            dismissButton = { TextButton({ explain = false }) { Text("ยกเลิก") } },
        )
    }
}

@Composable
private fun Step(title: String, detail: String, done: Boolean, onOpen: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            Text(detail, style = MaterialTheme.typography.bodySmall)
        }
        if (done) Text("เปิดแล้ว") else OutlinedButton(onOpen) { Text("เปิด") }
    }
}

private data class SetupStatus(val watcher: Boolean, val notifications: Boolean, val battery: Boolean) {
    companion object {
        fun of(context: Context): SetupStatus {
            val watcher = ComponentName(context, CopyWatcher::class.java)
            val enabled = Settings.Secure.getString(
                context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            ).orEmpty().split(':').any { ComponentName.unflattenFromString(it) == watcher }
            val notifications = Build.VERSION.SDK_INT < 33 ||
                context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
            val battery = context.getSystemService(PowerManager::class.java)
                .isIgnoringBatteryOptimizations(context.packageName)
            return SetupStatus(enabled, notifications, battery)
        }
    }
}

private fun Context.openAppSettings() =
    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
