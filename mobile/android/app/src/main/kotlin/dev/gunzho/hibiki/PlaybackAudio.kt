package dev.gunzho.hibiki

import android.Manifest.permission.RECORD_AUDIO
import android.annotation.TargetApi
import android.content.Context
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioManager.STREAM_MUSIC
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.SystemClock
import org.webrtc.AudioSource
import org.webrtc.AudioTrack
import org.webrtc.MediaConstraints
import org.webrtc.PeerConnectionFactory
import org.webrtc.audio.JavaAudioDeviceModule
import java.nio.ByteBuffer

// One playback recorder per projection. On Wi-Fi WebRTC owns the audio thread, encoding and pacing.
// Over USB, UsbStream reads the same recorder and sends PCM as is.
internal class PlaybackAudio(private val failed: () -> Unit) {
    companion object {
        // 48 kHz mono PCM 16-bit, the format both transports send.
        const val RATE = 48000
        fun permitted(context: Context) = context.checkSelfPermission(RECORD_AUDIO) == PERMISSION_GRANTED
    }

    private var recorder: AudioRecord? = null
    private var module: JavaAudioDeviceModule? = null
    private var source: AudioSource? = null
    private var track: AudioTrack? = null
    private var mutedOutput: AudioManager? = null
    @Volatile private var stopped = false

    @TargetApi(29)
    fun record(context: Context, projection: MediaProjection): AudioRecord {
        check(permitted(context))
        val capture = AudioPlaybackCaptureConfiguration.Builder(projection)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()
        val format = AudioFormat.Builder().setSampleRate(RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()
        val input = AudioRecord.Builder().setAudioFormat(format)
            .setAudioPlaybackCaptureConfig(capture).build().also { recorder = it }
        input.startRecording()
        check(input.recordingState == AudioRecord.RECORDSTATE_RECORDING)
        return input
    }

    @TargetApi(29)
    fun prepare(context: Context, projection: MediaProjection): JavaAudioDeviceModule {
        val input = record(context, projection)
        return JavaAudioDeviceModule.builder(context)
            .setInputSampleRate(RATE)
            .setUseHardwareAcousticEchoCanceler(false)
            .setUseHardwareNoiseSuppressor(false)
            .setAudioBufferCallback { buffer, _, _, _, _, _ ->
                read(input, buffer)
                System.nanoTime()
            }
            .createAudioDeviceModule().also {
                module = it
                // Disable WebRTC's microphone before the module is attached to the factory.
                it.setAudioRecordEnabled(false)
            }
    }

    // Blocks for one buffer, which clocks the sender. Returns the bytes read, 0 once stopped.
    // In WebRTC's external mode an unfilled buffer is 10 ms of silence.
    fun read(input: AudioRecord, buffer: ByteBuffer): Int {
        if (stopped) {
            SystemClock.sleep(10)
            return 0
        }
        buffer.clear()
        val count = try { input.read(buffer, buffer.capacity()) } catch (_: RuntimeException) { -1 }
        if (count <= 0 && !stopped) {
            stopped = true
            failed()
        }
        return count.coerceAtLeast(0)
    }

    fun track(factory: PeerConnectionFactory): AudioTrack {
        val constraints = MediaConstraints().apply {
            for (key in listOf("googEchoCancellation", "googAutoGainControl", "googNoiseSuppression", "googHighpassFilter"))
                mandatory.add(MediaConstraints.KeyValuePair(key, "false"))
        }
        val audio = factory.createAudioSource(constraints).also { source = it }
        return factory.createAudioTrack("playback", audio).also { track = it }
    }

    // Mute the media stream once, preserving Android's volume index and any earlier mute.
    fun mutePhone(context: Context) {
        if (stopped) return
        try {
            val output = context.getSystemService(AudioManager::class.java)
            if (output.isVolumeFixed || output.isStreamMute(STREAM_MUSIC) ||
                output.getStreamVolume(STREAM_MUSIC) == 0) return
            output.adjustStreamVolume(STREAM_MUSIC, AudioManager.ADJUST_MUTE, 0)
            if (output.isStreamMute(STREAM_MUSIC)) mutedOutput = output
        } catch (_: SecurityException) {
            // Device policy may forbid adjusting volume. Keep forwarding audio.
        }
    }

    fun stop() {
        stopped = true
        runCatching { recorder?.stop() }
        val output = mutedOutput ?: return
        mutedOutput = null
        runCatching {
            if (output.isStreamMute(STREAM_MUSIC))
                output.adjustStreamVolume(STREAM_MUSIC, AudioManager.ADJUST_UNMUTE, 0)
        }
    }

    fun release() {
        track?.dispose()
        source?.dispose()
        module?.release()
        recorder?.release()
    }
}
