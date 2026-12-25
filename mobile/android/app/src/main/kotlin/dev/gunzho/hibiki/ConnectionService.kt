package dev.gunzho.hibiki

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build

class HibikiApplication : Application() {
    val wifi by lazy { WifiLink(this) }
}

// Started by a visible pairing/connection action. The Flutter engine may go away.
class ConnectionService : Service() {
    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        if (action != null && action.startsWith("stopAdb:")) {
            (application as HibikiApplication).wifi.command("stopMirror", action.substringAfter(':'))
            return START_NOT_STICKY
        }
        if (intent?.action == "disconnect") {
            (application as HibikiApplication).wifi.command("disconnect", null)
            stopSelf()
            return START_NOT_STICKY
        }
        startForeground(1, ongoing("Hibiki Link", "Koneksi desktop berjalan di latar belakang.",
            "Putuskan", "disconnect"))
        return START_NOT_STICKY
    }
}

internal fun Context.ongoing(title: String, message: String, label: String, action: String): Notification {
    val builder = if (Build.VERSION.SDK_INT >= 26) {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("wifi", "Koneksi Wi-Fi", NotificationManager.IMPORTANCE_LOW)
        )
        Notification.Builder(this, "wifi")
    } else {
        @Suppress("DEPRECATION")
        Notification.Builder(this)
    }
    val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
    val target = if (this is CaptureService) CaptureService::class.java else ConnectionService::class.java
    val stop = PendingIntent.getService(this, 0, Intent(this, target).setAction(action), PendingIntent.FLAG_IMMUTABLE)
    return builder.setSmallIcon(android.R.drawable.stat_sys_upload)
        .setContentTitle(title).setContentText(message).setOngoing(true).setContentIntent(open)
        .addAction(Notification.Action.Builder(null, label, stop).build()).build()
}
