import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { el, metrics, muteMirrorKey, preference, selected, wantsControl, type Phone } from "./quality";
import { remoteKeyboard } from "./keyboard";
import { UsbMedia, usbSupported } from "./usb";

interface Signal {
  native?: boolean;
  pending?: boolean;
  keyboard?: boolean;
  editor_id?: string;
  type: string;
  sdp: string;
  candidate: RTCIceCandidateInit;
  code: string;
  width: number;
  height: number;
  geometry_id: number;
  audio?: boolean;
  wireless?: boolean;
  bitrate_bps: number;
  fps: number;
  encode_ms?: number;
  send_delay_ms?: number;
  encoder?: string;
  limit?: string;
  estimate_bps?: number;
}

const session = new URLSearchParams(location.search).get("session");
const video = document.querySelector("video")!;
const view = getCurrentWindow();
const errors: Record<string, string> = {
  permission_denied: "Izin berbagi layar ditolak di HP.",
  projection_stopped: "Berbagi layar dihentikan oleh Android.",
  timeout: "Permintaan kedaluwarsa. Coba lagi saat HP siap.",
  capture_failed: "HP gagal memulai capture. Coba kualitas lebih rendah.",
  unsupported_quality: "Kualitas ini tidak didukung HP.",
  connection_failed: "Periksa Wi-Fi, isolasi klien router, dan izin firewall Windows.",
  negotiation_failed: "Tidak ada format video yang cocok.",
  decoder_unavailable: "WebView2 gagal mendekode H.264 dari HP. Coba kualitas lebih rendah.",
};
function signal(type: string, payload = {}, events?: Channel<Signal | ArrayBuffer>) {
  return invoke("mirror_signal", {session, frame: {type, ...payload}, events});
}

// WebCodecs for scrcpy or USB, WebRTC for MediaProjection over Wi-Fi.
type Link = RTCPeerConnection | UsbMedia;
let current: Link | undefined;
const ready = (link = current) => link instanceof RTCPeerConnection ? !!link.remoteDescription : !!link?.ready;
const usb = () => activePhone?.transport === "usb";
let adb = false;
const route = () => adb ? "ADB · scrcpy" : usb() ? "Kabel USB" : "Wi-Fi lokal";
let timer: number;
let configured = "";
let qualityKey = "";
let sent: string | null = null;
let activePhone: Phone;
// Every stream starts view-only. Input is sent only after the phone answers control.granted.
let control: "off" | "pending" | "active" | "denied" = "off";
let native = false;
let geometry: Signal | undefined;
// The previous inbound-rtp row, for per-second averages of the receiver's latency.
let inbound: Record<string, number> | undefined;
// End-to-end latency per leg, summed over frames until the next stats tick: captured on the phone
// (WebRTC converts that time to this PC's clock), last packet received, then shown on screen.
// WebView2 can leave captureTime out, so each leg is counted on its own.
const legs = () => ({ received: { sum: 0, count: 0 }, shown: { sum: 0, count: 0 } });
let frames = legs();

const controlNotes: Record<string, string> = {
  pending: "Setujui kendali di HP",
  denied: "Kendali tidak diizinkan HP",
};

const keyboard = remoteKeyboard(input);
const warning = el("control-warning");
el("dismiss-warning").onclick = () => { warning.hidden = true; };

const pcAudio = el("pc-audio");
const sound = el("sound");
const volume = document.querySelector<HTMLInputElement>("#volume")!;
const volumeValue = el("volume-value");
const audioKey = "mirror.audio";

type AudioPreference = { level: number; muted: boolean };

function loadAudioPreference(): AudioPreference {
  try {
    const saved = JSON.parse(localStorage.getItem(audioKey) ?? "null") as Partial<AudioPreference> | null;
    if (typeof saved?.level === "number" && Number.isInteger(saved.level) &&
        saved.level > 0 && saved.level <= 100 && typeof saved.muted === "boolean") {
      return { level: saved.level, muted: saved.muted };
    }
  } catch {
    // An unreadable preference falls back to the default.
  }
  return { level: 100, muted: false };
}

const audioPreference = loadAudioPreference();

function setSound(enabled: boolean) {
  video.volume = audioPreference.level / 100;
  video.muted = !enabled;
  const level = enabled ? audioPreference.level : 0;
  volume.valueAsNumber = level;
  volumeValue.textContent = level + "%";
  volume.setAttribute("aria-valuetext", volumeValue.textContent);
  sound.setAttribute("aria-pressed", String(enabled));
  sound.title = enabled ? "Bisukan audio HP di PC" : "Putar audio HP di PC";
  sound.querySelector(".icon")!.textContent = enabled ? "volume_up" : "volume_off";
}

function changeSound(level: number) {
  // Keep the last audible level so the speaker button can restore it after mute.
  if (level > 0) audioPreference.level = level;
  audioPreference.muted = level === 0;
  setSound(!audioPreference.muted);
  localStorage.setItem(audioKey, JSON.stringify(audioPreference));
}

sound.onclick = () => {
  changeSound(video.muted ? audioPreference.level : 0);
  keyboard.focus();
};

volume.oninput = () => changeSound(volume.valueAsNumber);

function showAudio(available: boolean) {
  pcAudio.hidden = !available;
  setSound(available && !audioPreference.muted);
}

function playMirror(link: Link, stream: MediaStream) {
  showAudio(stream.getAudioTracks().length > 0);
  video.srcObject = stream;
  // Some WebView2 profiles require a user gesture before audible autoplay.
  void video.play().catch(() => {
    if (current !== link) return;
    setSound(false);
    void video.play().catch(() => { if (current === link) failed(); });
  });
}

// Video is negotiated: apply a quality changed while the phone asked, then ask for control.
function negotiated() {
  if (sent !== localStorage.getItem(qualityKey)) changeQuality();
  requestControl();
}

function setControl(state: typeof control, supported = false, useNative = false) {
  resetPointer();
  warning.hidden = true;
  native = useNative;
  keyboard.control(state === "active", supported);
  control = state;
  document.body.dataset.control = state;
  el("stats").textContent = controlNotes[state] ?? (state === "active"
    ? native ? "Kendali ADB" : "Kendali Aksesibilitas"
    : "Pantau saja · " + route());
}

function requestControl() {
  if (!ready()) return;
  const wanted = wantsControl(activePhone);
  if (wanted === (control !== "off")) return;
  setControl(wanted ? "pending" : "off");
  void signal(wanted ? "control.request" : "control.revoke").catch(failed);
}

function notice(title: string, hint: string, retry = false) {
  el("notice").hidden = false;
  el("heading").textContent = title;
  el("hint").textContent = hint;
  el("retry").hidden = !retry;
}

function finish(message: string, retry = true) {
  clearTimeout(timer);
  if (current) {
    current.close();
    current = undefined;
    void signal("mirror.stop").catch(() => {});
  }
  showAudio(false);
  video.srcObject = null;
  document.body.classList.remove("live");
  metrics.postMessage({session, active: false});
  el("latency").textContent = el("resolution").textContent = "";
  geometry = inbound = undefined;
  setControl("off");
  notice("Mirror berhenti", message, retry);
}

const failed = () => finish(usb() ? "Periksa kabel USB dan USB debugging, lalu coba lagi." : errors.connection_failed);
function timeout(seconds: number) {
  clearTimeout(timer);
  timer = window.setTimeout(failed, seconds * 1000);
}

function changeQuality() {
  if (!ready()) return;
  void signal("mirror.configure", { quality: selected(activePhone) }).catch(failed);
}
function syncPopupMute() {
  const muted = localStorage.getItem(muteMirrorKey) === "true";
  void signal("popup.mute", { muted }).catch(() => {});
}

window.addEventListener("storage", event => {
  if (event.key === muteMirrorKey && document.body.classList.contains("live")) syncPopupMute();
  if (event.key === qualityKey) changeQuality();
  if (activePhone && event.key === preference(activePhone, "control")) requestControl();
});

async function stats(pc: RTCPeerConnection, event: Signal) {
  const report = await pc.getStats();
  if (current !== pc || !video.videoWidth) return;
  let latency = "Wi-Fi";
  let codec = "WebRTC";
  let fps = 0;
  let audio = "";
  let row: Record<string, number> | undefined;
  report.forEach(stat => {
    if (stat.type === "candidate-pair" && stat.nominated && stat.currentRoundTripTime != null)
      latency = Math.round(stat.currentRoundTripTime * 1000) + " ms";
    if (stat.type === "inbound-rtp" && stat.kind === "audio" && !pcAudio.hidden) {
      const format = report.get(stat.codecId)?.mimeType?.split("/")[1] ?? "WebRTC";
      const status = video.muted ? "dibisukan di PC" : stat.totalAudioEnergy > 0 ? "diterima" : "menunggu suara";
      audio = "\nAudio " + format + " · " + status;
    }
    if (stat.type === "inbound-rtp" && stat.kind === "video") {
      codec = report.get(stat.codecId)?.mimeType?.split("/")[1] ?? codec;
      fps = Math.round(stat.framesPerSecond ?? 0);
      row = stat;
    }
  });
  // Average milliseconds per frame over the last second; 0 before there are two samples.
  const ms = (total: string, count: string) => {
    const items = (row?.[count] ?? 0) - (inbound?.[count] ?? 0);
    return inbound && items > 0 ? Math.round((row![total] - inbound[total]) * 1000 / items) : 0;
  };
  const buffer = ms("jitterBufferDelay", "jitterBufferEmittedCount"), decode = ms("totalDecodeTime", "framesDecoded");
  inbound = row;
  const mbps = (event.bitrate_bps / 1e6).toFixed(2);
  const resolution = video.videoWidth + " × " + video.videoHeight;
  const dropped = video.getVideoPlaybackQuality().droppedVideoFrames;
  // "?" marks a value an older phone app does not report.
  const known = (value?: number | string, unit = "") => value == null ? "?" : value + unit;
  const perFrame = (leg: { sum: number; count: number }) =>
    known(leg.count ? Math.round(leg.sum / leg.count) : undefined, " ms");
  const endToEnd = "\nUjung ke ujung: HP → diterima PC " + perFrame(frames.received) +
    " · diterima → tampil " + perFrame(frames.shown);
  frames = legs();
  // Running totals since the stream started, to see what jumps when the video stutters.
  const faults = "\nGangguan sejak mulai: paket hilang " + known(row?.packetsLost) + " · NACK " + known(row?.nackCount) +
    " · PLI " + known(row?.pliCount) + " · keyframe " + known(row?.keyFramesDecoded) + " · dibuang sebelum decode " +
    known(row?.framesDropped) + " · macet " + known(row?.freezeCount, "×") + " (" +
    known(row?.totalFreezesDuration?.toFixed(1), " s") + ")";
  const actual = "Terapan " + configured + " · Diterima " + resolution + " · " + fps +
    " fps · Dikirim " + event.fps + " fps · " + mbps + " Mbps · " + dropped + " frame terlewat" +
    "\nJeda: encode " + known(event.encode_ms, " ms") + " · antrian kirim " + known(event.send_delay_ms, " ms") +
    " · RTT " + latency + " · buffer " + buffer + " ms · decode " + decode + " ms" +
    "\nEncoder " + known(event.encoder) + " · pembatas " + known(event.limit) + " · estimasi jaringan " +
    known(event.estimate_bps == null ? undefined : (event.estimate_bps / 1e6).toFixed(1), " Mbps") + endToEnd + faults + audio;
  show(codec, latency, fps, mbps, actual);
}

// Shared by both links: header, footer, tooltip and the dashboard's metrics.
function show(codec: string, latency: string, fps: number, mbps: string, actual: string) {
  el("resolution").textContent = Math.min(video.videoWidth, video.videoHeight) + "p";
  el("latency").textContent = latency;
  if (!controlNotes[control]) el("stats").textContent = codec + " · " + fps + " fps · " + mbps + " Mbps";
  el("stats").title = actual;
  metrics.postMessage({ session, active: true, codec, latency, actual, control: control === "active", native });
}

// USB and scrcpy use WebCodecs, without RTCPeerConnection stats.
function usbStats(link: UsbMedia, event: Signal) {
  if (!video.videoWidth) return;
  const mbps = (event.bitrate_bps / 1e6).toFixed(2);
  const dropped = video.getVideoPlaybackQuality().droppedVideoFrames;
  const path = adb ? event.wireless ? "ADB Wi-Fi" : "ADB USB" : "USB";
  const source = adb ? "Layar HP " : "Terapan ";
  show("H.264", path, event.fps, mbps, source + configured + " · Diterima " + video.videoWidth + " × " +
    video.videoHeight + " · Dikirim " + event.fps + " fps · " + mbps + " Mbps · " + dropped + " frame terlewat" +
    "\nEncoder " + (event.encoder ?? "?") + " · " + path + (pcAudio.hidden ? "" : "\nAudio PCM · " +
    (video.muted ? "dibisukan di PC" : link.receivedAudio ? "diterima" : "menunggu data")));
}

async function receive(link: Link, event: Signal) {
  const pc = link as RTCPeerConnection;
  switch (event.type) {
    case "mirror.configured":
    case "mirror.geometry":
      resetPointer();
      geometry = event;
      configured = event.width + " × " + event.height;
      if (link instanceof UsbMedia && !link.ready) {
        link.start(!!event.audio);
        playMirror(link, link.stream);
        negotiated();
      }
      if (!video.videoWidth) {
        notice("Menghubungkan video…", "Menunggu frame pertama dari HP.");
        timeout(30);
      }
      break;
    case "rtc.offer": {
      await pc.setRemoteDescription({type: "offer", sdp: event.sdp});
      if (pc !== current) return;
      playMirror(pc, new MediaStream(pc.getReceivers().map(receiver => receiver.track)));
      const answer = await pc.createAnswer();
      await pc.setLocalDescription(answer);
      if (pc !== current) return;
      await signal("rtc.answer", {sdp: answer.sdp});
      negotiated();
      break;
    }
    case "control.granted":
      // A late grant after the user switched to view-only must not leave the phone controllable.
      if (control === "pending") setControl("active", event.keyboard, adb && event.native);
      else void signal("control.revoke").catch(() => {});
      break;
    case "control.fallback":
      if (control === "active" && native) {
        if (event.pending) setControl("pending");
        else {
          resetPointer();
          native = false;
        }
        const cause = event.code === "inject_denied"
          ? "Android menolak input ADB. Di Xiaomi atau POCO, aktifkan USB debugging (Security Settings) di Opsi pengembang, lalu mulai ulang HP."
          : "Koneksi kendali scrcpy terputus. Buka ulang mirror untuk mencoba ADB lagi.";
        el("control-hint").textContent = cause + (event.pending
          ? " Untuk beralih ke Aksesibilitas, aktifkan layanan dan setujui kendali di HP."
          : " Kendali beralih ke Aksesibilitas. Ulangi gerakan tadi.");
        warning.hidden = false;
      }
      break;
    case "control.editor":
      if (control === "active") keyboard.target(event.editor_id);
      break;
    case "control.revoke":
      if (control !== "off") setControl("denied");
      break;
    case "rtc.ice":
      await pc.addIceCandidate(event.candidate);
      break;
    case "mirror.audio":
      showAudio(false);
      break;
    case "mirror.stats":
      if (link instanceof UsbMedia) usbStats(link, event);
      else await stats(pc, event);
      break;
    case "adb.fallback":
      if (adb) fallback();
      break;
    case "error":
      if (adb && event.code === "adb_unavailable") return fallback();
      if (event.code === "connection_failed") failed();
      else finish(errors[event.code] ?? "Video tidak dapat diputar. Coba kualitas lebih rendah.");
      break;
    case "mirror.stop":
      finish("Berbagi layar dihentikan dari HP.");
      break;
    case "disconnected":
      finish("Sesi HP berakhir. Buka kembali mirror dari dashboard.", false);
      break;
  }
}

function peer() {
  const pc = new RTCPeerConnection({iceServers: []});
  pc.onicecandidate = ({candidate}) => {
    if (pc === current && candidate?.type === "host")
      void signal("rtc.ice", {candidate: candidate.toJSON()}).catch(failed);
  };
  pc.onconnectionstatechange = () => {
    if (current !== pc) return;
    if (pc.connectionState === "failed") failed();
    if (pc.connectionState === "disconnected") timeout(8);
    if (pc.connectionState === "connected" && video.videoWidth) clearTimeout(timer);
  };
  return pc;
}

function fallback() {
  finish("ADB tidak tersedia.", false);
  void start(false);
}

async function start(tryAdb = true) {
  notice("Menghubungkan mirror…", tryAdb ? "Memeriksa koneksi ADB ke HP ini." : "Beralih ke izin berbagi layar Android.");
  try {
    const state = await invoke<{sessions: Phone[]; devices: Record<string,string>}>("pairing", {request:{action:"status"}});
    const phone = state.sessions.find(phone => phone.id === session);
    if (!phone?.capabilities?.codecs.length)
      return finish("Buka mirror dari sesi HP yang aktif.", false);
    activePhone = phone;
    const webCodecs = (usb() || (tryAdb && phone.capabilities.adb)) && await usbSupported();
    adb = !!(tryAdb && phone.capabilities.adb && webCodecs);
    if (!adb) notice("Menunggu izin di HP", "Buka Hibiki Link di HP. Ketuk Bagikan layar jika diminta, lalu setujui izin Android untuk seluruh layar.");
    if (usb() ? !webCodecs : !adb && !window.RTCPeerConnection)
      return finish((usb() ? "WebCodecs" : "WebRTC") + " tidak tersedia di WebView2.", false);
    el("phone").textContent = state.devices[phone.device];
    qualityKey = preference(phone);
    sent = localStorage.getItem(qualityKey);
    const link: Link = current = usb() || adb
      ? new UsbMedia(() => { if (link === current) adb ? fallback() : finish(errors.decoder_unavailable); },
        () => { if (!adb) void signal("mirror.keyframe").catch(() => {}); })
      : peer();
    const events = new Channel<Signal | ArrayBuffer>();
    let queue = Promise.resolve();
    events.onmessage = event => {
      // USB frames skip the signal queue: decoding never waits for a slower message.
      if (event instanceof ArrayBuffer) return link === current && link instanceof UsbMedia && link.push(event);
      queue = queue.then(() => link === current ? receive(link, event) : undefined)
        .catch(() => { if (link === current) failed(); });
    };
    if (adb) timer = window.setTimeout(() => { if (link === current && !ready()) fallback(); }, 18000);
    else timeout(95);
    await signal("mirror.start", {quality: selected(phone), control: wantsControl(phone), audio: true, adb}, events);
  } catch { failed(); }
}

function watchFrames() {
  video.requestVideoFrameCallback((_, frame) => {
    const add = (leg: { sum: number; count: number }, ms: number) => { leg.sum += ms; leg.count++; };
    if (frame.receiveTime != null) {
      if (frame.captureTime != null) add(frames.received, frame.receiveTime - frame.captureTime);
      add(frames.shown, frame.expectedDisplayTime - frame.receiveTime);
    }
    watchFrames();
  });
}
watchFrames();

video.onplaying = () => {
  if (!current) return;
  clearTimeout(timer);
  if (!document.body.classList.contains("live")) syncPopupMute();
  document.body.classList.add("live");
  el("notice").hidden = true;
};
const clamp = (n: number, low = 0, high = 1) => Math.min(high, Math.max(low, n));

// The phone image inside the letterboxed video element (object-fit: contain).
function box() {
  const r = video.getBoundingClientRect();
  const scale = Math.min(r.width / video.videoWidth, r.height / video.videoHeight);
  const w = video.videoWidth * scale, h = video.videoHeight * scale;
  return { left: r.left + (r.width - w) / 2, top: r.top + (r.height - h) / 2, w, h };
}

// 0-1 position on the phone image. Clicks on the black margins return null.
function point(e: MouseEvent, edge = false) {
  const b = box();
  let x = (e.clientX - b.left) / b.w, y = (e.clientY - b.top) / b.h;
  if (edge) [x, y] = [clamp(x), clamp(y)];
  return x >= 0 && x <= 1 && y >= 0 && y <= 1 ? { x, y } : null;
}

function input(type: string, payload: object) {
  // During rotation the frame and the phone's geometry briefly disagree. Drop input until they match.
  const ratio = video.videoWidth / video.videoHeight;
  if (control !== "active" || !geometry || !(Math.abs(ratio - geometry.width / geometry.height) < 0.03)) return;
  void signal(type, { ...payload, geometry_id: geometry.geometry_id }).catch(() => {});
}

// scrcpy maps the video frame to the display. Stream pointer events as they
// happen instead of waiting for pointerup and replaying the whole swipe.
function pointer(type: string, payload: object) {
  input(type, { ...payload, width: video.videoWidth, height: video.videoHeight });
}

let press: { x: number; y: number; t: number; id: number } | null = null;
let wheel: { x: number; y: number; dx: number; dy: number; timer: number } | null = null;
function resetPointer() {
  if (press && native) pointer("input.touch", { action: "cancel", x: press.x, y: press.y });
  press = null;
  if (wheel) clearTimeout(wheel.timer);
  wheel = null;
}

video.onpointerdown = e => {
  const p = !press && control === "active" && e.button === 0 ? point(e) : null;
  if (!p) return;
  keyboard.focus();
  press = { ...p, t: e.timeStamp, id: e.pointerId };
  if (native) pointer("input.touch", { action: "down", ...p });
  if (e.isTrusted) video.setPointerCapture(e.pointerId);
};
video.onpointermove = e => {
  if (!native || press?.id !== e.pointerId) return;
  const p = point(e, true);
  if (p) pointer("input.touch", { action: "move", ...p });
};
video.onpointerup = e => {
  if (press?.id !== e.pointerId) return;
  const start = press, end = point(e, true);
  keyboard.focus();
  if (!end) return resetPointer();
  press = null;
  if (native) return pointer("input.touch", { action: "up", ...end });
  const b = box();
  const duration_ms = Math.round(e.timeStamp - start.t);
  if (Math.hypot((end.x - start.x) * b.w, (end.y - start.y) * b.h) < 6)
    input("input.tap", { x: start.x, y: start.y, duration_ms });
  else input("input.swipe", { x: start.x, y: start.y, x2: end.x, y2: end.y, duration_ms });
};
video.onpointercancel = video.onlostpointercapture = e => {
  if (press?.id === e.pointerId) resetPointer();
};
window.addEventListener("blur", resetPointer);

// Android has no wheel input for accessibility services. Batch wheel ticks into one short swipe.
// A new gesture cancels the running one, so each swipe ends before the next batch is sent.
// Starting away from the edges avoids Android's back and home gestures.
video.onwheel = e => {
  const p = control === "active" ? point(e) : null;
  if (!p) return;
  e.preventDefault();
  if (native) {
    const unit = e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 100 : 1;
    return pointer("input.scroll", { ...p, dx: e.deltaX / unit, dy: e.deltaY / unit });
  }
  if (!wheel) {
    const timer = window.setTimeout(() => {
      const { x, y, dx, dy } = wheel!, b = box();
      wheel = null;
      if (dx || dy) input("input.swipe", { x, y, x2: clamp(x - dx / b.w), y2: clamp(y - dy / b.h), duration_ms: 200 });
    }, 300);
    wheel = { x: clamp(p.x, 0.1, 0.9), y: clamp(p.y, 0.1, 0.9), dx: 0, dy: 0, timer };
  }
  wheel.dx += e.deltaX;
  wheel.dy += e.deltaY;
};

document.querySelectorAll<HTMLButtonElement>("#keys button").forEach(button => {
  button.onclick = () => input(native ? "input.native_key" : "input.global", { action: button.dataset.key });
});

el("retry").onclick = () => start();
el("maximize").onclick = () => view.toggleMaximize();
el("close").onclick = el("stop").onclick = () => view.close();
window.addEventListener("pagehide", () => finish("Jendela ditutup.", false));
void start();
