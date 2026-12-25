import { getVersion } from "@tauri-apps/api/app";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { connectedPhones } from "./pairing";
import { muteMirrorKey } from "./quality";

function showPage() {
  const current = ["#perangkat", "#daftar-perangkat", "#mirror", "#pengaturan"].includes(location.hash)
    ? location.hash.slice(1) : "notifikasi";
  document.querySelectorAll("main").forEach((page) => {
    page.hidden = page.id !== current;
  });
  document.querySelectorAll<HTMLAnchorElement>("nav a, .brand a").forEach((link) => {
    if (link.hash === "#" + current) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });
  const page = document.getElementById(current)!;
  page.focus({ preventScroll: true });
  page.scrollIntoView();
}

window.addEventListener("hashchange", showPage);
if (location.hash) showPage();

interface PhoneNotification {
  device: string;
  notification_key: string;
  package: string;
  app: string;
  title: string;
  body: string;
  posted_at_ms: number;
  chat: boolean;
}
interface Inbox {
  ready: boolean;
  access: boolean;
  enabled: boolean;
  items: PhoneNotification[];
}

const dialog = document.querySelector<HTMLDialogElement>("#info")!;
const list = document.querySelector("#notifications")!;
const sources = document.querySelector("#notification-devices")!;
const template = document.querySelector<HTMLTemplateElement>("#notification")!;
const filters = document.querySelectorAll<HTMLButtonElement>("[data-filter]");
const clearButton = document.querySelector<HTMLButtonElement>("#clear")!;
const restoreButton = document.querySelector<HTMLButtonElement>("#restore")!;
const empty = document.querySelector<HTMLElement>("#empty")!;

function showDialog(title: string, description: string) {
  dialog.querySelector("#dialog-title")!.textContent = title;
  dialog.querySelector("#description")!.textContent = description;
  dialog.showModal();
}

document.querySelector<HTMLButtonElement>('[data-dialog="permissions"]')!.onclick = () =>
  showDialog(
    "Panduan izin HP",
    "Izinkan kamera di HP saat memindai QR. Pastikan PC dan HP berada di Wi-Fi yang sama.\n\nUntuk penerusan, buka Status di HP, aktifkan akses notifikasi untuk Hibiki Link lalu pilih aplikasi yang diizinkan untuk PC ini.",
  );

function notificationSwitch(id: string, key: string, initial: boolean) {
  const input = document.querySelector<HTMLInputElement>(id)!;
  input.checked = (localStorage.getItem(key) ?? String(initial)) === "true";
  input.addEventListener("change", () => localStorage.setItem(key, String(input.checked)));
  return input;
}

const preview = notificationSwitch("#preview", "notifications.preview", true);
preview.addEventListener("change", render);
notificationSwitch("#mute-mirror", muteMirrorKey, false);

if (isTauri()) {
  void getVersion().then((version) => {
    const badge = document.querySelector<HTMLElement>("#settings-version")!;
    badge.textContent = "v" + version;
    badge.hidden = false;
  }).catch(() => {});
}

let notifications: PhoneNotification[] = [];
let selected = "all";
let selectedDevice = "";
let detailKey: string | null = null;
const hidden = new Map<string, number>();
const clock = new Intl.DateTimeFormat("id-ID", {hour: "2-digit", minute: "2-digit", hourCycle: "h23"});
const notificationId = (item: PhoneNotification) => JSON.stringify([item.device, item.notification_key]);

function sourceLabel(device: string) {
  const entry = connectedPhones.get(device);
  return entry ? entry.name + " · " + (entry.phone.transport === "usb" ? "USB" : "Wi-Fi") : "HP Android";
}

function notificationCard(item: PhoneNotification) {
  const card = template.content.firstElementChild!.cloneNode(true) as HTMLButtonElement;
  const icon = card.querySelector(".icon")!;
  icon.textContent = item.chat ? "chat" : "notifications";
  icon.classList.toggle("chat", item.chat);
  const title = preview.checked && item.title ? item.app + " · " + item.title : item.app;
  const time = clock.format(item.posted_at_ms);
  const message = preview.checked ? item.body || "Notifikasi baru" : "Isi disembunyikan";
  card.querySelector(".title")!.textContent = title;
  const source = card.querySelector<HTMLElement>(".notification-source")!;
  source.hidden = false;
  source.textContent = sourceLabel(item.device);
  card.querySelector(".message")!.textContent = message;
  card.querySelector("time")!.textContent = time;
  card.addEventListener("click", () => {
    detailKey = notificationId(item);
    showDialog(title, message + "\n\n" + time + " · " + item.package);
  });
  return card;
}

dialog.addEventListener("close", () => {
  detailKey = null;
  dialog.querySelector("#description")!.textContent = "";
  dialog.querySelector("#dialog-title")!.textContent = "";
});

function render() {
  const visible = notifications.filter(n => hidden.get(notificationId(n)) !== n.posted_at_ms);
  const counts = new Map<string, number>();
  for (const {device} of visible) {
    if (device) counts.set(device, (counts.get(device) ?? 0) + 1);
  }
  document.querySelectorAll<HTMLElement>("[data-device-notifications]").forEach(label => {
    label.textContent = (counts.get(label.dataset.deviceNotifications!) ?? 0) + " notifikasi aktif";
  });
  if (selectedDevice && !connectedPhones.has(selectedDevice)) selectedDevice = "";
  const devices = [...connectedPhones.keys()];
  sources.replaceChildren(...["", ...devices].map(device => {
    const button = document.createElement("button");
    button.type = "button";
    const count = device ? counts.get(device) ?? 0 : visible.length;
    button.textContent = (device ? sourceLabel(device) : "Semua perangkat") + " (" + count + ")";
    button.setAttribute("aria-pressed", String(selectedDevice === device));
    button.onclick = () => {
      selectedDevice = device;
      render();
      (sources.children[device ? devices.indexOf(device) + 1 : 0] as HTMLElement)?.focus();
    };
    return button;
  }));
  const bySource = selectedDevice ? visible.filter(n => n.device === selectedDevice) : visible;
  const matches = (category: string) => bySource.filter(n =>
    category === "all" || (category === "chat") === n.chat);
  filters.forEach(button => {
    const category = button.dataset.filter!;
    button.setAttribute("aria-pressed", String(category === selected));
    button.querySelector("span")!.textContent = "(" + matches(category).length + ")";
  });
  const rows = matches(selected);
  document.querySelector("#count")!.textContent = String(visible.length);
  list.replaceChildren(...rows.map(notificationCard));
  empty.hidden = rows.length > 0;
  clearButton.disabled = rows.length === 0;
  restoreButton.hidden = hidden.size === 0;
}

filters.forEach(button => button.onclick = () => {
  selected = button.dataset.filter!;
  render();
});
clearButton.onclick = () => {
  for (const item of notifications) {
    if ((!selectedDevice || item.device === selectedDevice) &&
        (selected === "all" || (selected === "chat") === item.chat))
      hidden.set(notificationId(item), item.posted_at_ms);
  }
  render();
};
restoreButton.onclick = () => { hidden.clear(); render(); };

let revision = 0;
async function sync() {
  const version = ++revision;
  const state = await invoke<Inbox>("notifications");
  if (version !== revision) return;
  const items = state.items;
  if (detailKey && !items.some(n => notificationId(n) === detailKey &&
    notifications.some(old => notificationId(old) === detailKey &&
      old.title === n.title && old.body === n.body))) dialog.close();
  notifications = items;
  const keys = new Set(notifications.map(notificationId));
  for (const key of hidden.keys()) if (!keys.has(key)) hidden.delete(key);
  document.querySelector("#notification-summary")!.textContent =
    !state.ready ? "Hubungkan HP untuk menyinkronkan notifikasi."
    : !state.access ? "Notifikasi belum siap. Periksa akses di Hibiki Link pada HP."
    : !state.enabled ? "Pilih aplikasi yang ingin diteruskan dari halaman Status di HP."
    : "Notifikasi aktif dari HP";
  render();
}
if (isTauri()) void listen("notifications-changed", sync).then(sync);
window.addEventListener("hibiki-devices", render);
render();
