import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { transportName, type Transport } from "./quality";

interface View {
  serial: number;
  name: string;
  transport: Transport;
  mirror: boolean;
  duration_ms: number;
  item: { app: string; title: string; body: string; chat: boolean; posted_at_ms: number };
}

const el = (id: string) => document.getElementById(id)!;
const card = el("card");
const clock = new Intl.DateTimeFormat("id-ID", {hour: "2-digit", minute: "2-digit", hourCycle: "h23"});
let serial = 0;
let revision = 0;

function render({name, transport, mirror, item}: View) {
  // Same switch and wording as the dashboard list.
  const preview = localStorage.getItem("notifications.preview") !== "false";
  const sender = preview && item.title ? item.title : item.app;
  el("source-name").textContent = name + " · " + transportName(transport);
  el("time").textContent = Date.now() - item.posted_at_ms < 60_000 ? "Baru saja" : clock.format(item.posted_at_ms);
  el("app-icon").textContent = item.chat ? "chat" : "notifications";
  el("sender").textContent = sender;
  el("app-name").textContent = item.app;
  el("app-name").hidden = sender === item.app;
  el("message").textContent = preview ? item.body || "Notifikasi baru" : "Isi disembunyikan";
  el("open-icon").textContent = mirror ? "cast" : "open_in_new";
  el("open-label").textContent = mirror ? "Buka Mirror" : "Buka Hibiki Link";
}

async function sync() {
  const version = ++revision;
  const view = await invoke<View | null>("popup_notification");
  // Without a row Rust closes this window.
  if (version !== revision || !view) return;
  render(view);
  card.hidden = false;
  if (view.serial !== serial) {
    serial = view.serial;
    card.style.setProperty("--duration", view.duration_ms + "ms");
    card.classList.remove("running");
    void card.offsetWidth; // restart the countdown for a new alert
    card.classList.add("running");
  }
}

const act = (open: boolean) => invoke("popup_action", {serial, open});
el("open").onclick = () => act(true);
document.querySelectorAll<HTMLButtonElement>("[data-close]").forEach(button => button.onclick = () => act(false));
card.addEventListener("animationend", event => {
  if (event.animationName === "countdown") void act(false);
});

// The dashboard's preview switch lives in shared storage.
window.addEventListener("storage", () => void sync());
void listen("popup-changed", sync).then(sync);
