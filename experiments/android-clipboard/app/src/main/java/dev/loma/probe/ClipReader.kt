package dev.loma.probe

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Bundle

const val OWN_LABEL = "loma-probe"

/** อ่านด้วย API ปกติ ต้องเรียกตอนหน้าต่างของแอปได้โฟกัส คืนเฉพาะข้อมูลกำกับ */
fun readClipboard(context: Context): Bundle = Bundle().apply {
    try {
        val manager = context.getSystemService(ClipboardManager::class.java)
        val d = manager.primaryClipDescription
        putBoolean("hasDescription", d != null)
        if (d == null) return@apply
        putLong("copiedAt", d.timestamp)
        putLong("ageMs", System.currentTimeMillis() - d.timestamp)
        putBoolean("own", d.label == OWN_LABEL)
        // ตรวจเครื่องหมายก่อน ถ้าเป็นความลับจะไม่อ่านเนื้อหาเลย
        if (d.isSensitive()) {
            putBoolean("sensitive", true)
            return@apply
        }
        val clip = manager.primaryClip
        putBoolean("hasClip", clip != null)
        putInt("chars", clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.length ?: -1)
    } catch (e: Exception) {
        putString("error", e.javaClass.simpleName)
    }
}

internal fun ClipDescription.isSensitive(): Boolean =
    extras?.getBoolean("android.content.extra.IS_SENSITIVE", false) == true
