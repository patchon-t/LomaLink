package dev.loma.android

import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** บริการเบื้องหน้าที่ถือการเชื่อมต่อไว้ */
class SyncService : Service() {
    private val loma by lazy { Loma.get(this) }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private val network = object : ConnectivityManager.NetworkCallback() {
        private var addresses: Any? = null

        override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) {
            if (properties.linkAddresses == addresses) return
            // ครั้งแรกคือสถานะตอนลงทะเบียน แกนกลางเริ่มต่อเองอยู่แล้ว
            if (addresses != null) loma.networkChanged()
            addresses = properties.linkAddresses
        }

        override fun onLost(network: Network) {
            addresses = emptyList<Any>()
            loma.networkChanged()
        }
    }

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel("sync", "การเชื่อมต่อ", NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        startForeground(
            NOTIFICATION,
            notification(loma.state.value),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        )
        loma.start()
        val lan = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
        getSystemService(ConnectivityManager::class.java).registerNetworkCallback(lan, network)
        scope.launch {
            loma.state.collect { getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification(it)) }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_STICKY

    override fun onDestroy() {
        scope.cancel()
        getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
        loma.stop()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun notification(state: LomaState): Notification {
        val connected = state.peers.filter { it.connected }
        val text = when {
            state.error != null -> state.error
            state.peers.isEmpty() -> "ยังไม่ได้จับคู่กับเครื่องอื่น"
            connected.isEmpty() -> "กำลังหาเครื่องของคุณ"
            else -> "เชื่อมกับ " + connected.joinToString { it.name }
        }
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, "sync")
            .setSmallIcon(R.drawable.ic_loma)
            .setContentTitle("Loma")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
    }

    companion object {
        private const val NOTIFICATION = 1

        fun start(context: Context) {
            try {
                context.startForegroundService(Intent(context, SyncService::class.java))
            } catch (e: IllegalStateException) {
                // ระบบไม่ให้เริ่มจากเบื้องหลังในบางจังหวะ จะเริ่มอีกทีเมื่อเปิดแอป
                val blocked = Build.VERSION.SDK_INT >= 31 && e is ForegroundServiceStartNotAllowedException
                Log.w("Loma", "service not started, blocked=$blocked")
            }
        }
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            SyncService.start(context)
        }
    }
}
