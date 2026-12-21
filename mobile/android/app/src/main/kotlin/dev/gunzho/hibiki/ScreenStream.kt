package dev.gunzho.hibiki

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.util.Size
import android.view.Display
import android.view.Surface
import android.view.WindowManager
import org.json.JSONObject
import org.webrtc.*
import org.webrtc.PeerConnection.*
import kotlin.math.min
import kotlin.math.roundToInt

@Suppress("DEPRECATION")
internal fun screenSize(context: Context): Size {
    val wm = context.getSystemService(WindowManager::class.java)
    if (Build.VERSION.SDK_INT >= 30) {
        val bounds = wm.maximumWindowMetrics.bounds
        return Size(bounds.width(), bounds.height())
    }
    val point = Point()
    wm.defaultDisplay.getRealSize(point)
    return Size(point.x, point.y)
}

// One projection and VirtualDisplay per mirror. A transport supplies the Surface the display draws
// into and carries the frames: WebRtcStream over Wi-Fi, UsbStream over the ADB reverse socket.
internal abstract class ScreenStream(
    protected val context: Context,
    protected val queue: Handler,
    val id: String,
    protected val send: (JSONObject) -> Unit,
    protected val fail: (String) -> Unit
) : DisplayManager.DisplayListener {
    private val displays = context.getSystemService(DisplayManager::class.java)
    private val dpi = context.resources.displayMetrics.densityDpi
    var size = screenSize(context)
        private set
    var geometry = 0
        private set
    @Volatile protected var closed = false
        private set
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var surface: Surface? = null
    protected var audio: PlaybackAudio? = null
    private lateinit var audioFailed: () -> Unit
    protected lateinit var profile: Profile
        private set

    protected fun aligned(n: Int, step: Int) = (n / step * step).coerceAtLeast(step)
    // The size the transport encodes for this scaled screen size. Hardware encoders may need more.
    protected open fun fit(width: Int, height: Int) = Size(aligned(width, 2), aligned(height, 2))

    protected fun frame(type: String) = JSONObject().put("type", type).put("stream_id", id)
    protected fun dispatch(action: () -> Unit) {
        queue.post {
            if (!closed) try { action() } catch (_: Exception) { fail("stream_failed") }
        }
    }

    private val projectionCallback = object : MediaProjection.Callback() {
        override fun onStop() = dispatch { fail("projection_stopped") }
        override fun onCapturedContentResize(width: Int, height: Int) = dispatch {
            resize(Size(width, height))
        }
    }

    open fun start(data: Intent, request: String, quality: Profile, withAudio: Boolean, audioFailed: () -> Unit) {
        val projection = checkNotNull(context.getSystemService(MediaProjectionManager::class.java)
            .getMediaProjection(Activity.RESULT_OK, data)).also { projection = it }
        projection.registerCallback(projectionCallback, queue)
        this.audioFailed = audioFailed
        open(projection, withAudio && Build.VERSION.SDK_INT >= 29)
        configure(request, quality)
        if (Build.VERSION.SDK_INT < 34) displays.registerDisplayListener(this, queue)
    }

    // Prepare the transport, and playback audio if asked, before the first Surface is requested.
    protected abstract fun open(projection: MediaProjection, withAudio: Boolean)
    // A Surface of this size for the display. The previous one is released once the display moved.
    protected abstract fun output(width: Int, height: Int): Surface
    // The display draws into the new Surface: what fed the previous one may stop now, not earlier.
    protected open fun switched() {}
    // Transport messages: rtc.answer and rtc.ice on Wi-Fi, mirror.keyframe on USB.
    abstract fun receive(type: String, msg: JSONObject)
    // Release the transport, including `audio`, in the order it needs.
    protected abstract fun release()

    // Audio is optional: on failure the stream continues with video only.
    protected fun playback(setup: (PlaybackAudio) -> Unit) {
        val playback = PlaybackAudio {
            dispatch {
                audio?.stop()
                audioFailed()
                send(frame("mirror.audio").put("active", false))
            }
        }
        try {
            setup(playback)
            audio = playback
        } catch (_: RuntimeException) {
            playback.stop()
            playback.release()
            audioFailed()
        }
    }

    open fun configure(request: String, quality: Profile) {
        profile = quality
        resize(size, request)
    }

    private fun resize(next: Size, request: String? = null) {
        if (next.width <= 0 || next.height <= 0 || (next == size && request == null)) return
        size = next
        val scale = min(1.0, profile.edge.toDouble() / min(size.width, size.height))
        val fitted = fit((size.width * scale).toInt(), (size.height * scale).toInt())
        val width = fitted.width
        val height = fitted.height
        val output = output(width, height)
        val old = surface
        surface = output
        if (display == null) {
            display = checkNotNull(projection!!.createVirtualDisplay("Hibiki Link", width, height, dpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, output, null, queue))
        } else {
            // Surface first: the recorder scales the mirror to the display's surface on resize, and
            // reads an abandoned one as 0×0, after which the new surface gets no frames.
            display!!.surface = output
            display!!.resize(width, height, dpi)
        }
        old?.release()
        switched()
        val rotation = (displays.getDisplay(Display.DEFAULT_DISPLAY)?.rotation ?: 0) * 90
        send(frame(if (request == null) "mirror.geometry" else "mirror.configured")
            .put("request_id", request).put("quality", profile.json())
            .put("width", width).put("height", height).put("rotation", rotation)
            .put("geometry_id", ++geometry).put("audio", audio != null))
    }

    override fun onDisplayChanged(displayId: Int) {
        if (displayId == Display.DEFAULT_DISPLAY) dispatch { resize(screenSize(context)) }
    }
    override fun onDisplayAdded(displayId: Int) {}
    override fun onDisplayRemoved(displayId: Int) {}

    fun close() {
        closed = true
        displays.unregisterDisplayListener(this)
        audio?.stop()
        projection?.unregisterCallback(projectionCallback)
        projection?.stop()
        display?.release()
        surface?.release()
        release()
    }
}

internal class WebRtcStream(
    context: Context,
    queue: Handler,
    id: String,
    send: (JSONObject) -> Unit,
    fail: (String) -> Unit
) : ScreenStream(context, queue, id, send, fail), Observer {
    companion object {
        // WebRTC paces a screen source at the bandwidth estimate and only sends faster once packets would wait
        // 2875 ms on average. That suits slides, but in a live mirror a burst of detail becomes seconds of lag.
        // These are WebRTC's default screen sharing settings with that wait cut to 200 ms.
        private const val FIELD_TRIALS = "WebRTC-ProbingScreenshareBwe/1.0,200,80,40,-60,3/"
        private var available: List<String>? = null
        fun codecs(context: Context): List<String> = available ?: try {
            PeerConnectionFactory.initialize(PeerConnectionFactory.InitializationOptions.builder(context)
                .setEnableInternalTracer(false).createInitializationOptions())
            Logging.enableLogToDebugOutput(Logging.Severity.LS_NONE)
            val names = DefaultVideoEncoderFactory(null, false, true).supportedCodecs.map { it.name }
            listOf("H264", "VP8").filter { it in names }.also { available = it }
        } catch (_: LinkageError) {
            emptyList()
        } catch (_: RuntimeException) {
            emptyList()
        }
    }

    private var helper: SurfaceTextureHelper? = null
    private var egl: EglBase? = null
    private var factory: PeerConnectionFactory? = null
    private var source: VideoSource? = null
    private var track: VideoTrack? = null
    private var pendingMute: RtpTransceiver? = null
    private var peer: PeerConnection? = null
    private lateinit var sender: RtpSender
    private var answered = false
    private val waiting = mutableListOf<IceCandidate>()
    private val timeout = Runnable { if (!closed) fail("connection_failed") }

    override fun open(projection: MediaProjection, withAudio: Boolean) {
        val supported = codecs(context)
        check(supported.isNotEmpty())
        val gl = EglBase.create().also { egl = it }.eglBaseContext
        // Set on the factory: disposing a factory clears trials set globally through initialize().
        val builder = PeerConnectionFactory.builder()
            .setFieldTrials(FIELD_TRIALS)
            .setOptions(PeerConnectionFactory.Options().apply {
                networkIgnoreMask = PeerConnectionFactory.Options.ADAPTER_TYPE_CELLULAR
            })
            .setVideoEncoderFactory(DefaultVideoEncoderFactory(gl, false, true))
        if (withAudio) playback { builder.setAudioDeviceModule(it.prepare(context, projection)) }
        val factory = builder.createPeerConnectionFactory().also { factory = it }
        val source = factory.createVideoSource(true).also { source = it }
        val track = factory.createVideoTrack("screen", source).also { track = it }
        val config = RTCConfiguration(emptyList()).apply {
            sdpSemantics = SdpSemantics.UNIFIED_PLAN
            tcpCandidatePolicy = TcpCandidatePolicy.DISABLED
        }
        val pc = checkNotNull(factory.createPeerConnection(config, this)).also { peer = it }
        val sendOnly = RtpTransceiver.RtpTransceiverInit(
            RtpTransceiver.RtpTransceiverDirection.SEND_ONLY, listOf("display"))
        val tx = pc.addTransceiver(track, sendOnly)
        val codecs = factory.getRtpSenderCapabilities(MediaStreamTrack.MediaType.MEDIA_TYPE_VIDEO)
            .codecs.filter { it.name in supported }.sortedBy { supported.indexOf(it.name) }
        check(tx.setCodecPreferences(codecs).isSuccess)
        sender = tx.sender
        audio?.let {
            val sound = pc.addTransceiver(it.track(factory), sendOnly)
            val opus = factory.getRtpSenderCapabilities(MediaStreamTrack.MediaType.MEDIA_TYPE_AUDIO)
                .codecs.filter { codec -> codec.name.equals("opus", ignoreCase = true) }
            if (opus.isNotEmpty()) sound.setCodecPreferences(opus)
            pendingMute = sound
        }
        helper = checkNotNull(SurfaceTextureHelper.create("Hibiki Screen", gl))
    }

    override fun start(data: Intent, request: String, quality: Profile, withAudio: Boolean, audioFailed: () -> Unit) {
        super.start(data, request, quality, withAudio, audioFailed)
        source!!.capturerObserver.onCapturerStarted(true)
        helper!!.startListening(source!!.capturerObserver::onFrameCaptured)
        queue.postDelayed(timeout, 25000)
        peer!!.createOffer(Description(), MediaConstraints())
    }

    override fun configure(request: String, quality: Profile) {
        val params = sender.parameters
        params.encodings.single().apply {
            maxBitrateBps = quality.bps
            maxFramerate = quality.fps
            scaleResolutionDownBy = 1.0 // Capture directly at the requested size.
        }
        check(sender.setParameters(params))
        super.configure(request, quality)
    }

    override fun output(width: Int, height: Int): Surface {
        val texture = checkNotNull(helper)
        texture.setTextureSize(width, height)
        source!!.adaptOutputFormat(width, height, profile.fps)
        return Surface(texture.surfaceTexture)
    }

    override fun receive(type: String, msg: JSONObject) {
        when (type) {
            "rtc.answer" -> answer(msg.getString("sdp"))
            "rtc.ice" -> candidate(msg.getJSONObject("candidate"))
        }
    }

    private inner class Description(private val remote: Boolean = false) : SdpObserver {
        override fun onCreateSuccess(sdp: SessionDescription) = dispatch {
            peer!!.setLocalDescription(this, sdp)
            send(frame("rtc.offer").put("sdp", sdp.description))
        }
        override fun onSetSuccess() = dispatch {
            if (remote) {
                answered = true
                waiting.forEach { peer!!.addIceCandidate(it) }
                waiting.clear()
            }
        }
        override fun onSetFailure(reason: String) = dispatch { fail("negotiation_failed") }
        override fun onCreateFailure(reason: String) = onSetFailure(reason)
    }

    private fun answer(sdp: String) {
        peer!!.setRemoteDescription(Description(true), SessionDescription(SessionDescription.Type.ANSWER, sdp))
    }

    private fun candidate(data: JSONObject) {
        val candidate = IceCandidate(data.getString("sdpMid"), data.getInt("sdpMLineIndex"),
            data.getString("candidate"))
        if (answered) peer!!.addIceCandidate(candidate)
        else if (waiting.size < 64) waiting.add(candidate)
    }

    override fun onIceCandidate(ice: IceCandidate) = dispatch {
        if (" typ host" in ice.sdp) send(frame("rtc.ice").put("candidate", JSONObject()
            .put("sdpMid", ice.sdpMid).put("sdpMLineIndex", ice.sdpMLineIndex).put("candidate", ice.sdp)))
    }

    override fun onConnectionChange(state: PeerConnectionState) = dispatch {
        when (state) {
            PeerConnectionState.CONNECTED -> {
                // Reconnecting must not undo a manual volume change.
                if (pendingMute?.currentDirection == RtpTransceiver.RtpTransceiverDirection.SEND_ONLY)
                    audio?.mutePhone(context)
                pendingMute = null
                queue.removeCallbacks(timeout)
                queue.removeCallbacks(stats)
                queue.postDelayed(stats, 1000)
            }
            PeerConnectionState.DISCONNECTED -> queue.postDelayed(timeout, 8000)
            PeerConnectionState.FAILED -> fail("connection_failed")
            else -> Unit
        }
    }

    private var last: RTCStats? = null
    private val stats = object : Runnable {
        override fun run() {
            peer?.getStats { report -> dispatch {
                val rows = report.statsMap.values
                val row = rows.firstOrNull { it.type == "outbound-rtp" && it.members["kind"] == "video" }
                val prev = last
                if (row != null && prev != null && row.timestampUs > prev.timestampUs) {
                    val data = row.members
                    fun delta(key: String) =
                        ((data[key] as? Number)?.toDouble() ?: 0.0) - ((prev.members[key] as? Number)?.toDouble() ?: 0.0)
                    // Average milliseconds per item over the last second, to show where latency builds up.
                    fun ms(total: String, count: String) = delta(count).let { if (it > 0) (delta(total) * 1000 / it).roundToInt() else 0 }
                    val pair = (rows.firstOrNull { it.type == "transport" }?.members?.get("selectedCandidatePairId") as? String)
                        ?.let { report.statsMap[it] }
                    send(frame("mirror.stats").put("width", data["frameWidth"]).put("height", data["frameHeight"])
                        .put("fps", data["framesPerSecond"] ?: 0).put("frames_dropped", data["framesDropped"])
                        .put("bitrate_bps", (delta("bytesSent") * 8e6 / (row.timestampUs - prev.timestampUs)).toLong())
                        .put("encode_ms", ms("totalEncodeTime", "framesEncoded"))
                        .put("send_delay_ms", ms("totalPacketSendDelay", "packetsSent"))
                        .put("encoder", data["encoderImplementation"]).put("limit", data["qualityLimitationReason"])
                        .put("estimate_bps", pair?.members?.get("availableOutgoingBitrate")))
                }
                if (row != null) last = row
                queue.postDelayed(this, 1000)
            } }
        }
    }

    override fun onIceCandidatesRemoved(ice: Array<out IceCandidate>) {}
    override fun onIceConnectionReceivingChange(receiving: Boolean) {}
    override fun onIceConnectionChange(state: IceConnectionState) {}
    override fun onSignalingChange(state: SignalingState) {}
    override fun onIceGatheringChange(state: IceGatheringState) {}
    override fun onAddStream(stream: MediaStream) {}
    override fun onRemoveStream(stream: MediaStream) {}
    override fun onDataChannel(channel: DataChannel) {}
    override fun onRenegotiationNeeded() {}

    override fun release() {
        queue.removeCallbacks(timeout)
        queue.removeCallbacks(stats)
        helper?.stopListening()
        source?.capturerObserver?.onCapturerStopped()
        peer?.dispose()
        audio?.release()
        track?.dispose()
        source?.dispose()
        helper?.dispose()
        factory?.dispose()
        egl?.release()
    }
}
