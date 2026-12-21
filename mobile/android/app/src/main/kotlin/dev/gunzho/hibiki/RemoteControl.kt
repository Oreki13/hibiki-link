package dev.gunzho.hibiki

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo.FLAG_INPUT_METHOD_EDITOR
import android.accessibilityservice.GestureDescription
import android.accessibilityservice.InputMethod
import android.annotation.TargetApi
import android.content.Intent
import android.graphics.Path
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Size
import android.view.accessibility.AccessibilityEvent
import org.json.JSONObject

// Enabled manually in Android Accessibility settings. It never reads window content and only acts
// when Mirror forwards input for an approved control grant on the current stream.
class RemoteControl : AccessibilityService() {
    private val wifi get() = (application as HibikiApplication).wifi
    private val actions = mapOf("back" to GLOBAL_ACTION_BACK, "home" to GLOBAL_ACTION_HOME,
        "recents" to GLOBAL_ACTION_RECENTS)
    private val volume = mapOf("volume_up" to AudioManager.ADJUST_RAISE,
        "volume_down" to AudioManager.ADJUST_LOWER)

    private val main = Handler(Looper.getMainLooper())
    @Volatile private var typing = false

    @TargetApi(33)
    override fun onCreateInputMethod(): InputMethod = RemoteKeyboard(this)

    // Only ask Android for an input connection during approved remote control.
    fun keyboard(enabled: Boolean) {
        if (Build.VERSION.SDK_INT < 33) return
        typing = enabled
        main.post {
            val info = serviceInfo ?: return@post
            info.flags = if (enabled) info.flags or FLAG_INPUT_METHOD_EDITOR
                else info.flags and FLAG_INPUT_METHOD_EDITOR.inv()
            serviceInfo = info
        }
    }

    internal fun editorChanged(id: String?) {
        if (typing) wifi.editorChanged(this, id)
    }

    override fun onServiceConnected() = wifi.remote(this)

    override fun onUnbind(intent: Intent?): Boolean {
        wifi.remote(null)
        return false
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}
    override fun onInterrupt() {}

    // x and y are 0-1 fractions of the captured full screen in its current orientation.
    fun input(msg: JSONObject, screen: Size) {
        val type = msg.optString("type")
        if (type == "input.text" || type == "input.key") {
            if (Build.VERSION.SDK_INT >= 33 && typing) main.post {
                if (typing) (inputMethod as? RemoteKeyboard)?.input(msg)
            }
            return
        }
        if (type == "input.global") {
            val action = msg.optString("action")
            actions[action]?.let(::performGlobalAction)
            volume[action]?.let { getSystemService(AudioManager::class.java)
                .adjustStreamVolume(AudioManager.STREAM_MUSIC, it, AudioManager.FLAG_SHOW_UI) }
            return
        }
        fun at(key: String, length: Int) = msg.optDouble(key, -1.0).takeIf { it in 0.0..1.0 }
            ?.let { (it * (length - 1)).toFloat() }
        val path = Path()
        path.moveTo(at("x", screen.width) ?: return, at("y", screen.height) ?: return)
        if (type == "input.swipe") path.lineTo(at("x2", screen.width) ?: return, at("y2", screen.height) ?: return)
        val duration = msg.optLong("duration_ms", 1).coerceIn(1, 10000)
        dispatchGesture(GestureDescription.Builder()
            .addStroke(GestureDescription.StrokeDescription(path, 0, duration)).build(), null, null)
    }
}
