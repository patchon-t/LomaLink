package dev.loma.probe

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Process

/** บริการเบื้องหน้า ใช้พิสูจน์ว่า ColorOS ปล่อยให้ทำงานต่อหรือไม่ */
class WatchService : Service() {
    private val probe by lazy { Probe.get(this) }
    private val handler = Handler(Looper.getMainLooper())
    private val heartbeat = object : Runnable {
        override fun run() {
            probe.report.add("ยังทำงานอยู่ pid=${Process.myPid()}")
            handler.postDelayed(this, HEARTBEAT_MS)
        }
    }

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel("watch", "เฝ้าคลิปบอร์ด", NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(this, "watch")
            .setSmallIcon(R.drawable.ic_probe)
            .setContentTitle("Loma กำลังทดลองเฝ้าคลิปบอร์ด")
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        probe.setWatching(true)
        handler.postDelayed(heartbeat, HEARTBEAT_MS)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // intent เป็น null เมื่อระบบเปิดบริการขึ้นใหม่หลังปิดโปรเซส
        probe.report.add(if (intent == null) "ระบบเปิดบริการใหม่หลังถูกปิด" else "บริการเริ่ม pid=${Process.myPid()}")
        return START_STICKY
    }

    override fun onDestroy() {
        handler.removeCallbacks(heartbeat)
        probe.setWatching(false)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val HEARTBEAT_MS = 5 * 60_000L
        fun start(context: Context) = context.startForegroundService(Intent(context, WatchService::class.java))
        fun stop(context: Context) = context.stopService(Intent(context, WatchService::class.java))
    }
}
