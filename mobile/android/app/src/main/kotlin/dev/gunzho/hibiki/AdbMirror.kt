package dev.gunzho.hibiki

import android.app.KeyguardManager
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.display.DisplayManager
import android.net.LocalServerSocket
import android.os.Handler
import android.os.PowerManager
import android.system.Os
import android.system.OsConstants
import android.view.Display
import java.util.UUID
import kotlin.concurrent.thread

// The desktop must see the same random proof over authenticated WSS and this
// device's ADB transport. No serial, model or IP address identifies a pairing.
internal class AdbMirror(
    private val context: Context,
    private val queue: Handler,
    val id: String,
    val withAudio: Boolean,
    private val rotated: () -> Unit,
    private val stop: () -> Unit
) : DisplayManager.DisplayListener {
    val proof = UUID.randomUUID().toString()
    private val displays = context.getSystemService(DisplayManager::class.java)
    private val notifications = context.getSystemService(NotificationManager::class.java)
    private var socket: LocalServerSocket? = null
    var active = false
        private set
    var size = screenSize(context)
        private set
    var geometry = 1
        private set
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = stop()
    }

    fun prepare() {
        check(context.getSystemService(PowerManager::class.java).isInteractive &&
            !context.getSystemService(KeyguardManager::class.java).isDeviceLocked)
        context.registerReceiver(screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF), null, queue)
        val server = LocalServerSocket("hibiki_$id")
        socket = server
        thread(name = "Hibiki ADB") {
            runCatching {
                while (true) server.accept().use { client ->
                    client.outputStream.write(proof.toByteArray())
                }
            }
        }
    }

    fun activate() {
        if (active) return
        active = true
        size = screenSize(context)
        displays.registerDisplayListener(this, queue)
        notifications.notify(3, context.ongoing("Hibiki Link · Mirror ADB",
            if (withAudio) "Berbagi layar dan audio ke PC." else "Berbagi layar ke PC.",
            "Hentikan mirror", "stopAdb:$id"))
    }

    override fun onDisplayAdded(displayId: Int) {}
    override fun onDisplayRemoved(displayId: Int) {}
    override fun onDisplayChanged(displayId: Int) {
        if (!active || displayId != Display.DEFAULT_DISPLAY) return
        val current = screenSize(context)
        if (current != size) {
            size = current
            geometry++
            rotated()
        }
    }

    fun close() {
        if (active) {
            active = false
            displays.unregisterDisplayListener(this)
            notifications.cancel(3)
        }
        runCatching { context.unregisterReceiver(screenOff) }
        socket?.let {
            // Wake the blocking accept even on devices where close alone does not.
            runCatching { Os.shutdown(it.fileDescriptor, OsConstants.SHUT_RDWR) }
            runCatching { it.close() }
        }
    }
}
