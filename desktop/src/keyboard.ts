import { el } from "./quality";

const keys = new Map([
  ["Backspace", "backspace"], ["Delete", "delete"], ["Enter", "enter"],
  ["ArrowLeft", "left"], ["ArrowRight", "right"], ["ArrowUp", "up"], ["ArrowDown", "down"],
]);

// Only a focused textarea receives typing. Let WebView2 handle paste, dead keys and IME composition.
export function remoteKeyboard(send: (type: string, payload: object) => void) {
  const field = el("typing") as HTMLTextAreaElement;
  const toggle = el("keyboard") as HTMLButtonElement;
  const note = el("keyboard-note");
  let timer: number;
  let editor: string | undefined;
  let enabled = false;
  let composing = false;

  function focus() {
    if (!field.disabled) field.focus({preventScroll: true});
  }

  function reset() {
    composing = false;
    field.value = "";
  }

  function update() {
    field.disabled = !enabled || !editor;
    reset();
    toggle.setAttribute("aria-pressed", String(enabled));
    toggle.title = !toggle.disabled ? !enabled ? "Aktifkan keyboard PC"
      : !editor ? "Pilih kolom teks di HP · Klik untuk menonaktifkan keyboard"
      : "Keyboard aktif · Klik untuk menonaktifkan" : "Keyboard memerlukan Android 13+ dan Aksesibilitas Hibiki Link";
    if (enabled && editor) focus();
  }

  toggle.onclick = () => {
    enabled = !enabled;
    update();
  };

  function transmit(type: string, payload: object) {
    if (!enabled || !editor || !document.hasFocus() || document.activeElement !== field) return;
    send(type, { ...payload, editor_id: editor });
  }

  function commit() {
    const text = field.value;
    reset();
    if (!text) return;
    if (text.length > 4096) {
      note.textContent = "Teks terlalu panjang. Tempel dalam bagian yang lebih pendek (maks. 4.096).";
      note.hidden = false;
      clearTimeout(timer);
      timer = window.setTimeout(() => note.hidden = true, 3500);
      return;
    }
    transmit("input.text", {text});
  }

  field.onblur = reset;
  field.addEventListener("compositionstart", () => composing = true);
  field.addEventListener("compositionend", () => { if (composing) commit(); });
  field.oninput = () => { if (!composing) commit(); };
  field.onkeydown = e => {
    if (composing || e.isComposing || e.keyCode === 229 || e.ctrlKey || e.altKey || e.metaKey) return;
    const key = keys.get(e.key);
    if (!key) return;
    e.preventDefault();
    if (e.shiftKey && key === "enter") transmit("input.text", {text: "\n"});
    else transmit("input.key", {key});
  };

  return {
    focus,
    control(active: boolean, supported: boolean) {
      toggle.hidden = !active;
      toggle.disabled = !supported;
      enabled = active && supported;
      editor = undefined;
      note.hidden = true;
      update();
    },
    target(id?: string) {
      editor = id;
      update();
    },
  };
}
