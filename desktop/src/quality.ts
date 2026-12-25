export interface Profile {
  mode: string;
  max_short_edge: number;
  max_fps: number;
  bitrate_bps: number;
}

export interface Phone {
  id: string;
  ip: string;
  device: string;
  transport: "wifi" | "usb";
  battery?: { level: number; charging: boolean } | null;
  capabilities: { profiles: Profile[]; codecs: string[]; adb?: boolean } | null;
}

export const label = (q: Profile) => q.max_short_edge + "p · " + q.max_fps + " fps";
export const muteMirrorKey = "notifications.muteMirror";
// Per-phone choices shared between the dashboard and the mirror window through storage events.
// Quality is kept per phone and transport.
export const preference = (phone: Phone, kind: string = phone.transport) => `mirror.${kind}.${phone.device}`;
export const transportLabel = (phone: Phone | null) => !phone ? "Terputus" : phone.transport === "usb" ? "Kabel USB" : "Wi-Fi lokal";
export const wantsControl = (phone: Phone) => localStorage.getItem(preference(phone, "control")) === "remote";
export function selected(phone: Phone) {
  const { profiles, codecs } = phone.capabilities!;
  const saved = localStorage.getItem(preference(phone));
  const profile = profiles.find(p => label(p) === saved) ?? profiles[0];
  return { ...profile, codec: codecs[0].toLowerCase() };
}

export const metrics = new BroadcastChannel("mirror.metrics");
export const el = (id: string) => document.getElementById(id)!;
