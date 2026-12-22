package dev.loma.android

import android.annotation.SuppressLint
import android.app.Application
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import dev.loma.core.CopyOutcome
import dev.loma.core.LomaListener
import dev.loma.core.LomaNode
import dev.loma.core.Peer
import dev.loma.core.generateIdentity
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

class LomaApp : Application()

data class LomaState(val running: Boolean = false, val peers: List<Peer> = emptyList(), val error: String? = null)

/** ผลของการส่งหนึ่งครั้ง ไม่มีเนื้อหา */
enum class SendResult(val message: String) {
    SENT("ส่งแล้ว"),
    QUEUED("ยังไม่มีเครื่องเชื่อมอยู่ จะส่งเมื่อเชื่อมได้"),
    SENSITIVE("เป็นข้อความลับ จึงไม่ส่ง"),
    TOO_LARGE("ข้อความยาวเกิน 256 KB"),
    NOTHING("ไม่มีข้อความให้ส่ง"),
    ALREADY("ข้อความนี้ส่งไปแล้ว"),
    STOPPED("Loma ยังไม่ทำงาน"),
}

/** ศูนย์กลางของแอป เชื่อมคลิปบอร์ดของเครื่องกับแกนกลาง ห้ามเขียนเนื้อหาคลิปบอร์ดลง log */
@SuppressLint("StaticFieldLeak") // เก็บเฉพาะ applicationContext
class Loma internal constructor(private val context: Context, private val store: Store) {
    private val main = Handler(Looper.getMainLooper())
    private val clipboard = context.getSystemService(ClipboardManager::class.java)
    private val _state = MutableStateFlow(LomaState())
    val state: StateFlow<LomaState> = _state

    @Volatile private var node: LomaNode? = null
    @Volatile var lastPasteAt = 0L
        private set

    /** Wi-Fi จะทิ้งแพ็กเก็ต mDNS ถ้าไม่ถือ lock นี้ ถือเฉพาะตอนหาเครื่องเพื่อประหยัดแบตเตอรี่ */
    private val multicast = context.getSystemService(WifiManager::class.java)
        .createMulticastLock("loma-sonar").apply { setReferenceCounted(false) }

    private val listener = object : LomaListener {
        override fun onClipboard(text: String) {
            main.post { paste(text) }
        }

        override fun onPodChanged(pod: ByteArray) {
            try {
                store.pod = pod
            } catch (e: Exception) {
                Log.e(TAG, "could not save pod: ${e.javaClass.simpleName}")
            }
        }

        override fun onPeersChanged() {
            main.post(::refresh)
        }
    }

    /** เรียกจากเธรดหลัก เรียกซ้ำได้ */
    fun start() {
        if (node != null) return
        multicast.acquire()
        try {
            node = LomaNode.start(store.identity(::generateIdentity), store.pod, deviceName(), listener)
            refresh()
        } catch (e: Exception) {
            multicast.release()
            Log.e(TAG, "start failed: ${e.javaClass.simpleName}")
            _state.value = LomaState(error = "เริ่มทำงานไม่ได้ (${e.javaClass.simpleName})")
        }
    }

    fun stop() {
        node?.close()
        node = null
        multicast.release()
        _state.value = LomaState()
    }

    /** ใช้เวลาได้หลายวินาที ห้ามเรียกจากเธรดหลัก */
    fun join(code: String): String = (node ?: error("not running")).join(code)

    internal fun invite(): String = (node ?: error("not running")).invite()

    fun remove(peer: Peer) {
        node?.removePeer(peer.id)
    }

    fun networkChanged() {
        node?.networkChanged()
    }

    /** เรียกเมื่อแอปได้โฟกัสเท่านั้น ไม่งั้น Android ไม่ให้อ่าน */
    fun sendCurrentClip(): SendResult {
        val node = node ?: return SendResult.STOPPED
        val description = clipboard.primaryClipDescription ?: return SendResult.NOTHING
        // ตรวจเครื่องหมายก่อน ถ้าเป็นความลับจะไม่อ่านเนื้อหาเลย
        if (description.isSensitive()) return SendResult.SENSITIVE
        if (description.label == CLIP_LABEL) return SendResult.ALREADY
        val text = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
            ?: return SendResult.NOTHING
        return when (node.copied(text, false)) {
            CopyOutcome.SHARED -> if (_state.value.peers.any { it.connected }) SendResult.SENT else SendResult.QUEUED
            CopyOutcome.SENSITIVE -> SendResult.SENSITIVE
            CopyOutcome.EMPTY -> SendResult.NOTHING
            CopyOutcome.TOO_LARGE -> SendResult.TOO_LARGE
            CopyOutcome.DUPLICATE -> SendResult.ALREADY
        }
    }

    private fun paste(text: String) {
        lastPasteAt = SystemClock.elapsedRealtime()
        try {
            clipboard.setPrimaryClip(ClipData.newPlainText(CLIP_LABEL, text))
        } catch (e: RuntimeException) {
            Log.e(TAG, "could not set clipboard: ${e.javaClass.simpleName}")
        }
    }

    private fun refresh() {
        val peers = node?.peers() ?: return
        _state.value = LomaState(running = true, peers = peers)
        if (peers.all { it.connected } && peers.isNotEmpty()) multicast.release() else multicast.acquire()
    }

    private fun deviceName(): String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL ?: "Android"

    companion object {
        private const val TAG = "Loma"
        const val CLIP_LABEL = "Loma"

        @Volatile private var instance: Loma? = null

        fun get(context: Context): Loma = instance ?: synchronized(this) {
            val app = context.applicationContext
            instance ?: Loma(app, Store(app.filesDir, KeystoreVault())).also { instance = it }
        }

        internal fun replaceForTest(loma: Loma?) {
            instance = loma
        }
    }
}

internal fun ClipDescription.isSensitive(): Boolean =
    extras?.getBoolean("android.content.extra.IS_SENSITIVE", false) == true
