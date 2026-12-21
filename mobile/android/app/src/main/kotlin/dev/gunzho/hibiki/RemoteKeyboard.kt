package dev.gunzho.hibiki

import android.accessibilityservice.InputMethod
import android.annotation.TargetApi
import android.os.SystemClock
import android.text.InputType
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import org.json.JSONObject
import java.util.UUID

// Android delivers these callbacks on the main thread. Never read the editor's text.
@TargetApi(33)
internal class RemoteKeyboard(private val service: RemoteControl) : InputMethod(service) {
    private var editor: String? = null

    override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
        editor = if (allowed(attribute) && currentInputConnection != null) UUID.randomUUID().toString() else null
        service.editorChanged(editor)
    }

    override fun onFinishInput() {
        editor = null
        service.editorChanged(null)
    }

    private fun allowed(info: EditorInfo): Boolean {
        val variation = info.inputType and InputType.TYPE_MASK_VARIATION
        return when (info.inputType and InputType.TYPE_MASK_CLASS) {
            InputType.TYPE_CLASS_TEXT -> variation != InputType.TYPE_TEXT_VARIATION_PASSWORD &&
                variation != InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD &&
                variation != InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
            InputType.TYPE_CLASS_NUMBER -> variation != InputType.TYPE_NUMBER_VARIATION_PASSWORD
            InputType.TYPE_CLASS_PHONE, InputType.TYPE_CLASS_DATETIME -> true
            else -> false
        }
    }

    fun input(msg: JSONObject) {
        if (editor == null || editor != msg.optString("editor_id")) return
        val info = currentInputEditorInfo ?: return
        val connection = currentInputConnection ?: return
        if (!allowed(info)) return
        if (msg.optString("type") == "input.text") {
            val text = msg.opt("text") as? String ?: return
            if (text.length in 1..4096) connection.commitText(text, 1, null)
            return
        }
        val code = when (msg.optString("key")) {
            "backspace" -> KeyEvent.KEYCODE_DEL
            "delete" -> KeyEvent.KEYCODE_FORWARD_DEL
            "left" -> KeyEvent.KEYCODE_DPAD_LEFT
            "right" -> KeyEvent.KEYCODE_DPAD_RIGHT
            "up" -> KeyEvent.KEYCODE_DPAD_UP
            "down" -> KeyEvent.KEYCODE_DPAD_DOWN
            "enter" -> {
                val action = info.imeOptions and EditorInfo.IME_MASK_ACTION
                if (info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION == 0 &&
                    action in EditorInfo.IME_ACTION_GO..EditorInfo.IME_ACTION_PREVIOUS) {
                    connection.performEditorAction(action)
                    return
                }
                KeyEvent.KEYCODE_ENTER
            }
            else -> return
        }
        val now = SystemClock.uptimeMillis()
        // Android handles selections and multi-code-unit glyphs without us reading the text.
        val down = KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0, KeyEvent.FLAG_SOFT_KEYBOARD or
                KeyEvent.FLAG_KEEP_TOUCH_MODE, InputDevice.SOURCE_KEYBOARD)
        connection.sendKeyEvent(down)
        connection.sendKeyEvent(KeyEvent.changeAction(down, KeyEvent.ACTION_UP))
    }
}
