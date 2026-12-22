package dev.loma.probe

/** เหตุการณ์แบบไหนที่น่าจะแปลว่าเพิ่งก๊อป เป็นแค่การเดา ตัวยืนยันจริงคือเวลาของคลิปบอร์ด */
enum class CopySignal(val label: String) {
    BUTTON("ปุ่มคัดลอก"),
    SYSTEM_UI("แถบคลิปบอร์ดของระบบ"),
    MESSAGE("ข้อความว่าคัดลอกแล้ว"),
}

enum class EventKind { CLICK, WINDOW, MESSAGE }

private const val MAX_LABEL = 60 // ป้ายปุ่มสั้นเสมอ ข้อความยาวคือเนื้อหา ไม่ต้องดู
private val buttonWords = setOf(
    "คัดลอก", "ก๊อปปี้", "ก็อปปี้", "สำเนา", "ตัด", "คัดลอกลิงก์", "คัดลอกข้อความ",
    "copy", "cut", "copy link", "copy text", "copy all",
)
private val messageWords = listOf("คัดลอก", "คลิปบอร์ด", "copied", "clipboard")

/** ใช้ข้อความเพื่อตัดสินเท่านั้น ห้ามเก็บหรือบันทึก */
fun detectCopy(kind: EventKind, pkg: String?, className: String?, labels: List<String>): CopySignal? {
    val short = labels.map { it.trim().lowercase() }.filter { it.isNotEmpty() && it.length <= MAX_LABEL }
    return when (kind) {
        EventKind.CLICK -> CopySignal.BUTTON.takeIf { short.any(buttonWords::contains) }
        EventKind.WINDOW -> CopySignal.SYSTEM_UI.takeIf {
            pkg == "com.android.systemui" &&
                (className.orEmpty().contains("clipboard", ignoreCase = true) || short.any(::mentionsCopy))
        }
        EventKind.MESSAGE -> CopySignal.MESSAGE.takeIf { short.any(::mentionsCopy) }
    }
}

private fun mentionsCopy(text: String) = messageWords.any(text::contains)
