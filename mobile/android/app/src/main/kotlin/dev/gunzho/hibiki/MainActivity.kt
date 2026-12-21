package dev.gunzho.hibiki

import android.Manifest.permission.RECORD_AUDIO
import android.content.Intent
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.provider.Settings
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private val wifi get() = (application as HibikiApplication).wifi

    private var captureRequest: String? = null
    private var shareAudio = false

    private fun requestScreen() {
        try {
            val manager = getSystemService(MediaProjectionManager::class.java)
            val intent = if (Build.VERSION.SDK_INT >= 34)
                manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
            else manager.createScreenCaptureIntent()
            startActivityForResult(intent, 4102)
        } catch (_: RuntimeException) {
            wifi.command("stopMirror", captureRequest)
            captureRequest = null
        }
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        if (code != 4103) return super.onRequestPermissionsResult(code, permissions, results)
        // A denied audio permission still allows screen sharing.
        if (captureRequest != null) requestScreen()
    }

    @Deprecated("FlutterActivity uses the platform result callback")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != 4102) return super.onActivityResult(requestCode, resultCode, data)
        val request = captureRequest ?: return
        captureRequest = null
        if (resultCode != RESULT_OK || data == null) return wifi.command("stopMirror", request)
        val service = Intent(this, CaptureService::class.java)
            .putExtra("request", request).putExtra("grant", data).putExtra("audio", shareAudio)
        try {
            if (Build.VERSION.SDK_INT >= 26) startForegroundService(service) else startService(service)
        } catch (_: RuntimeException) {
            wifi.command("stopMirror", request)
        }
    }

    override fun configureFlutterEngine(engine: FlutterEngine) {
        super.configureFlutterEngine(engine)
        val channel = MethodChannel(engine.dartExecutor.binaryMessenger, "dev.gunzho.hibiki/wifi")
        wifi.publish = { state ->
            runOnUiThread { if (!isDestroyed) channel.invokeMethod("state", state) }
        }
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "shareScreen", "shareScreenAudio" -> if (captureRequest == null) {
                    captureRequest = call.arguments as String
                    shareAudio = call.method == "shareScreenAudio" && Build.VERSION.SDK_INT >= 29
                    if (shareAudio && !PlaybackAudio.permitted(this))
                        requestPermissions(arrayOf(RECORD_AUDIO), 4103)
                    else requestScreen()
                }
                "access" -> startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                "accessibility" -> startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                "apps" -> {
                    wifi.apps { rows -> runOnUiThread { result.success(rows) } }
                    return@setMethodCallHandler
                }
                "configure" -> {
                    wifi.configure(call.argument<String>("desktop")!!,
                        call.argument<List<String>>("packages")!!.toSet(), call.argument<Boolean>("content")!!)
                    if (Build.VERSION.SDK_INT >= 33 && call.argument<List<String>>("packages")!!.isNotEmpty()
                        && !getSystemService(android.app.NotificationManager::class.java).areNotificationsEnabled()) {
                        requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 1)
                    }
                }
                else -> {
                    if (call.method == "approve" || call.method == "connect") {
                        val service = Intent(this, ConnectionService::class.java)
                        try {
                            if (Build.VERSION.SDK_INT >= 26) startForegroundService(service) else startService(service)
                        } catch (_: IllegalStateException) {
                            wifi.command("backgroundDenied", null)
                            result.success(null)
                            return@setMethodCallHandler
                        }
                    }
                    wifi.command(call.method, call.arguments as? String)
                }
            }
            result.success(null)
        }
    }

    override fun cleanUpFlutterEngine(engine: FlutterEngine) {
        wifi.publish = null
        super.cleanUpFlutterEngine(engine)
    }
}
