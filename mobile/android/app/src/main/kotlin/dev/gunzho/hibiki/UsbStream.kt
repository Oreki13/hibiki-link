package dev.gunzho.hibiki

import android.content.Context
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.util.Size
import android.view.Surface
import org.json.JSONObject
import java.io.BufferedOutputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

private const val AVC = MediaFormat.MIMETYPE_VIDEO_AVC
private const val KEY = 1
private const val AUDIO = 2

// USB only: opens the video socket with the control channel's device key, desktop pin and session.
internal class VideoSocket(val session: String, val open: () -> Socket)

// USB mirror (doc 04 · Video melalui USB): H.264 from MediaCodec and PCM playback audio over one
// mTLS socket through ADB reverse. Frame: payload length u32, PTS µs u64, flags u8 (bit 0
// keyframe, bit 1 audio), payload, big-endian. Socket I/O and encoder callbacks run on `io`.
internal class UsbStream(
    context: Context,
    queue: Handler,
    id: String,
    send: (JSONObject) -> Unit,
    fail: (String) -> Unit,
    private val link: VideoSocket,
    private val token: String
) : ScreenStream(context, queue, id, send, fail) {
    companion object {
        // The first AVC encoder in list order, the one createEncoderByType would pick.
        private val avc by lazy {
            MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
                .firstOrNull { it.isEncoder && it.supportedTypes.any { type -> type.equals(AVC, true) } }
        }
        fun supported() = avc != null
    }

    private val chosen = checkNotNull(avc)
    private val io = HandlerThread("Hibiki USB").apply { start() }
    private val writer = Handler(io.looper)
    private val origin = System.nanoTime() / 1000
    @Volatile private var socket: Socket? = null
    @Volatile private var out: DataOutputStream? = null
    @Volatile private var encoder: MediaCodec? = null
    private var previous: MediaCodec? = null
    private var sound: Thread? = null
    private var width = 0
    private var height = 0
    private val frames = AtomicInteger()
    private val bytes = AtomicLong()

    override fun open(projection: MediaProjection, withAudio: Boolean) {
        // Runs before the first encoder exists, so its callbacks on the same thread come after.
        writer.post {
            try {
                val connection = link.open().also { socket = it }
                val header = JSONObject().put("v", 1).put("session_id", link.session)
                    .put("stream_id", id).put("token", token).toString().toByteArray()
                val stream = DataOutputStream(BufferedOutputStream(connection.getOutputStream(), 1 shl 16))
                stream.writeInt(header.size)
                stream.write(header)
                stream.flush()
                out = stream
                dispatch { audio?.mutePhone(context) }
            } catch (_: Exception) {
                dispatch { fail("connection_failed") }
            }
        }
        if (withAudio) playback {
            val input = it.record(context, projection)
            sound = thread(name = "Hibiki USB audio") {
                val buffer = ByteBuffer.allocateDirect(PlaybackAudio.RATE / 50 * 2) // 20 ms
                val chunk = ByteArray(buffer.capacity())
                while (!closed) {
                    val count = it.read(input, buffer)
                    if (count <= 0) continue
                    buffer.get(chunk, 0, count)
                    write(AUDIO, System.nanoTime() / 1000, chunk, count)
                }
            }
        }
        queue.postDelayed(stats, 1000)
    }

    // Encoders differ: some cap one side at 1920 or take 1080p at 30 fps only. Shrink, keeping the
    // aspect ratio, until this one accepts the size at the profile's rate, or at its own top rate
    // (with Surface input the rate is only a hint). At least 8-aligned. If no size passes, configure
    // decides at full size.
    override fun fit(width: Int, height: Int): Size {
        val caps = chosen.getCapabilitiesForType(AVC).videoCapabilities
        fun at(scale: Double) = Size(aligned((width * scale).toInt(), maxOf(8, caps?.widthAlignment ?: 8)),
            aligned((height * scale).toInt(), maxOf(8, caps?.heightAlignment ?: 8)))
        if (caps == null) return at(1.0)
        val rate = minOf(profile.fps, caps.supportedFrameRates.upper).toDouble()
        var scale = 1.0
        while (scale > 0.2) {
            val size = at(scale)
            if (caps.areSizeAndRateSupported(size.width, size.height, rate)) return size
            scale *= 0.9
        }
        return at(1.0)
    }

    // A new encoder per size and quality: it starts with SPS, PPS and a keyframe. The current one
    // keeps the display's surface valid until switched(). Some SoCs run one session at a time: if
    // the new one fails, stop the current one first and try once more.
    override fun output(width: Int, height: Int): Surface = try {
        encode(width, height)
    } catch (e: Exception) {
        val current = encoder ?: throw e
        encoder = null
        retire(current, wait = true)
        encode(width, height)
    }

    private fun encode(width: Int, height: Int): Surface {
        val format = MediaFormat.createVideoFormat(AVC, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, profile.bps)
            setInteger(MediaFormat.KEY_FRAME_RATE, profile.fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
            // A still screen sends no frames. Repeat the last one so a new decoder never waits long.
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000)
            if (Build.VERSION.SDK_INT >= 29) setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, profile.fps.toFloat())
        }
        val codec = MediaCodec.createEncoderByType(AVC)
        var input: Surface? = null
        try {
            codec.setCallback(Output(), writer)
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            input = codec.createInputSurface()
            // Current before its first output: the replaced encoder's remaining frames are dropped.
            previous = encoder
            encoder = codec
            codec.start()
            this.width = width
            this.height = height
            return input
        } catch (e: Exception) {
            if (encoder === codec) encoder = previous.also { previous = null }
            input?.release()
            codec.release()
            throw e
        }
    }

    override fun receive(type: String, msg: JSONObject) {
        if (type == "mirror.keyframe") encoder?.setParameters(Bundle().apply {
            putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)
        })
    }

    private inner class Output : MediaCodec.Callback() {
        private var config = ByteArray(0)

        override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            try {
                val buffer = codec.getOutputBuffer(index)
                // Only the current encoder: frames of a replaced one would follow the new keyframe.
                if (codec === encoder && buffer != null && info.size > 0) {
                    val data = ByteArray(info.size)
                    buffer.position(info.offset)
                    buffer.get(data)
                    when {
                        // As in libwebrtc: a config buffer holds SPS and PPS, even if also flagged key.
                        info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0 -> config = data
                        // Every keyframe carries SPS and PPS, so the desktop can start from any of them.
                        info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0 ->
                            write(KEY, info.presentationTimeUs, config + data)
                        else -> write(0, info.presentationTimeUs, data)
                    }
                }
                codec.releaseOutputBuffer(index, false)
            } catch (_: IllegalStateException) {
                // A replaced or released encoder.
            }
        }

        override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
            if (codec === encoder) dispatch { fail("stream_failed") }
        }
        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {}
        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {}
    }

    // Video and audio threads share the socket. Nothing is sent before the header.
    private fun write(flags: Int, us: Long, payload: ByteArray, size: Int = payload.size) {
        val stream = out ?: return
        try {
            synchronized(stream) {
                stream.writeInt(size)
                stream.writeLong((us - origin).coerceAtLeast(0))
                stream.writeByte(flags)
                stream.write(payload, 0, size)
                stream.flush()
            }
            if (flags and AUDIO == 0) {
                frames.incrementAndGet()
                bytes.addAndGet(size.toLong())
            }
        } catch (_: IOException) {
            out = null
            dispatch { fail("connection_failed") }
        }
    }

    private val stats = object : Runnable {
        override fun run() {
            send(frame("mirror.stats").put("width", width).put("height", height)
                .put("fps", frames.getAndSet(0)).put("bitrate_bps", bytes.getAndSet(0) * 8)
                .put("frames_dropped", 0).put("encoder", encoder?.name))
            queue.postDelayed(this, 1000)
        }
    }

    override fun switched() {
        previous?.let { retire(it) }
        previous = null
    }

    // Stop on the io thread, after any output callback still copying from this encoder's buffers.
    private fun retire(codec: MediaCodec, wait: Boolean = false) {
        val done = CountDownLatch(1)
        writer.post {
            runCatching { codec.stop() }
            codec.release()
            done.countDown()
        }
        if (wait) done.await(2, TimeUnit.SECONDS)
    }

    override fun release() {
        queue.removeCallbacks(stats)
        switched()
        encoder?.let { retire(it) }
        encoder = null
        // Closing the socket unblocks a write in progress on the io thread.
        runCatching { socket?.close() }
        writer.post { runCatching { socket?.close() } }
        io.quitSafely()
        // audio.stop() already ended the blocking read. Release the recorder after the thread left it.
        sound?.join(500)
        audio?.release()
    }
}
