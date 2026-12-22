package dev.loma.probe

import android.app.Activity
import android.content.ClipboardManager
import android.os.Bundle
import android.widget.Toast

/** หน้าต่างโปร่งใส อ่านคลิปบอร์ดทันทีที่ได้โฟกัสแล้วปิดตัวเอง ไม่ใช้ Shizuku */
class GrabActivity : Activity() {
    private var done = false

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        val manager = getSystemService(ClipboardManager::class.java)
        val description = manager.primaryClipDescription
        val result = Bundle().apply {
            putBoolean("hasDescription", description != null)
            if (description != null) {
                putLong("ageMs", System.currentTimeMillis() - description.timestamp)
                if (description.isSensitive()) {
                    putBoolean("sensitive", true)
                } else {
                    val clip = manager.primaryClip
                    putBoolean("hasClip", clip != null)
                    putInt("chars", clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.length ?: -1)
                }
            }
        }
        val summary = result.summary()
        Probe.get(this).report.add("ปุ่ม Quick Settings: $summary")
        Toast.makeText(applicationContext, summary, Toast.LENGTH_SHORT).show()
        finish()
    }
}
