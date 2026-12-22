package dev.loma.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.os.PersistableBundle
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import com.google.zxing.BarcodeFormat
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.qrcode.QRCodeWriter
import dev.loma.core.LomaListener
import dev.loma.core.LomaNode
import dev.loma.core.generateIdentity
import java.io.File
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

private const val THAI = "สวัสดีครับ 🐬👨‍👩‍👧"

/** แทน Keystore ซึ่งไม่มีใน JVM */
private object FakeVault : Vault {
    override fun seal(plain: ByteArray) = plain.map { (it.toInt() xor 0x55).toByte() }.toByteArray()
    override fun open(sealed: ByteArray) = seal(sealed)
}

/** เครื่องอีกฝั่ง ใช้แกนกลาง Rust ตัวจริง */
private class OtherDevice : LomaListener {
    val received = LinkedBlockingQueue<String>()
    val node = LomaNode.start(generateIdentity(), ByteArray(0), "Ubuntu", this)
    override fun onClipboard(text: String) { received.add(text) }
    override fun onPodChanged(pod: ByteArray) = Unit
    override fun onPeersChanged() = Unit
}

/** รันแอปบน JVM กับแกนกลาง Rust ที่คอมไพล์สำหรับเครื่องนี้ ผ่านเครือข่ายจริง */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "th-w400dp-h880dp-xhdpi")
class LomaTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val clipboard = context.getSystemService(ClipboardManager::class.java)
    private val dir = File(context.filesDir, "test").apply { mkdirs() }
    private val loma = Loma(context, Store(dir, FakeVault))
    private val other = OtherDevice()

    @Before fun install() {
        Loma.replaceForTest(loma)
        loma.start()
        assertNull(loma.state.value.error)
    }

    @After fun close() {
        loma.stop()
        other.node.close()
        Loma.replaceForTest(null)
    }

    private fun until(what: String, condition: () -> Boolean) {
        repeat(500) {
            shadowOf(Looper.getMainLooper()).idle()
            if (condition()) return
            Thread.sleep(10)
        }
        throw AssertionError("timed out: $what")
    }

    private fun pair() {
        assertEquals("Ubuntu", loma.join(other.node.invite()))
        until("connected") { loma.state.value.peers.any { it.connected } }
    }

    @Test fun syncsBothWaysAndSkipsSecrets() {
        clipboard.setPrimaryClip(ClipData.newPlainText("", "ก่อนจับคู่"))
        assertEquals(SendResult.QUEUED, loma.sendCurrentClip())
        pair()
        assertEquals("ก่อนจับคู่", other.received.poll(5, TimeUnit.SECONDS))

        clipboard.setPrimaryClip(ClipData.newPlainText("", THAI))
        assertEquals(SendResult.SENT, loma.sendCurrentClip())
        assertEquals(THAI, other.received.poll(5, TimeUnit.SECONDS))

        other.node.copied("ตอบ $THAI", false)
        until("paste") { clipboard.primaryClip?.getItemAt(0)?.text == "ตอบ $THAI" }
        assertEquals(SendResult.ALREADY, loma.sendCurrentClip())

        val secret = ClipData.newPlainText("", "รหัสผ่าน")
        secret.description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
        clipboard.setPrimaryClip(secret)
        assertEquals(SendResult.SENSITIVE, loma.sendCurrentClip())
        assertNull(other.received.poll(500, TimeUnit.MILLISECONDS))
    }

    @Test fun reconnectsAfterRestart() {
        pair()
        loma.stop()
        loma.start()
        until("reconnected") { loma.state.value.peers.any { it.connected } }
        loma.remove(loma.state.value.peers.single())
        until("removed") { loma.state.value.peers.isEmpty() }
    }

    @Test fun identityIsKeptAndSealed() {
        val store = Store(File(dir, "s").apply { mkdirs() }, FakeVault)
        val first = store.identity(::generateIdentity)
        assertArrayEquals(first, store.identity { throw AssertionError("must not regenerate") })
        assertTrue(!File(dir, "s/identity").readBytes().contentEquals(first))
    }

    @Test fun screenAndServiceOpen() {
        pair()
        val service = Robolectric.buildService(SyncService::class.java).create()
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                shadowOf(Looper.getMainLooper()).idle()
                val root = activity.window.decorView
                assertTrue(root.width > 0)
                val picture = Bitmap.createBitmap(root.width, root.height, Bitmap.Config.ARGB_8888)
                root.draw(Canvas(picture))
                val out = File("build/screenshots/home.png").apply { parentFile!!.mkdirs() }
                out.outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
        service.destroy()
    }

    @Test fun readsNormalAndInvertedQr() {
        val code = other.node.invite()
        val matrix = QRCodeWriter().encode(code, BarcodeFormat.QR_CODE, 400, 400)
        for ((dark, light) in listOf(0x000000 to 0xFFFFFF, 0xFFFFFF to 0x000000)) {
            val pixels = IntArray(400 * 400) { if (matrix[it % 400, it / 400]) dark else light }
            assertEquals(code, decodeQr(RGBLuminanceSource(400, 400, pixels)))
        }
    }
}
