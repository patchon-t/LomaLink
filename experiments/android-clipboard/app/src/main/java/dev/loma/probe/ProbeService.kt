package dev.loma.probe

import android.content.ClipData
import android.content.ClipDescription
import android.content.IOnPrimaryClipChangedListener
import android.os.Bundle
import android.os.Process
import kotlin.system.exitProcess

/** รันในโปรเซสสิทธิ์ shell ที่ Shizuku เปิดให้ ส่งกลับเฉพาะข้อมูลกำกับ ไม่ส่งเนื้อหา */
class ProbeService : IProbeService.Stub() {
    private val clipboard by lazy { HiddenClipboard() }
    private var listener: IOnPrimaryClipChangedListener? = null

    override fun destroy() {
        unwatch()
        exitProcess(0)
    }

    override fun uid(): Int = Process.myUid()

    override fun read(expected: String?): Bundle = inspect(expected)

    override fun write(text: String) = guarded {
        clipboard.write(ClipData.newPlainText("loma-probe", text))
    }

    @Synchronized
    override fun watch(callback: IProbeCallback) = guarded {
        unwatch()
        val l = object : IOnPrimaryClipChangedListener.Stub() {
            override fun dispatchPrimaryClipChanged() {
                try {
                    callback.onClip(inspect(null))
                } catch (_: android.os.RemoteException) {
                    // แอปถูกปิดไปแล้ว
                }
            }
        }
        clipboard.addListener(l)
        listener = l
    }

    @Synchronized
    override fun unwatch() {
        listener?.let { runCatching { clipboard.removeListener(it) } }
        listener = null
    }

    private fun inspect(expected: String?): Bundle = Bundle().apply {
        try {
            val d = clipboard.description()
            putBoolean("hasDescription", d != null)
            if (d == null) return@apply
            putLong("ageMs", System.currentTimeMillis() - d.timestamp)
            // ตรวจเครื่องหมายก่อน ถ้าเป็นความลับจะไม่อ่านเนื้อหาเลย
            if (d.isSensitive()) {
                putBoolean("sensitive", true)
                return@apply
            }
            val clip = clipboard.read()
            putBoolean("hasClip", clip != null)
            val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
            putInt("chars", text?.length ?: -1)
            if (expected != null) putBoolean("matches", text == expected)
        } catch (e: Throwable) {
            putString("error", describe(e))
        }
    }

    /** Binder ส่งข้าม exception ได้แค่บางชนิด จึงแปลงให้แอปเห็นสาเหตุ */
    private fun guarded(block: () -> Unit) {
        try {
            block()
        } catch (e: Throwable) {
            throw IllegalStateException(describe(e))
        }
    }

    private fun describe(e: Throwable) = "${e.javaClass.simpleName}: ${e.message?.take(200)}"
}

internal fun ClipDescription.isSensitive(): Boolean =
    extras?.getBoolean("android.content.extra.IS_SENSITIVE", false) == true
