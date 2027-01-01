import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { renderMirror } from "./mirror";
import { transportLabel, transportName, type Phone } from "./quality";

interface Snapshot {
  ips: string[];
  ip: string | null;
  port: number;
  qr: string | null;
  remaining: number | null;
  pending: { id: string; code: string; name: string } | null;
  waiting: boolean;
  sessions: Phone[];
  devices: Record<string, string>;
  message: string;
  usb: string;
  relay: { url: string | null; status: string };
}

const el = (id: string) => document.getElementById(id)!;
const canvas = el("qr") as HTMLCanvasElement;
const address = el("local-ip") as HTMLSelectElement;
const refresh = el("refresh-qr") as HTMLButtonElement;
const dialog = el("revoke-dialog") as HTMLDialogElement;
const template = el("device-template") as HTMLTemplateElement;
const connectedTemplate = el("connected-device-template") as HTMLTemplateElement;
const relay = el("relay") as HTMLFormElement;
const relayUrl = el("relay-url") as HTMLInputElement;
const mirrorDevice = el("mirror-device") as HTMLSelectElement;
export const connectedPhones = new Map<string, { phone: Phone; name: string }>();
let mirrorTarget: string | undefined;
let mirrorConfig = "";
let relayEdited = false;
let timer: number | undefined;
let queue = Promise.resolve();

function command(action: string, args = {}) {
  queue = queue.then(async () => {
    const state = await invoke<Snapshot>("pairing", {request: {action, ...args}});
    render(state);
  }).catch((error) => {
    if (action === "relay") relayEdited = true;
    const status = el(action === "disconnect" ? "device-status" : action === "relay" ? "relay-status" : "pair-status");
    status.hidden = false;
    status.textContent = String(error);
  });
}

function draw(bits: string) {
  const size = Math.sqrt(bits.length);
  canvas.width = canvas.height = (size + 8) * 6;
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#000";
  for (let i = 0; i < bits.length; i++) {
    if (bits[i] === "1") ctx.fillRect((4 + i % size) * 6, (4 + Math.floor(i / size)) * 6, 6, 6);
  }
}

function deviceCard(id: string, name: string, phone?: Phone) {
  const card = template.content.firstElementChild!.cloneNode(true) as HTMLElement;
  card.classList.toggle("online", !!phone);
  card.querySelector("h3")!.textContent = name;
  const badge = card.querySelector(".badge")!;
  badge.classList.toggle("offline", !phone);
  badge.textContent = phone ? "Terhubung" : "Offline";
  card.querySelector("p")!.textContent = (phone ? transportLabel(phone) + " · " : "") + "ID " + id.slice(0, 12);
  card.querySelector("button")!.onclick = () => {
    el("revoke-detail").textContent = name + " harus memindai QR lagi untuk terhubung.";
    dialog.returnValue = "";
    dialog.onclose = () => {
      if (dialog.returnValue === "revoke") command("revoke", {device: id});
    };
    dialog.showModal();
  };
  return card;
}

function selectMirror(id?: string) {
  const target = id ? connectedPhones.get(id) : undefined;
  mirrorTarget = target?.phone.device;
  mirrorDevice.value = mirrorTarget ?? "";
  const phone = target?.phone;
  const key = JSON.stringify([phone?.id, phone?.transport, phone?.capabilities, target?.name]);
  if (key === mirrorConfig) return;
  mirrorConfig = key;
  renderMirror(phone ?? null, target?.name ?? "");
}
mirrorDevice.onchange = () => selectMirror(mirrorDevice.value);

function connectionRow(phone: Phone, name: string) {
  const row = document.createElement("a");
  row.href = "#daftar-perangkat";
  row.className = "row connection-row";
  const title = document.createElement("span");
  const badge = document.createElement("span");
  title.textContent = name;
  badge.textContent = transportName(phone.transport);
  badge.className = phone.transport === "usb" ? "badge cable" : "badge";
  row.append(title, badge);
  return row;
}

function connectedCard(phone: Phone, name: string) {
  const card = connectedTemplate.content.firstElementChild!.cloneNode(true) as HTMLElement;
  const cable = phone.transport === "usb";
  const local = phone.transport === "wifi";
  const battery = phone.battery;
  card.querySelector("h3")!.textContent = name;
  card.querySelector<HTMLElement>("[data-device-notifications]")!.dataset.deviceNotifications = phone.device;
  const badge = card.querySelector(".badge")!;
  badge.textContent = transportLabel(phone);
  badge.classList.toggle("cable", cable);
  card.querySelector("[data-battery]")!.textContent = battery
    ? battery.level + "%" + (battery.charging ? " · Mengisi" : battery.level === 100 ? " · Penuh" : " · Tidak mengisi")
    : "Belum tersedia";
  const batteryIcon = card.querySelector(".device-details .icon")!;
  batteryIcon.textContent = !battery ? "battery_unknown" : battery.charging ? "battery_charging_full"
    : battery.level === 100 ? "battery_full" : "battery_" + Math.floor(battery.level / 15) + "_bar";
  batteryIcon.classList.toggle("charging", battery?.charging === true);
  card.querySelector("[data-transport]")!.textContent = cable ? "ADB reverse" : transportLabel(phone);
  card.querySelector("[data-address-label]")!.textContent = local ? "Alamat lokal" : "Alamat sesi";
  card.querySelector("[data-address]")!.textContent = cable ? "Loopback USB" : local ? phone.ip : "Relay";
  (card.querySelector("[data-mirror]") as HTMLAnchorElement).onclick = () => selectMirror(phone.device);
  (card.querySelector("[data-disconnect]") as HTMLButtonElement).onclick = () => {
    el("device-status").hidden = true;
    command("disconnect", {session: phone.id});
  };
  return card;
}

function render(state: Snapshot) {
  const {sessions, devices, pending, qr, remaining} = state;
  connectedPhones.clear();
  for (const phone of sessions) connectedPhones.set(phone.device, {phone, name: devices[phone.device] ?? "HP Android"});
  const connected = [...connectedPhones.values()];
  const entries = Object.entries(devices);
  const offline = entries.filter(([id]) => !connectedPhones.has(id));

  mirrorDevice.replaceChildren(...connected.map(({phone, name}) => new Option(name, phone.device)));
  el("mirror-devices").hidden = connected.length === 0;
  selectMirror(mirrorTarget && connectedPhones.has(mirrorTarget) ? mirrorTarget : connected[0]?.phone.device);
  el("connected").hidden = connected.length === 0;
  el("disconnected").hidden = connected.length > 0;
  el("active-count").textContent = connected.length + " aktif";
  el("active-count").classList.toggle("offline", connected.length === 0);
  el("devices-count").textContent = el("online-count").textContent = String(connected.length);
  el("offline-count").textContent = String(offline.length);
  el("no-online").hidden = connected.length > 0;
  el("no-offline").hidden = offline.length > 0;
  el("connected").replaceChildren(...connected.map(({phone, name}) => connectionRow(phone, name)));
  el("online-devices").replaceChildren(...connected.map(({phone, name}) => connectedCard(phone, name)));
  el("offline-devices").replaceChildren(...offline.map(([id, name]) => deviceCard(id, name)));
  el("settings-port").textContent = String(state.port);
  window.dispatchEvent(new Event("hibiki-devices"));

  el("usb-status").textContent = state.usb;
  // Keep an address the user is still typing, or one that was refused.
  if (!relayEdited) relayUrl.value = state.relay.url ?? "";
  el("relay-off").hidden = !state.relay.url;
  el("relay-status").textContent = state.relay.status || "Tidak aktif. HP hanya terhubung lewat Wi-Fi yang sama atau kabel USB.";
  el("trusted-count").textContent = String(entries.length);
  el("no-devices").hidden = entries.length > 0;
  document.querySelector("#perangkat .device-list")!.replaceChildren(
    ...entries.map(([id, name]) => deviceCard(id, name, connectedPhones.get(id)?.phone))
  );

  address.replaceChildren(...state.ips.map(ip => new Option(ip + ":" + state.port, ip)));
  if (state.ip && state.ips.includes(state.ip)) address.value = state.ip;
  address.disabled = sessions.some(phone => phone.transport === "wifi") || !!pending || state.ips.length < 2;
  canvas.hidden = !qr;
  if (qr) draw(qr);
  else canvas.width = 0;
  el("verify-code").hidden = !pending;
  el("verify-code").textContent = pending?.code.replace(/^(...)/, "$1 ") ?? "";
  el("decisions").hidden = !pending || state.waiting;
  if (pending) {
    el("approve").onclick = () => command("decide", {id: pending.id, approve: true});
    el("deny").onclick = () => command("decide", {id: pending.id, approve: false});
  }
  el("pair-status").textContent = pending
    ? (state.waiting ? "Menunggu persetujuan di HP" : "Cocokkan kode dengan " + pending.name)
    : qr ? "Menunggu pemindaian dari HP" : state.message || "Buat QR baru untuk memasangkan HP.";
  clearInterval(timer);
  el("timer").textContent = "";
  if (remaining) {
    const expires = Date.now() + remaining;
    const tick = () => {
      const seconds = Math.ceil((expires - Date.now()) / 1000);
      if (seconds <= 0) {
        clearInterval(timer);
        command("status");
      } else el("timer").textContent = "Berlaku " + seconds + " detik";
    };
    timer = window.setInterval(tick, 1000);
    tick();
  }
}

if (isTauri()) {
  refresh.onclick = () => command("invite");
  address.onchange = () => command("invite", {ip: address.value});
  const saveRelay = (url: string) => {
    relayEdited = false;
    command("relay", {url});
  };
  relayUrl.oninput = () => relayEdited = true;
  relay.onsubmit = event => {
    event.preventDefault();
    saveRelay(relayUrl.value);
  };
  el("relay-off").onclick = () => saveRelay("");
  const onPage = () => {
    if (location.hash !== "#perangkat") return command("cancel");
    command("status");
    command("invite");
  };
  window.addEventListener("hashchange", onPage);
  void listen("pairing-changed", () => command("status")).then(onPage);
} else {
  refresh.disabled = true;
  address.disabled = true;
}
