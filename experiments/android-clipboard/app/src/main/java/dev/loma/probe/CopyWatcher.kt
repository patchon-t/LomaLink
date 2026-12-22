package dev.loma.probe

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent

/**
 * จับจังหวะก๊อป แล้วเปิดหน้าต่างล่องหน 1 พิกเซลให้ได้โฟกัสชั่วครู่เพื่ออ่านคลิปบอร์ด
 * ห้ามบันทึกข้อความจากเหตุการณ์
 */
class CopyWatcher : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val report by lazy { Probe.get(this).report }
    private var overlay: View? = null
    private var lastCopiedAt = 0L
    private var pending: CopySignal? = null
    private val grab = Runnable { grabNow() }
    private val giveUp = Runnable {
        report.add("เปิดหน้าต่างแล้วไม่ได้โฟกัสใน $FOCUS_TIMEOUT_MS ms")
        closeOverlay()
    }

    override fun onServiceConnected() = report.add("บริการช่วยการเข้าถึงเริ่มทำงาน")

    override fun onUnbind(intent: Intent?): Boolean {
        report.add("บริการช่วยการเข้าถึงหยุด")
        handler.removeCallbacksAndMessages(null)
        closeOverlay()
        return super.onUnbind(intent)
    }

    override fun onInterrupt() = Unit

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        if (event.isPassword || event.packageName == packageName) return
        val kind = when (event.eventType) {
            AccessibilityEvent.TYPE_VIEW_CLICKED -> EventKind.CLICK
            AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> EventKind.WINDOW
            else -> EventKind.MESSAGE
        }
        val labels = event.text.mapNotNull { it?.toString() } + listOfNotNull(event.contentDescription?.toString())
        val signal = detectCopy(kind, event.packageName?.toString(), event.className?.toString(), labels) ?: return
        // หลายสัญญาณมาติดกันจากการก๊อปครั้งเดียว รวมให้เหลือครั้งเดียว และรอให้แอปเขียนคลิปบอร์ดเสร็จ
        pending = signal
        handler.removeCallbacks(grab)
        handler.postDelayed(grab, SETTLE_MS)
    }

    private fun grabNow() {
        val signal = pending ?: return
        if (overlay != null || getSystemService(KeyguardManager::class.java).isDeviceLocked) return
        val openedAt = SystemClock.elapsedRealtime()
        val view = object : View(this) {
            private var done = false
            override fun onWindowFocusChanged(hasFocus: Boolean) {
                super.onWindowFocusChanged(hasFocus)
                if (!hasFocus || done) return
                done = true
                val result = readClipboard(this@CopyWatcher)
                // ปิดนอก callback เพราะกำลังอยู่ระหว่างส่งเหตุการณ์ของหน้าต่างนี้
                handler.post { closeOverlay() }
                val copiedAt = result.getLong("copiedAt")
                if (copiedAt != 0L && copiedAt == lastCopiedAt) return
                lastCopiedAt = copiedAt
                val held = SystemClock.elapsedRealtime() - openedAt
                report.add("จับได้จาก${signal.label}: ${result.summary()}, ใช้หน้าต่าง $held ms")
            }
        }
        val params = WindowManager.LayoutParams(
            1, 1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
                WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM, // ไม่ให้แป้นพิมพ์หุบ
            PixelFormat.TRANSLUCENT,
        ).apply { title = "loma-clipboard" }
        try {
            getSystemService(WindowManager::class.java).addView(view, params)
            overlay = view
            handler.postDelayed(giveUp, FOCUS_TIMEOUT_MS)
        } catch (e: RuntimeException) {
            report.add("เปิดหน้าต่างไม่ได้: ${e.javaClass.simpleName}")
        }
    }

    private fun closeOverlay() {
        handler.removeCallbacks(giveUp)
        overlay?.let { getSystemService(WindowManager::class.java).removeViewImmediate(it) }
        overlay = null
    }

    private companion object {
        const val SETTLE_MS = 150L
        const val FOCUS_TIMEOUT_MS = 1000L
    }
}
