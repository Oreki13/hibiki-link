// USB mirror (doc 04 · Video melalui USB). Rust forwards each frame from the phone as
// [PTS µs u64][flags u8][payload], big-endian. Flags: bit 0 keyframe, bit 1 PCM audio.
// WebCodecs decodes H.264 Annex B into the same <video> element Wi-Fi uses, so input mapping,
// the speaker button and frame counters work unchanged.

// Chromium's breakout box: turns VideoFrame and AudioData into a live MediaStreamTrack.
declare class MediaStreamTrackGenerator<T> extends MediaStreamTrack {
  constructor(init: { kind: "video" | "audio" });
  readonly writable: WritableStream<T>;
}

const KEY = 1, AUDIO = 2, STEREO = 4;
// 48 kHz signed 16-bit PCM. MediaProjection is mono, scrcpy is stereo.
const RATE = 48000;

// Checked before the phone is asked to share. Phones send High profile or lower; the stream's own
// codec string is applied on its first keyframe.
export const usbSupported = async () => "VideoDecoder" in window && "MediaStreamTrackGenerator" in window &&
  !!(await VideoDecoder.isConfigSupported({ codec: "avc1.640033" }).catch(() => undefined))?.supported;

// Write, then close: the generator closes frames it accepts, close() again is a no-op.
function write<T extends VideoFrame | AudioData>(writer: WritableStreamDefaultWriter<T>, item: T) {
  void writer.write(item).catch(() => {}).finally(() => item.close());
}

export class UsbMedia {
  readonly stream = new MediaStream();
  ready = false;
  receivedAudio = false;
  #frames: WritableStreamDefaultWriter<VideoFrame>;
  #sound?: WritableStreamDefaultWriter<AudioData>;
  #decoder: VideoDecoder;
  #sps = "";
  #behind = false;
  #asked = 0;

  constructor(failed: () => void, private keyframe: () => void) {
    // The video track exists from the start: frames may arrive before mirror.configured.
    const video = new MediaStreamTrackGenerator<VideoFrame>({ kind: "video" });
    this.#frames = video.writable.getWriter();
    this.stream.addTrack(video);
    this.#decoder = new VideoDecoder({ output: frame => write(this.#frames, frame), error: failed });
  }

  // On the first mirror.configured, which says whether the phone sends audio.
  start(audio: boolean) {
    this.ready = true;
    if (!audio) return;
    const sound = new MediaStreamTrackGenerator<AudioData>({ kind: "audio" });
    this.#sound = sound.writable.getWriter();
    this.stream.addTrack(sound);
  }

  push(data: ArrayBuffer) {
    const view = new DataView(data);
    const timestamp = Number(view.getBigUint64(0)), flags = view.getUint8(8);
    const payload = new Uint8Array(data, 9);
    if (flags & AUDIO) {
      const numberOfChannels = flags & STEREO ? 2 : 1;
      const numberOfFrames = Math.floor(payload.length / (2 * numberOfChannels));
      if (this.#sound && numberOfFrames) {
        const samples = new AudioData({
          format: "s16", sampleRate: RATE, numberOfChannels, numberOfFrames, timestamp,
          data: payload.subarray(0, numberOfFrames * 2 * numberOfChannels),
        });
        void this.#sound.write(samples).then(() => { this.receivedAudio = true; })
          .catch(() => {}).finally(() => samples.close());
      }
      return;
    }
    const decoder = this.#decoder;
    if (decoder.state === "closed") return;
    if (flags & KEY) {
      // The phone puts SPS and PPS before every keyframe. A new SPS (size or level) needs a new config.
      const sps = parameterSet(payload);
      if (sps && sps !== this.#sps) {
        this.#sps = sps;
        decoder.configure({ codec: "avc1." + sps.slice(2, 8), optimizeForLatency: true });
      }
      this.#behind = false;
    } else if (this.#behind || decoder.state !== "configured" || decoder.decodeQueueSize > 6) {
      // Behind, or no keyframe yet: skip to the next keyframe rather than build up latency. Ask
      // again each second: a request can be lost before mirror.configured or in an encoder swap.
      const now = performance.now();
      if (now - this.#asked > 1000) {
        this.#asked = now;
        this.keyframe();
      }
      this.#behind = true;
      return;
    }
    if (decoder.state === "configured")
      decoder.decode(new EncodedVideoChunk({ type: flags & KEY ? "key" : "delta", timestamp, data: payload }));
  }

  close() {
    if (this.#decoder.state !== "closed") this.#decoder.close();
    this.stream.getTracks().forEach(track => track.stop());
  }
}

// The SPS NAL unit (type 7) as hex, from its header byte to the next start code.
// Bytes 1-3 are profile, constraints and level: the avc1.PPCCLL codec string.
function parameterSet(data: Uint8Array) {
  const start = (from: number) => {
    for (let i = from; i + 3 < data.length; i++)
      if (data[i] === 0 && data[i + 1] === 0 && data[i + 2] === 1) return i + 3;
    return -1;
  };
  for (let i = start(0); i > 0; i = start(i)) {
    if ((data[i] & 0x1f) !== 7) continue;
    const end = start(i);
    const sps = data.subarray(i, end < 0 ? data.length : end - 3);
    return sps.length > 3 ? Array.from(sps, b => b.toString(16).padStart(2, "0")).join("") : undefined;
  }
}
