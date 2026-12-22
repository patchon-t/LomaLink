package dev.loma.probe

import android.app.Activity
import android.widget.Toast

/** ทางสำรอง: หน้าต่างโปร่งใส อ่านทันทีที่ได้โฟกัสแล้วปิดตัวเอง ไม่ต้องใช้สิทธิ์พิเศษ */
class GrabActivity : Activity() {
    private var done = false

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        val summary = readClipboard(this).summary()
        Probe.get(this).report.add("ปุ่ม Quick Settings: $summary")
        Toast.makeText(applicationContext, summary, Toast.LENGTH_SHORT).show()
        finish()
    }
}
