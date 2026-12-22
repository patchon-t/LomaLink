package dev.loma.probe

import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.IBinder
import rikka.shizuku.Shizuku
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** ตัวกลางเดียวของแอป ดูแลการต่อกับ Shizuku และต่อใหม่เมื่อ Shizuku กลับมา */
@SuppressLint("StaticFieldLeak") // เก็บเฉพาะ applicationContext
class Probe private constructor(context: Context) {
    val report = Report(context)
    private val worker = Executors.newSingleThreadScheduledExecutor()
    @Volatile private var service: IProbeService? = null
    @Volatile private var watching = false

    private val args = Shizuku.UserServiceArgs(ComponentName(context, ProbeService::class.java))
        .daemon(false)
        .processNameSuffix("probe")
        .tag("probe")
        .debuggable(BuildConfig.DEBUG)
        .version(BuildConfig.VERSION_CODE)

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) = run("ต่อบริการ") {
            val s = IProbeService.Stub.asInterface(binder)
            service = s
            report.add("ต่อ Shizuku แล้ว uid=${s.uid()} (2000=shell)")
            if (watching) startWatch()
        }

        override fun onServiceDisconnected(name: ComponentName) {
            service = null
            report.add("บริการ Shizuku หลุด")
        }
    }

    private val callback = object : IProbeCallback.Stub() {
        override fun onClip(result: Bundle) = report.add("คลิปบอร์ดเปลี่ยน: ${result.summary()}")
    }

    init {
        Shizuku.addBinderReceivedListenerSticky { connect(ask = false) }
        Shizuku.addBinderDeadListener {
            service = null
            report.add("Shizuku หยุดทำงาน")
        }
        Shizuku.addRequestPermissionResultListener { _, result ->
            report.add("ผลขอสิทธิ์: ${if (result == PackageManager.PERMISSION_GRANTED) "อนุญาต" else "ปฏิเสธ"}")
            connect(ask = false)
        }
    }

    fun connect(ask: Boolean) = run("เชื่อม Shizuku") {
        when {
            !Shizuku.pingBinder() -> report.add("ไม่พบ Shizuku ที่กำลังทำงาน")
            Shizuku.isPreV11() || Shizuku.getVersion() < 13 -> report.add("Shizuku เก่าเกินไป ต้องเป็นรุ่น 13 ขึ้นไป")
            Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED ->
                if (service == null) Shizuku.bindUserService(args, connection)
                else report.add("เชื่อมอยู่แล้ว uid=${service?.uid()}")
            ask && Shizuku.shouldShowRequestPermissionRationale() ->
                report.add("สิทธิ์ถูกปฏิเสธถาวร ให้เปิดในแอป Shizuku")
            ask -> Shizuku.requestPermission(1)
            else -> report.add("พบ Shizuku แต่ยังไม่ได้รับอนุญาต")
        }
    }

    fun roundTrip(label: String, delaySeconds: Long = 0) {
        if (delaySeconds > 0) report.add("$label: จะเขียนใน $delaySeconds วินาที")
        worker.schedule({
            attempt(label) {
                val s = requireService()
                val text = "สวัสดี Loma 🐬👨‍👩‍👧 " + System.currentTimeMillis()
                s.write(text)
                report.add("$label: เขียนแล้ว, ${s.read(text).summary()}")
            }
        }, delaySeconds, TimeUnit.SECONDS)
    }

    fun setWatching(on: Boolean) {
        watching = on
        run(if (on) "เริ่มเฝ้า" else "หยุดเฝ้า") {
            if (on) startWatch() else {
                service?.unwatch()
                report.add("หยุดเฝ้าแล้ว")
            }
        }
    }

    private fun startWatch() {
        requireService().watch(callback)
        report.add("เริ่มเฝ้าคลิปบอร์ดแล้ว")
    }

    private fun requireService() = service ?: error("ยังไม่ได้ต่อ Shizuku")

    private fun run(label: String, block: () -> Unit) {
        worker.execute { attempt(label, block) }
    }

    private fun attempt(label: String, block: () -> Unit) {
        try {
            block()
        } catch (e: Exception) {
            report.add("$label ล้มเหลว: ${e.javaClass.simpleName}: ${e.message?.take(200)}")
        }
    }

    companion object {
        @Volatile private var instance: Probe? = null
        fun get(context: Context): Probe = instance ?: synchronized(this) {
            instance ?: Probe(context.applicationContext).also { instance = it }
        }
    }
}
