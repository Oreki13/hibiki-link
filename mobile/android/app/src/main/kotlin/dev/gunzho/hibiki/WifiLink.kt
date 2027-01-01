package dev.gunzho.hibiki

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.os.BatteryManager
import android.service.notification.StatusBarNotification
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Patterns
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONObject
import java.io.IOException
import java.net.InetAddress
import java.security.cert.CertificateException
import javax.net.ssl.SSLException
import javax.net.ssl.SSLPeerUnverifiedException

private const val PORT = 8443
// ADB reverse forwards these loopback ports to the desktop (doc 04 · Endpoint dan autentikasi).
private const val USB_PORT = 27183
private const val VIDEO_PORT = 27184
// OkHttp's code for a close frame without one: the desktop ended the session on purpose.
private const val CLOSED_ON_PURPOSE = 1005
private const val TLS_FAILED = "Verifikasi TLS gagal. Periksa identitas desktop dan pindai QR baru."

// In the order they are tried.
private enum class Route(val id: String) { USB("usb"), WIFI("wifi"), RELAY("relay") }

private data class Desktop(val pin: String, val ip: String, val name: String, val relay: Relay? = null) {
    val id get() = pin.take(32)
    val quickMirrorKey get() = "quickMirror.$id"
    val mirrorAudioKey get() = "mirrorAudio.$id"
    fun view() = mapOf("id" to id, "name" to name, "ip" to ip)
    fun saved() = JSONObject(view()).put("pin", pin).putOpt("relay", relay?.json()).toString()

    companion object {
        fun scan(raw: String): Pair<Desktop, String> {
            require(raw.length <= 1024)
            val qr = JSONObject(raw)
            require(qr.get("v") == 1 && qr.get("port") == PORT)
            val pin = qr.getString("pin")
            val token = qr.getString("token")
            require(pin.matches(Regex("[0-9a-f]{64}")) && token.matches(Regex("[0-9a-f]{32}")))
            require(qr.getString("desktop_id") == pin.take(32))
            val ip = qr.getJSONArray("addresses").getString(0)
            require(Patterns.IP_ADDRESS.matcher(ip).matches() && !ip.contains(':'))
            require(InetAddress.getByName(ip).isSiteLocalAddress)
            // Windows enforces the actual deadline independently of the phone's clock.
            require(qr.getLong("expires_at_ms") > 0)
            return Desktop(pin, ip, "PC · $ip") to token
        }
    }
}

// Keep socket callbacks, lifecycle actions and trust updates on one serial queue.
class WifiLink(private val context: Context) {
    @Volatile var publish: ((Map<String, Any?>) -> Unit)? = null
    private val thread = HandlerThread("Hibiki Wi-Fi").apply { start() }
    private val queue = Handler(thread.looper)
    private val prefs = context.getSharedPreferences("wifi.v1", Context.MODE_PRIVATE)
    private val tls by lazy { DeviceTls() }
    private val trusted = mutableMapOf<String, Desktop>()
    private var socket: WebSocket? = null
    private var peer: Desktop? = null
    private var phase = "idle"
    // Of the current attempt or session.
    private var route = Route.WIFI
    private var requestId: String? = null
    private var session: String? = null
    private var code: String? = null
    private val appVersion = context.packageManager.getPackageInfo(context.packageName, 0).versionName
    private var lastBattery: Pair<Int, Boolean>? = null
    private var observingBattery = false
    private val batteryReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (!observingBattery || phase != "connected") return
            val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 0)
            if (scale <= 0 || level !in 0..scale) return
            val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN)
            val charging = status == BatteryManager.BATTERY_STATUS_CHARGING
            val reading = (level * 100 / scale) to charging
            if (reading == lastBattery) return
            lastBattery = reading
            publishFrame(JSONObject().put("type", "session.battery")
                .put("level", reading.first).put("charging", reading.second))
        }
    }
    private fun publishFrame(event: JSONObject) {
        val id = session
        if (id != null && phase == "connected") {
            val frame = event.put("v",1).put("session_id",id)
            if (!frame.transmit()) socket?.cancel()
        }
    }
    private val notifications = NotificationSync(context, ::publishFrame)
    private val mirror = Mirror(context, queue, ::publishFrame, ::mirrorChanged)

    private fun mirrorChanged() {
        val pc = peer
        if (pc != null && mirror.adbActive && !prefs.contains(pc.quickMirrorKey))
            prefs.edit().putBoolean(pc.quickMirrorKey, true).apply()
        update()
    }

    fun capture(service: CaptureService, id: String, data: Intent, audio: Boolean) {
        queue.post {
            val offeredAudio = mirror.audio == "available"
            mirror.capture(service, id, data, audio)
            val pc = peer ?: return@post
            if (id != mirror.request || !mirror.sharing) return@post
            // Save choices, never the projection grant. A video-only client has no audio choice.
            val edit = prefs.edit()
            if (!prefs.contains(pc.quickMirrorKey)) edit.putBoolean(pc.quickMirrorKey, true)
            if (offeredAudio) edit.putBoolean(pc.mirrorAudioKey, audio && PlaybackAudio.permitted(context))
            edit.apply()
            update()
        }
    }

    fun remote(service: RemoteControl?) {
        queue.post { mirror.attach(service) }
    }

    fun editorChanged(service: RemoteControl, id: String?) {
        queue.post { mirror.editorChanged(service, id) }
    }

    // Last notification status sent to Flutter.
    private var shown: Map<String, Any>? = null
    // Best effort: a failed request must not end the desktop session.
    private val rebind = Runnable { runCatching { notifications.rebind() } }

    private var retryAttempt = 0
    private val retry = Runnable { peer?.let { connect(it, null) } }
    private val deadline = Runnable { lost("Waktu habis. Buat ulang QR di desktop.") }
    // An attempt that hangs (a stuck ADB transport, a PC on another network) moves on to the next
    // route. Set by open().
    private var stalled: Runnable? = null

    init {
        // A new default network, such as home Wi-Fi, retries now. That also replaces an attempt
        // still waiting on the old network. Android may refuse the callback: the delays still work.
        runCatching {
            context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onAvailable(network: Network) {
                        queue.post {
                            // The relay is the last choice: another network may reach the PC itself.
                            val replace = phase == "connected" && route == Route.RELAY
                            if (replace) retryLater("Jaringan berganti. Menyambung kembali…")
                            else if (retryAttempt == 0 || phase == "connected") return@post
                            retryAttempt = 1
                            phase = "retry"
                            retry.run()
                        }
                    }
                })
        }
        queue.post {
            for ((id, value) in prefs.all) {
                if (value !is String) continue
                runCatching {
                    val json = JSONObject(value)
                    val relay = json.optJSONObject("relay")?.let { runCatching { Relay.parse(it) }.getOrNull() }
                    val pc = Desktop(json.getString("pin"), json.getString("ip"), json.getString("name"), relay)
                    if (pc.id == id && id.length == 32) trusted[id] = pc
                }
            }
        }
    }

    fun command(action: String, arg: String?) {
        queue.post {
            try {
                when (action) {
                    "backgroundDenied" -> stop("Buka Hibiki Link untuk memulai koneksi.")
                    "stopMirror" -> mirror.cancel(arg)
                    "toggleQuickMirror", "toggleMirrorAudio" -> if (phase == "connected" && arg == peer?.id) {
                        val pc = peer ?: return@post
                        if (!prefs.contains(pc.quickMirrorKey)) return@post
                        val key = if (action == "toggleQuickMirror") pc.quickMirrorKey else pc.mirrorAudioKey
                        prefs.edit().putBoolean(key, !prefs.getBoolean(key, true)).apply()
                        update()
                    }
                    "grantControl" -> mirror.grant(arg)
                    "revokeControl" -> mirror.revoke(arg)
                    "status", "resume" -> {
                        // An update clears the visible error, so resuming only reports a change.
                        if (action == "status" || notifications.status() != shown) update()
                        // After a reinstall Android normally reconnects the listener by itself.
                        queue.removeCallbacks(rebind)
                        queue.postDelayed(rebind, 5_000)
                    }
                    "scan" -> {
                        val (desktop, token) = runCatching { Desktop.scan(requireNotNull(arg)) }
                            .getOrElse { return@post update("QR tidak valid. Pindai kode dari Hibiki Link desktop.") }
                        connect(desktop, token)
                    }
                    "connect" -> connect(trusted.getValue(requireNotNull(arg)), null)
                    "approve" -> if (phase == "verify" && arg == requestId) {
                        check(send("pair.confirm").put("request_id", arg).put("approve", true).transmit())
                        phase = "waiting"
                        update()
                    }
                    "disconnect" -> stop()
                    "forget" -> {
                        val id = requireNotNull(arg)
                        if (id == peer?.id) {
                            session?.let { send("pair.revoke").put("session_id", it).transmit() }
                            close()
                            stopService()
                        }
                        check(prefs.edit().remove(id).remove("quickMirror.$id").remove("mirrorAudio.$id").commit())
                        trusted.remove(id)
                        notifications.forget(id)
                        update()
                    }
                }
            } catch (_: Exception) {
                stop(if (action == "scan") "Identitas HP tidak tersedia."
                    else "Operasi gagal. Periksa perangkat lalu coba lagi.")
            }
        }
    }

    fun apps(done: (List<Map<String,String>>) -> Unit) {
        queue.post { done(notifications.apps()) }
    }

    fun configure(id: String, packages: Set<String>, content: Boolean) {
        queue.post {
            if (phase == "connected" && id == peer?.id && packages.size <= 512) {
                notifications.configure(id, packages, content)
                update()
            } else update("Sambungkan kembali desktop sebelum memilih aplikasi.")
        }
    }

    fun listener(source: PhoneNotifications, connected: Boolean) {
        queue.post {
            notifications.attach(source,connected)
            update()
        }
    }

    fun notification(source: PhoneNotifications, sbn: StatusBarNotification, removed: Boolean) {
        queue.post { notifications.change(source,sbn,removed) }
    }

    private fun update(error: String? = null) {
        val status = notifications.status()
        shown = status
        publish?.invoke(status + mapOf(
        "mirror" to mirror.visibleRequest, "sharing" to mirror.sharing, "audio" to mirror.audio,
        "adbMirror" to mirror.adbActive,
        "nativeControl" to mirror.nativeControl,
        "quickMirror" to peer?.quickMirrorKey?.takeIf { prefs.contains(it) }?.let { prefs.getBoolean(it, false) },
        "mirrorAudio" to peer?.takeIf { Build.VERSION.SDK_INT >= 29 }?.let { prefs.getBoolean(it.mirrorAudioKey, true) },
        "control" to mirror.control, "remote" to (mirror.remote != null),
        "transport" to (if (phase == "connected") route.id else null),
        "deviceName" to Build.MODEL.take(30), "appVersion" to appVersion,
        "phase" to phase, "peer" to peer?.view(), "code" to code, "request" to requestId,
        "devices" to trusted.values.map { it.view() }, "error" to error
        ))
    }

    private fun close(retain: Boolean = false) {
        if (observingBattery) context.unregisterReceiver(batteryReceiver)
        observingBattery = false
        lastBattery = null
        mirror.close()
        queue.removeCallbacks(retry)
        notifications.select(if (retain) peer?.id else null)
        queue.removeCallbacks(deadline)
        stalled?.let(queue::removeCallbacks)
        socket?.close(1000, null)
        socket = null
        phase = "idle"
        peer = null
        session = null
        requestId = null
        code = null
    }

    private fun stop(error: String? = null) {
        close()
        stopService()
        update(error)
    }

    private fun stopService() {
        retryAttempt = 0
        context.stopService(Intent(context,ConnectionService::class.java))
    }

    // Once a session worked, only the user, the desktop or a protocol error ends the attempts.
    // A first attempt reports its error at once, because the user is waiting for it.
    private fun lost(error: String, waiting: String = "Koneksi desktop terputus. Mencoba menyambung kembali…") =
        if (phase == "connected" || retryAttempt > 0) retryLater(waiting) else stop(error)

    private fun retryLater(message: String) {
        val target = peer ?: return stop()
        close(retain = true)
        peer = target
        phase = "retry"
        val delay = (1000L shl retryAttempt.coerceAtMost(5)).coerceAtMost(30000)
        retryAttempt++
        queue.postDelayed(retry, delay - kotlin.random.Random.nextLong(delay / 5))
        update(message)
    }

    private fun send(type: String) = JSONObject().put("v", 1).put("type", type)
    private fun JSONObject.transmit() = socket?.send(toString()) == true
    private fun hello() {
        phase = "hello"
        if (!send("hello").put("device_id", tls.id).transmit()) socket?.cancel()
        queue.removeCallbacks(deadline)
        queue.postDelayed(deadline, 15000)
        update()
    }

    private fun connect(desktop: Desktop, token: String?) {
        if (token != null) stopService()
        close(retain = phase == "retry")
        peer = desktop
        phase = "connecting"
        update()
        open(desktop, token, Route.USB)
    }

    // The cable first: without ADB reverse the loopback port refuses at once. A failed attempt,
    // including another desktop's key on the cable or at the same address, moves on to the next
    // route. Pairing never uses the relay.
    private fun open(desktop: Desktop, token: String?, route: Route) {
        this.route = route
        val bridge = if (route != Route.RELAY) null else try {
            RelayBridge(checkNotNull(desktop.relay))
        } catch (_: IOException) {
            return lost("HP tidak bisa membuka sambungan ke relay.")
        }
        val host = when (route) {
            Route.USB -> "127.0.0.1:$USB_PORT"
            Route.WIFI -> "${desktop.ip}:$PORT"
            Route.RELAY -> "127.0.0.1:${checkNotNull(bridge).port}"
        }
        val next = when (route) {
            Route.USB -> Route.WIFI
            Route.WIFI -> Route.RELAY.takeIf { token == null && desktop.relay != null }
            Route.RELAY -> null
        }
        val request = Request.Builder().url("wss://$host/v1").build()
        queue.removeCallbacks(deadline)
        queue.postDelayed(deadline, 15000)
        stalled?.let(queue::removeCallbacks)
        // Replacing the socket drops the stalled one's late callbacks, onOpen included.
        stalled = if (next == null) null else Runnable {
            if (phase == "connecting") {
                socket?.cancel()
                open(desktop, token, next)
            }
        }.also { queue.postDelayed(it, 5000) }
        socket = tls.client(desktop.pin).newWebSocket(request, object : WebSocketListener() {
            private fun WebSocket.dispatch(block: () -> Unit) {
                queue.post {
                    if (socket !== this) return@post
                    try { block() } catch (_: Exception) { stop("Respons desktop tidak valid.") }
                }
            }

            override fun onOpen(webSocket: WebSocket, response: Response) = webSocket.dispatch {
                if (token == null) hello() else {
                    phase = "pairing"
                    check(send("pair.start").put("token", token).put("device_id", tls.id)
                        .put("name", Build.MODEL.take(30)).transmit())
                }
            }
            override fun onMessage(webSocket: WebSocket, text: String) = webSocket.dispatch {
                require(text.toByteArray().size <= 256 * 1024)
                receive(JSONObject(text))
            }
            override fun onMessage(webSocket: WebSocket, bytes: ByteString) =
                webSocket.dispatch { stop("Pesan desktop tidak valid.") }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
                webSocket.dispatch {
                    val message = "Koneksi ditutup oleh desktop."
                    if (code == CLOSED_ON_PURPOSE) stop(message) else lost(message)
                }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) =
                webSocket.dispatch {
                    when {
                        next != null && phase == "connecting" -> open(desktop, token, next)
                        bridge?.problem != null -> lost(bridge.problem!!, "${bridge.problem} Mencoba lagi…")
                        // On another network a different device can answer at the desktop's address.
                        generateSequence(t) { it.cause }
                            .any { it is CertificateException || it is SSLPeerUnverifiedException } -> lost(TLS_FAILED,
                            "PC tidak dikenali di jaringan ini. Mencoba lagi… Jika PC dipasang ulang, batalkan lalu pindai QR baru.")
                        t is SSLException -> lost(TLS_FAILED)
                        else -> lost("Desktop tidak terjangkau. Periksa kabel USB, Wi-Fi dan firewall Windows.")
                    }
                }
        })
    }

    private fun remember(desktop: Desktop): Boolean {
        if (!prefs.edit().putString(desktop.id, desktop.saved()).commit()) return false
        trusted[desktop.id] = desktop
        peer = desktop
        return true
    }

    private fun receive(msg: JSONObject) {
        require(msg.get("v") == 1)
        val desktop = checkNotNull(peer)
        if (phase == "connected") require(msg.getString("session_id") == session)
        if (listOf("mirror.", "rtc.", "control.", "input.").any(msg.getString("type")::startsWith)) {
            if (phase == "connected") {
                if (msg.optString("type") == "mirror.adb") {
                    mirror.prepareAdb(msg, prefs.getBoolean(desktop.quickMirrorKey, true),
                        prefs.getBoolean(desktop.mirrorAudioKey, true))
                } else mirror.receive(msg)
            }
            return
        }
        when (msg.getString("type")) {
            "pair.code" -> {
                require(phase == "pairing")
                code = msg.getString("code").also { require(it.matches(Regex("[0-9]{6}"))) }
                requestId = msg.getString("request_id")
                peer = desktop.copy(name = msg.getString("name").take(64))
                phase = "verify"
                queue.removeCallbacks(deadline)
                queue.postDelayed(deadline, 120000)
                update()
            }
            "pair.ok" -> {
                require(phase == "waiting" && msg.getString("request_id") == requestId)
                if (!remember(desktop)) return stop("Gagal menyimpan desktop. Pindai ulang QR.")
                code = null
                requestId = null
                hello()
            }
            "session.ready" -> {
                require(phase == "hello" && msg.getString("transport") == route.id)
                val id = msg.getString("session_id").also { require(it.isNotBlank()) }
                session = id
                // Null means the desktop stopped using a relay. An older desktop sends nothing.
                if (msg.has("relay")) {
                    val relay = msg.optJSONObject("relay")?.let { runCatching { Relay.parse(it) }.getOrNull() }
                    if (relay != desktop.relay) remember(desktop.copy(relay = relay))
                }
                mirror.cable = if (route == Route.USB) VideoSocket(id) { tls.socket(desktop.pin, VIDEO_PORT) } else null
                queue.removeCallbacks(deadline)
                phase = "connected"
                notifications.select(desktop.id)
                if (msg.optBoolean("mirror")) mirror.advertise()
                if (msg.optBoolean("battery")) {
                    runCatching {
                        context.registerReceiver(batteryReceiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED), null, queue)
                    }.onSuccess { initial ->
                        observingBattery = true
                        initial?.let { batteryReceiver.onReceive(context, it) }
                    }
                }
                update()
            }
            "session.resume", "notification.ack" -> {
                require(phase == "connected")
                val epoch = msg.getString("epoch")
                val sequence = msg.getLong("sequence")
                if (msg.getString("type") == "session.resume") notifications.resume(epoch, sequence)
                else {
                    // Only a session that works resets the delay, so one that fails at once slows down.
                    retryAttempt = 0
                    notifications.ack(epoch, sequence)
                }
            }
            "error" -> stop(when (msg.getString("code")) {
                "invalid_qr" -> "QR kedaluwarsa atau sudah digunakan. Buat QR baru."
                "unpaired" -> "HP tidak lagi dipercaya. Pindai QR baru."
                "busy" -> "Desktop sedang terhubung ke HP lain."
                else -> "Pairing dibatalkan. Buat QR baru untuk mencoba lagi."
            })
            else -> stop("Versi protokol tidak sesuai.")
        }
    }
}
