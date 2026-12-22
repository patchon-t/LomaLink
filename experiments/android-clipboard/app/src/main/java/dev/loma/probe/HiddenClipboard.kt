package dev.loma.probe

import android.content.ClipData
import android.content.ClipDescription
import android.content.IOnPrimaryClipChangedListener
import android.os.IBinder
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method

/**
 * เรียก IClipboard ตรง ๆ จากโปรเซส shell
 * จับคู่อาร์กิวเมนต์ตามชนิด เพราะลำดับพารามิเตอร์ต่างกันตามรุ่น Android และผู้ผลิต
 */
class HiddenClipboard {
    private val service: Any = run {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "clipboard") as IBinder
        Class.forName("android.content.IClipboard\$Stub")
            .getMethod("asInterface", IBinder::class.java)
            .invoke(null, binder)!!
    }

    fun description(): ClipDescription? = call("getPrimaryClipDescription") as ClipDescription?
    fun read(): ClipData? = call("getPrimaryClip") as ClipData?
    fun write(clip: ClipData) { call("setPrimaryClip", clip) }
    fun addListener(l: IOnPrimaryClipChangedListener) { call("addPrimaryClipChangedListener", l) }
    fun removeListener(l: IOnPrimaryClipChangedListener) { call("removePrimaryClipChangedListener", l) }

    private fun call(name: String, payload: Any? = null): Any? {
        val method: Method = Class.forName("android.content.IClipboard").methods.firstOrNull { it.name == name }
            ?: throw NoSuchMethodException(name)
        try {
            return method.invoke(service, *buildArgs(method.parameterTypes, SHELL_PACKAGE, payload))
        } catch (e: InvocationTargetException) {
            throw e.targetException
        }
    }

    companion object {
        const val SHELL_PACKAGE = "com.android.shell"
    }
}

/** String ตัวแรกคือชื่อแพ็กเกจ ตัวถัดไปคือ attribution (null), int ทุกตัวเป็น 0 (ผู้ใช้หลัก / จอหลัก) */
internal fun buildArgs(types: Array<Class<*>>, pkg: String, payload: Any?): Array<Any?> {
    var pkgUsed = false
    var payloadUsed = payload == null
    val args = Array<Any?>(types.size) { i ->
        val t = types[i]
        when {
            t == String::class.java -> if (pkgUsed) null else pkg.also { pkgUsed = true }
            t == Int::class.javaPrimitiveType -> 0
            t == Boolean::class.javaPrimitiveType -> false
            !payloadUsed && t.isInstance(payload) -> payload.also { payloadUsed = true }
            else -> throw IllegalArgumentException("ไม่รู้จักพารามิเตอร์ชนิด ${t.name}")
        }
    }
    require(payloadUsed) { "ไม่มีช่องสำหรับข้อมูลที่จะส่ง" }
    return args
}
