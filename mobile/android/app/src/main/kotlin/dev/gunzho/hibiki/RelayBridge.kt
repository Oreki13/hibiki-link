package dev.gunzho.hibiki

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import kotlin.concurrent.thread

// How this phone calls one desktop from another network. The desktop sends it in session.ready.
data class Relay(val url: String, val room: String, val dial: String) {
    fun json(): JSONObject = JSONObject().put("url", url).put("room", room).put("dial", dial)

    companion object {
        private val CODE = Regex("[0-9a-f]{64}")

        fun parse(json: JSONObject): Relay {
            val relay = Relay(json.getString("url"), json.getString("room"), json.getString("dial"))
            // Android itself blocks ws:// outside debug builds.
            require(relay.url.length <= 200 && relay.url.matches(Regex("wss?://.+")))
            requireNotNull(relay.url.replaceFirst("ws", "http").toHttpUrlOrNull())
            require(relay.room.matches(CODE) && relay.dial.matches(CODE))
            return relay
        }
    }
}

// One connection through the relay (doc 04 · Jalur relay). OkHttp opens the usual pinned TLS
// connection to a loopback port, as over the cable, and this copies the encrypted bytes. It ends
// by itself when either side closes, after passing on what was already sent.
class RelayBridge(private val relay: Relay) : WebSocketListener() {
    private val server = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).apply { soTimeout = 10_000 }
    val port = server.localPort

    // Why the relay ended the connection, for a clearer message than a broken TLS handshake
    @Volatile var problem: String? = null
        private set
    @Volatile private var local: Socket? = null

    init {
        thread(name = "Hibiki relay") {
            try {
                server.use { it.accept() }.use(::carry)
            } catch (_: IOException) {
                // The desktop connection reports the failure.
            }
        }
    }

    private fun carry(socket: Socket) {
        socket.tcpNoDelay = true
        local = socket
        val remote = client.newWebSocket(Request.Builder().url(relay.url).build(), this)
        try {
            // OkHttp holds these until the relay answers.
            remote.send(JSONObject().put("v", 1).put("type", "dial")
                .put("room", relay.room).put("dial", relay.dial).toString())
            val input = socket.getInputStream()
            val buffer = ByteArray(16 * 1024)
            while (true) {
                val size = input.read(buffer)
                if (size < 0) break
                // Read on after the relay is gone: closing a socket with unread data resets it,
                // and OkHttp then loses the desktop's last bytes.
                remote.send(buffer.toByteString(0, size))
            }
        } finally {
            remote.close(1000, null)
        }
    }

    // Only the sending half: the desktop's last bytes must still arrive.
    private fun end() {
        runCatching { local?.shutdownOutput() }
    }

    override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
        try {
            local?.getOutputStream()?.write(bytes.toByteArray())
        } catch (_: IOException) {
            webSocket.cancel()
        }
    }

    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
        problem = when (code) {
            4403 -> "Relay menolak HP ini. Hubungkan sekali lewat Wi-Fi yang sama atau kabel USB."
            4404, 4408 -> "PC belum tersambung ke relay. Periksa apakah PC menyala dan terhubung ke internet."
            4429 -> "Relay sedang penuh. Coba lagi sebentar lagi."
            else -> null
        }
        webSocket.close(1000, null)
        end()
    }

    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
        problem = "Relay tidak terjangkau. Periksa internet HP dan server relay."
        end()
    }

    private companion object {
        // A redirect would hand the codes to another server.
        val client = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false).build()
    }
}
