package dev.loma.probe

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper

@SuppressLint("StaticFieldLeak") // เก็บเฉพาะ applicationContext
class Probe private constructor(private val context: Context) {
    val report = Report(context)
    private val handler = Handler(Looper.getMainLooper())

    /** จำลองการรับข้อความจากอีกเครื่อง การเขียนไม่ต้องมีโฟกัส */
    fun writeLater(seconds: Long) {
        report.add("จะเขียนคลิปบอร์ดใน $seconds วินาที")
        handler.postDelayed({
            try {
                context.getSystemService(ClipboardManager::class.java)
                    .setPrimaryClip(ClipData.newPlainText(OWN_LABEL, "สวัสดี Loma 🐬👨‍👩‍👧"))
                report.add("สั่งเขียนแล้ว ลองวางในแอปอื่น")
            } catch (e: Exception) {
                report.add("เขียนไม่ได้: ${e.javaClass.simpleName}")
            }
        }, seconds * 1000)
    }

    companion object {
        @Volatile private var instance: Probe? = null
        fun get(context: Context): Probe = instance ?: synchronized(this) {
            instance ?: Probe(context.applicationContext).also { instance = it }
        }
    }
}
