import { invoke } from "@tauri-apps/api/core";
import { el, label, metrics, preference, selected, transportLabel, wantsControl, type Phone } from "./quality";
import "./mirror.css";

const open = el("open-mirror") as HTMLButtonElement;
const note = el("mirror-note");
const modes = el("modes").querySelectorAll<HTMLButtonElement>("button");
const controlText = {
  active: ["Accessibility aktif", "Mouse, navigasi & keyboard (Android 13+)"],
  native: ["Kendali ADB aktif", "Mouse & navigasi lewat scrcpy"],
  remote: ["Mirror + Remote", "Setujui kendali di HP"],
  view: ["Pantau saja", "Tanpa akses input HP"],
};
const descriptions: Record<string, string> = {
  "1080p · 30 fps": "Seimbang dan tajam",
  "720p · 60 fps": "Gerakan lebih mulus",
  "720p · 30 fps": "Untuk Wi-Fi padat",
  "480p · 15 fps": "Hemat daya",
  "1080p · 60 fps": "Kabel USB",
};

export function renderMirror(phone: Phone | null, name: string) {
  const caps = phone?.capabilities;
  el("mirror-name").textContent = name && name + " · ";
  const usb = phone?.transport === "usb";
  const relay = phone?.transport === "relay";
  el("mirror-online").hidden = !phone;
  el("mirror-online").lastChild!.textContent = transportLabel(phone);
  el("transport").textContent = transportLabel(phone);
  el("qualities").replaceChildren();
  el("target").textContent = "";
  open.disabled = true;
  const showMode = (active = false, native = false) => {
    const remote = !!phone && wantsControl(phone);
    for (const button of modes) {
      button.disabled = !phone;
      button.setAttribute("aria-pressed", String(!!phone && remote === (button.dataset.mode === "remote")));
      button.onclick = () => {
        localStorage.setItem(preference(phone!, "control"), button.dataset.mode!);
        showMode();
      };
    }
    [el("control-mode").textContent, el("control-detail").textContent] =
      controlText[active ? native ? "native" : "active" : remote ? "remote" : "view"];
  };
  const reset = () => {
    el("transport").textContent = transportLabel(phone);
    el("codec").textContent = caps?.codecs.join(" / ") || "WebRTC";
    el("network-stat").textContent = !phone ? "Hubungkan HP" : usb ? "ADB reverse" : relay ? "Hanya notifikasi" : phone.ip;
    el("encryption").textContent = usb ? "WebCodecs · TLS" : "WebRTC · DTLS-SRTP";
    el("actual").textContent = "Kualitas mengikuti resolusi sumber dan kondisi " + (usb ? "encoder HP." : "jaringan.");
    showMode();
  };
  reset();
  metrics.onmessage = ({data}) => {
    if (data.session !== phone?.id) return;
    if (!data.active) return reset();
    showMode(data.control, data.native);
    el("codec").textContent = data.codec;
    if (data.latency.startsWith("ADB ")) {
      el("transport").textContent = data.latency;
      el("encryption").textContent = "scrcpy · ADB";
    }
    el("network-stat").textContent = data.latency;
    if (!data.latency.startsWith("ADB ")) el("encryption").textContent = usb ? "TLS aktif" : "DTLS-SRTP aktif";
    el("actual").textContent = data.actual;
  };
  if (!phone || !caps?.codecs.length || !caps.profiles.length) {
    note.textContent = !phone ? "Hubungkan kembali HP untuk memulai mirror."
      : relay ? "Mirror belum tersedia lewat internet. Hubungkan HP lewat Wi-Fi yang sama atau kabel USB."
      : "Mirror belum tersedia. Pastikan aplikasi HP sudah diperbarui dan mendukung WebRTC.";
    return;
  }
  note.textContent = caps.adb
    ? "ADB USB atau Wireless Debugging yang sudah diizinkan dapat langsung membagikan layar dan audio. Jika ADB tidak tersedia, setujui izin Android di HP."
    : "Setujui berbagi seluruh layar di HP. Di Android 10+, atur audio untuk mirror berikutnya di Hibiki Link → Pengaturan → Privasi & Mirror.";
  function choose() {
    const target = label(selected(phone!));
    el("target").textContent = target;
    for (const button of el("qualities").children)
      button.setAttribute("aria-pressed", String(button.getAttribute("aria-label") === target));
  }
  for (const profile of caps.profiles) {
    const title = label(profile);
    const button = document.createElement("button");
    const detail = document.createElement("small");
    button.setAttribute("aria-label", title);
    detail.textContent = descriptions[title] ?? "Wi-Fi";
    button.append(title, detail);
    button.onclick = () => {
      localStorage.setItem(preference(phone), title);
      choose();
    };
    el("qualities").append(button);
  }
  choose();
  open.disabled = false;
  open.onclick = async () => {
    try { await invoke("open_mirror", { session: phone.id }); }
    catch (error) { note.textContent = String(error); }
  };
}
