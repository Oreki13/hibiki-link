import { invoke } from "@tauri-apps/api/core";
import { el, label, metrics, preference, selected, transportLabel, wantsControl, type Phone } from "./quality";
import "./mirror.css";

const open = el("open-mirror") as HTMLButtonElement;
const note = el("mirror-note");
const modes = el("modes").querySelectorAll<HTMLButtonElement>("button");
const controlText = {
  active: ["Accessibility aktif", "Mouse, navigasi & keyboard (Android 13+)"],
  remote: ["Mirror + Remote", "Butuh Accessibility & izin di HP"],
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
  el("mirror-online").hidden = !phone;
  el("mirror-online").lastChild!.textContent = transportLabel(phone);
  el("transport").textContent = transportLabel(phone);
  el("qualities").replaceChildren();
  el("target").textContent = "";
  open.disabled = true;
  const showMode = (active = false) => {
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
      controlText[active ? "active" : remote ? "remote" : "view"];
  };
  const reset = () => {
    el("codec").textContent = caps?.codecs.join(" / ") || "WebRTC";
    el("network-stat").textContent = !phone ? "Hubungkan HP" : usb ? "ADB reverse" : phone.ip;
    el("encryption").textContent = usb ? "WebCodecs · TLS" : "WebRTC · DTLS-SRTP";
    el("actual").textContent = "Kualitas mengikuti resolusi sumber dan kondisi " + (usb ? "encoder HP." : "jaringan.");
    showMode();
  };
  reset();
  metrics.onmessage = ({data}) => {
    if (data.session !== phone?.id) return;
    if (!data.active) return reset();
    showMode(data.control);
    el("codec").textContent = data.codec;
    el("network-stat").textContent = data.latency;
    el("encryption").textContent = usb ? "TLS aktif" : "DTLS-SRTP aktif";
    el("actual").textContent = data.actual;
  };
  if (!phone || !caps?.codecs.length || !caps.profiles.length) {
    note.textContent = !phone ? "Hubungkan kembali HP untuk memulai mirror."
      : "Mirror belum tersedia. Pastikan aplikasi HP sudah diperbarui dan mendukung WebRTC.";
    return;
  }
  note.textContent = "Setujui berbagi seluruh layar di HP. Untuk memilih audio di Android 10+, matikan Langsung buka izin Android di Pengaturan HP → Privasi & Mirror.";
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
