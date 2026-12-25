package dev.gunzho.hibiki

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Handler
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

class CaptureService : Service() {
    private val wifi get() = (application as HibikiApplication).wifi
    private var request: String? = null
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = wifi.command("stopMirror", request)
    }

    override fun onCreate() {
        super.onCreate()
        registerReceiver(screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF))
    }

    override fun onBind(intent: Intent?) = null

    @Suppress("DEPRECATION")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == "stopMirror") {
            wifi.command("stopMirror", request)
            stopSelf()
            return START_NOT_STICKY
        }
        val id = intent?.getStringExtra("request")
        val data = intent?.getParcelableExtra<Intent>("grant")
        if (id == null || data == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        request = id
        try {
            val audio = intent.getBooleanExtra("audio", false)
            val detail = if (audio && PlaybackAudio.permitted(this))
                "Berbagi layar dan audio yang diizinkan ke desktop."
            else "Layar dibagikan ke desktop."
            startForeground(2, ongoing("Hibiki Link · Mirror", detail,
                "Hentikan mirror", "stopMirror"))
            wifi.capture(this, id, data, audio)
        } catch (_: RuntimeException) {
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        unregisterReceiver(screenOff)
        wifi.command("stopMirror", request)
        super.onDestroy()
    }
}

internal data class Profile(val edge: Int, val fps: Int, val bps: Int) {
    fun json() = JSONObject().put("mode", "manual").put("max_short_edge", edge)
        .put("max_fps", fps).put("bitrate_bps", bps)
}

// Owned by WifiLink's serial queue. Consent belongs to one pending request only.
internal class Mirror(
    private val context: Context,
    private val queue: Handler,
    private val send: (JSONObject) -> Unit,
    private val changed: () -> Unit
) {
    private val wifiProfiles = listOf(Profile(1080,30,4000000), Profile(720,60,4000000),
        Profile(720,30,2000000), Profile(480,15,1000000))
    // A cable has room for the "Tinggi · USB" preset of doc 04.
    private val profiles get() = if (cable == null) wifiProfiles else listOf(Profile(1080,60,8000000)) + wifiProfiles
    private var profile = wifiProfiles.first()
    // Set per session by WifiLink: non-null when the control channel runs over USB.
    var cable: VideoSocket? = null
    private var token: String? = null
    var request: String? = null
        private set
    private var stream: ScreenStream? = null
    private var adb: AdbMirror? = null
    val adbActive get() = adb?.active == true
    val sharing get() = stream != null || adbActive
    val visibleRequest get() = request.takeIf { adb == null || adbActive }
    private val streamId get() = stream?.id ?: adb?.id
    var audio: String? = null
        private set
    // null, "pending" while the phone user decides, or "active". Separate from capture consent.
    var control: String? = null
        private set
    var remote: RemoteControl? = null
        private set
    // Full-display capture alone does not opt a view-only session into remote control.
    private var controlRequested = false
    var nativeControl = false
        private set
    private val deadline = Runnable { fail("timeout") }

    fun advertise() {
        val size = screenSize(context)
        val codecs = if (cable == null) WebRtcStream.codecs(context)
            else listOf("H264").filter { UsbStream.supported() }
        send(JSONObject().put("type", "mirror.capabilities")
            .put("adb", Build.VERSION.SDK_INT >= 30)
            .put("width", size.width).put("height", size.height)
            .put("profiles", JSONArray(profiles.map { it.json() }))
            .put("codecs", JSONArray(codecs)))
    }

    private fun frame(type: String) = JSONObject().put("type", type)
        .put("request_id", request).put("stream_id", streamId)

    private fun adbGeometry(type: String) {
        val link = adb ?: return
        send(frame(type).put("width", link.size.width).put("height", link.size.height)
            .put("geometry_id", link.geometry).put("audio", link.withAudio))
    }

    fun prepareAdb(msg: JSONObject, enabled: Boolean, includeAudio: Boolean) {
        val id = msg.optString("request_id")
        if (request != null || !id.matches(Regex("[0-9a-f]{32}"))) return
        request = id
        try {
            check(Build.VERSION.SDK_INT >= 30 && enabled)
            controlRequested = msg.optBoolean("control")
            val link = AdbMirror(context, queue, id, msg.optBoolean("audio") && includeAudio,
                { adbGeometry("mirror.geometry") }, { cancel(id) })
            adb = link
            link.prepare()
            queue.postDelayed(deadline, 25000)
            send(frame("mirror.adb.ready").put("proof", link.proof).put("audio", link.withAudio)
                .put("native", controlRequested)
                .put("width", link.size.width).put("height", link.size.height))
        } catch (_: Exception) {
            fail("adb_unavailable")
        }
    }

    private fun fail(code: String) {
        send(frame("error").put("code", code).put("retryable", true))
        close()
    }

    fun receive(msg: JSONObject) {
        val type = msg.optString("type")
        val id = msg.optString("request_id")
        if (type == "mirror.stop") {
            if (id == request && (!msg.has("stream_id") || msg.optString("stream_id") == streamId)) close()
            return
        }
        if (type != "mirror.start" && (streamId == null || msg.optString("stream_id") != streamId)) return
        if (adb != null && !adbActive && type != "mirror.adb.active") return
        val video = stream
        try {
            when (type) {
                "mirror.adb.active" -> {
                    val link = adb ?: return
                    link.activate()
                    queue.removeCallbacks(deadline)
                    audio = if (link.withAudio) "active" else null
                    adbGeometry("mirror.configured")
                    changed()
                }
                "mirror.start", "mirror.configure" -> {
                    if (id.isBlank() || id.length > 64 || (type == "mirror.start" && request != null)) return
                    val q = msg.getJSONObject("quality")
                    val selected = profiles.find { it.edge == q.optInt("max_short_edge") &&
                        it.fps == q.optInt("max_fps") && it.bps == q.optInt("bitrate_bps") }
                    if (selected == null) {
                        send(frame("error").put("code", "unsupported_quality").put("request_id", id)
                            .put("retryable", true))
                        return
                    }
                    profile = selected
                    if (type == "mirror.start") {
                        if (cable != null) token = msg.getString("video_token").also {
                            require(it.isNotBlank() && it.length <= 64)
                        }
                        request = id
                        if (Build.VERSION.SDK_INT >= 29 && msg.optBoolean("audio")) audio = "available"
                        controlRequested = Build.VERSION.SDK_INT < 34 || msg.optBoolean("control")
                        queue.postDelayed(deadline, 90000)
                        changed()
                    } else stream?.configure(id, selected)
                }
                "rtc.answer", "rtc.ice", "mirror.keyframe" -> video?.receive(type, msg)
                "control.request" -> if (control == null) {
                    nativeControl = controlRequested && adbActive && msg.optBoolean("native")
                    if (controlRequested) control = "pending" else send(frame("control.revoke"))
                    changed()
                }
                "control.fallback" -> if (nativeControl && control == "active") {
                    nativeControl = false
                    // Keep the same grant only if Accessibility was already available.
                    if (remote == null) control = "pending"
                    send(frame("control.fallback").put("pending", control == "pending"))
                    changed()
                }
                "control.revoke" -> revoke(request, notify = false)
                "input.tap", "input.swipe", "input.global", "input.text", "input.key" -> {
                    val current = type == "input.global" || msg.optInt("geometry_id") == (video?.geometry ?: adb?.geometry)
                    // Rejected input never stops the video.
                    val keyboard = type == "input.text" || type == "input.key"
                    if (control == "active" && current && (!nativeControl || keyboard))
                        runCatching { remote?.input(msg, video?.size ?: checkNotNull(adb).size) }
                }
            }
        } catch (_: Exception) {
            fail("stream_failed")
        }
    }

    fun attach(service: RemoteControl?) {
        if (remote != null && remote !== service) revoke(request)
        remote = service
        changed()
    }

    fun grant(id: String?) {
        if (id == null || id != request || control != "pending" || (!nativeControl && remote == null)) return
        control = "active"
        send(frame("control.granted").put("native", nativeControl)
            .put("keyboard", remote != null && Build.VERSION.SDK_INT >= 33))
        remote?.keyboard(true)
        changed()
    }

    fun editorChanged(service: RemoteControl, id: String?) {
        if (control == "active" && remote === service)
            send(frame("control.editor").put("editor_id", id))
    }

    fun revoke(id: String?, notify: Boolean = true) {
        if (id == null || id != request || control == null) return
        if (control == "active") remote?.keyboard(false)
        nativeControl = false
        control = null
        if (notify) send(frame("control.revoke"))
        changed()
    }

    fun capture(service: CaptureService, id: String, data: Intent, withAudio: Boolean) {
        if (id != request || sharing || adb != null) {
            if (!sharing) service.stopSelf()
            return
        }
        queue.removeCallbacks(deadline)
        try {
            check(context.getSystemService(PowerManager::class.java).isInteractive)
            val streamId = UUID.randomUUID().toString()
            val video = cable?.let { UsbStream(context, queue, streamId, send, ::fail, it, token!!) }
                ?: WebRtcStream(context, queue, streamId, send, ::fail)
            stream = video
            val requested = withAudio && audio == "available"
            audio = if (requested) "active" else null
            video.start(data, id, profile, requested) {
                audio = "unavailable"
                changed()
            }
            changed()
        } catch (_: Exception) {
            fail("capture_failed")
        }
    }

    fun cancel(id: String?) {
        if (id == null || id != request) return
        if (sharing) {
            send(frame("mirror.stop"))
            close()
        } else fail("permission_denied")
    }

    fun close() {
        if (request == null) return
        revoke(request, notify = false)
        request = null
        token = null
        audio = null
        queue.removeCallbacks(deadline)
        stream?.close()
        stream = null
        adb?.close()
        adb = null
        context.stopService(Intent(context, CaptureService::class.java))
        changed()
    }
}
