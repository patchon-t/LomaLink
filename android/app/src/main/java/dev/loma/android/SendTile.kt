package dev.loma.android

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.TileService
import android.widget.Toast

/** ทางสำรองเมื่อไม่ได้เปิดบริการช่วยการเข้าถึง ปุ่มอ่านคลิปบอร์ดเองไม่ได้ จึงเปิด GrabActivity แทน */
class SendTile : TileService() {
    @SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        SyncService.start(this)
        val intent = Intent(this, GrabActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 1, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}

/** หน้าต่างโปร่งใส ส่งทันทีที่ได้โฟกัสแล้วปิดตัวเอง */
class GrabActivity : Activity() {
    private var done = false

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        Toast.makeText(applicationContext, Loma.get(this).sendCurrentClip().message, Toast.LENGTH_SHORT).show()
        finish()
    }
}
