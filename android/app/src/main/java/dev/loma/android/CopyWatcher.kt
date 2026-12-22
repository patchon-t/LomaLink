package dev.loma.android

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent

/**
 * จับจังหวะก๊อป แล้วเปิดหน้าต่างล่องหน 1 พิกเซลให้ได้โฟกัสชั่วครู่เพื่ออ่านคลิปบอร์ด
 * ข้อความจากเหตุการณ์ใช้ตัดสินเท่านั้น ห้ามเก็บหรือบันทึก
 */
class CopyWatcher : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val loma by lazy { Loma.get(this) }
    private val windows by lazy { getSystemService(WindowManager::class.java) }
    private var overlay: View? = null
    private var lastCopiedAt = 0L
    private var lastGrabAt = 0L
    private var scheduled = false
    private var retry = false
    private val grab = Runnable { scheduled = false; openOverlay() }
    private val giveUp = Runnable { Log.w(TAG, "overlay got no focus"); closeOverlay() }

    override fun onServiceConnected() = SyncService.start(this)

    override fun onUnbind(intent: Intent?): Boolean {
        handler.removeCallbacksAndMessages(null)
        scheduled = false
        closeOverlay()
        return super.onUnbind(intent)
    }

    override fun onInterrupt() = Unit

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        if (event.isPassword) return
        val kind = when (event.eventType) {
            AccessibilityEvent.TYPE_VIEW_CLICKED -> EventKind.CLICK
            AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> EventKind.WINDOW
            else -> EventKind.MESSAGE
        }
        val labels = event.text.mapNotNull { it?.toString() } + listOfNotNull(event.contentDescription?.toString())
        val signal = detectCopy(kind, event.packageName?.toString(), event.className?.toString(), labels) ?: return
        val now = SystemClock.elapsedRealtime()
        // ระบบแจ้งว่าคัดลอกแล้วตอน Loma วางข้อความเองด้วย ไม่ต้องแย่งโฟกัสเพื่อไปอ่านของตัวเอง
        if (signal != CopySignal.BUTTON && now - loma.lastPasteAt < OWN_PASTE_MS) return
        retry = true
        // การก๊อปครั้งเดียวส่งหลายสัญญาณ อ่านทันทีครั้งแรก แล้วเว้นจังหวะก่อนอ่านซ้ำ
        schedule(maxOf(SETTLE_MS, lastGrabAt + SPACING_MS - now))
    }

    private fun schedule(delay: Long) {
        if (scheduled) return
        scheduled = true
        handler.postDelayed(grab, delay)
    }

    private fun openOverlay() {
        if (overlay != null || getSystemService(KeyguardManager::class.java).isDeviceLocked) return
        lastGrabAt = SystemClock.elapsedRealtime()
        val view = object : View(this) {
            private var done = false
            override fun onWindowFocusChanged(hasFocus: Boolean) {
                super.onWindowFocusChanged(hasFocus)
                if (!hasFocus || done) return
                done = true
                onFocused()
                // ปิดนอก callback เพราะกำลังอยู่ระหว่างส่งเหตุการณ์ของหน้าต่างนี้
                handler.post(::closeOverlay)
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
            windows.addView(view, params)
            overlay = view
            handler.postDelayed(giveUp, FOCUS_TIMEOUT_MS)
        } catch (e: RuntimeException) {
            Log.w(TAG, "overlay failed: ${e.javaClass.simpleName}")
        }
    }

    private fun onFocused() {
        try {
            val copiedAt = getSystemService(ClipboardManager::class.java).primaryClipDescription?.timestamp ?: return
            if (copiedAt == lastCopiedAt) {
                // กดปุ่มคัดลอกแล้วแต่แอปยังเขียนคลิปบอร์ดไม่เสร็จ ลองอีกครั้งเดียว
                if (retry) {
                    retry = false
                    schedule(SPACING_MS)
                }
                return
            }
            lastCopiedAt = copiedAt
            retry = false
            val result = loma.sendCurrentClip()
            Log.i(TAG, "copy handled: $result after ${System.currentTimeMillis() - copiedAt} ms")
        } catch (e: RuntimeException) {
            Log.w(TAG, "read failed: ${e.javaClass.simpleName}")
        }
    }

    private fun closeOverlay() {
        handler.removeCallbacks(giveUp)
        overlay?.let { windows.removeViewImmediate(it) }
        overlay = null
    }

    private companion object {
        const val TAG = "Loma"
        const val SETTLE_MS = 30L
        const val SPACING_MS = 400L
        const val OWN_PASTE_MS = 1000L
        const val FOCUS_TIMEOUT_MS = 1000L
    }
}
