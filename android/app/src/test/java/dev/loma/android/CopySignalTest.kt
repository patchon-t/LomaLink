package dev.loma.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CopySignalTest {
    private fun click(vararg s: String) = detectCopy(EventKind.CLICK, "any.app", "android.widget.Button", s.toList())

    @Test fun thaiAndEnglishButtons() {
        for (label in listOf("คัดลอก", "Copy", " CUT ", "คัดลอกลิงก์")) assertEquals(label, CopySignal.BUTTON, click(label))
    }

    @Test fun ordinaryClicksIgnored() {
        assertNull(click("ส่ง"))
        assertNull(click("ตัดสินใจ"))
        assertNull(click("copyright"))
        assertNull(click())
    }

    @Test fun systemOverlayOnlyFromSystemUi() {
        val cls = "com.android.systemui.clipboardoverlay.ClipboardOverlayWindow"
        assertEquals(CopySignal.SYSTEM_UI, detectCopy(EventKind.WINDOW, "com.android.systemui", cls, emptyList()))
        assertNull(detectCopy(EventKind.WINDOW, "other.app", cls, emptyList()))
        assertNull(detectCopy(EventKind.WINDOW, "com.android.systemui", "NotificationShade", emptyList()))
    }

    @Test fun toastMessages() {
        assertEquals(CopySignal.MESSAGE, detectCopy(EventKind.MESSAGE, "a", null, listOf("คัดลอกแล้ว")))
        assertEquals(CopySignal.MESSAGE, detectCopy(EventKind.MESSAGE, "a", null, listOf("Copied to clipboard")))
        assertNull(detectCopy(EventKind.MESSAGE, "a", null, listOf("บันทึกแล้ว")))
    }

    @Test fun longContentIgnored() =
        assertNull(detectCopy(EventKind.MESSAGE, "a", null, listOf("copied " + "x".repeat(100))))
}
