package dev.loma.probe

import android.app.KeyguardManager
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** บันทึกผลทดลอง เก็บเฉพาะเวลา สถานะ และจำนวนตัวอักษร ห้ามใส่เนื้อหาคลิปบอร์ด */
class Report(private val context: Context) {
    private val file = File(context.filesDir, "report.txt")
    @Volatile var onChange: (() -> Unit)? = null
    @Volatile var appVisible = false

    @Synchronized
    fun add(message: String) {
        val time = SimpleDateFormat("MM-dd HH:mm:ss.SSS", Locale.US).format(Date())
        file.appendText("$time [${state()}] $message\n")
        onChange?.invoke()
    }

    @Synchronized fun text(): String = if (file.exists()) file.readText() else ""

    @Synchronized
    fun clear() {
        file.delete()
        onChange?.invoke()
    }

    fun header() = "${Build.MANUFACTURER} ${Build.MODEL} | Android ${Build.VERSION.RELEASE} " +
        "(SDK ${Build.VERSION.SDK_INT}) | ${Build.DISPLAY}"

    private fun state(): String {
        val screen = context.getSystemService(PowerManager::class.java).isInteractive
        val locked = context.getSystemService(KeyguardManager::class.java).isDeviceLocked
        return listOf(
            if (appVisible) "หน้าแอป" else "เบื้องหลัง",
            if (screen) "จอเปิด" else "จอปิด",
            if (locked) "ล็อก" else "ปลดล็อก",
        ).joinToString(",")
    }
}

internal fun Bundle.summary(): String {
    getString("error")?.let { return "ล้มเหลว: $it" }
    if (!getBoolean("hasDescription")) return "อ่านไม่ได้ (คลิปบอร์ดว่างหรือถูกปฏิเสธ)"
    val age = "หลังก๊อป ${getLong("ageMs")} ms"
    if (getBoolean("sensitive")) return "ข้อความลับ ข้ามโดยไม่อ่าน ($age)"
    if (!getBoolean("hasClip")) return "เห็นข้อมูลกำกับแต่อ่านเนื้อหาไม่ได้"
    val chars = getInt("chars")
    val match = if (containsKey("matches")) ", ตรงกัน=${getBoolean("matches")}" else ""
    return if (chars < 0) "อ่านได้ แต่ไม่ใช่ข้อความ" else "อ่านได้ $chars ตัวอักษร ($age)$match"
}
