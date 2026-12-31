// The rows of Connection details and figures, worked out from what the computer
// reports. No React here except the "which one is selected" store.

import { useSyncExternalStore } from "react";
import type { Cable, Device, HubStatus, Link, SessionView } from "./api";
import { createStore } from "./store";

const selectedStore = createStore<string | null>(null);
/** The selected device's id. */
export const useSelected = () => useSyncExternalStore(selectedStore.subscribe, selectedStore.get);
export const select = (id: string | null) => selectedStore.set(id);

export interface Row {
  /** device id */
  id: string;
  name: string;
  device: Device | null;
  session: SessionView | null;
}

/** Connected devices first (longest connected on top), then the rest by when they were last here. */
export function rows(hub: HubStatus, devices: Device[]): Row[] {
  const known = new Map(devices.map((d) => [d.id, d]));
  const connected = [...hub.sessions].sort((a, b) => a.since - b.since || a.session - b.session);
  const here = new Set(connected.map((s) => s.device_id));
  return [
    ...connected.map((s) => ({ id: s.device_id, name: known.get(s.device_id)?.name ?? s.name, device: known.get(s.device_id) ?? null, session: s })),
    ...devices
      .filter((d) => !here.has(d.id))
      .sort((a, b) => b.last_seen - a.last_seen)
      .map((d) => ({ id: d.id, name: d.name, device: d, session: null })),
  ];
}

const LINKS: Record<Link, { badge: string; title: string }> = {
  usb: { badge: "USB-TUNNEL", title: "Everything goes over the USB cable" },
  "wifi-2.4": { badge: "WIFI-2.4GHZ", title: "This computer is on 2.4 GHz Wi-Fi: slower and busier. 5 GHz is better for a screen." },
  "wifi-5": { badge: "WIFI-5GHZ", title: "This computer is on 5 GHz Wi-Fi" },
  "wifi-6": { badge: "WIFI-6GHZ", title: "This computer is on 6 GHz Wi-Fi" },
  wifi: { badge: "WIFI", title: "This computer is on Wi-Fi (band not known)" },
  lan: { badge: "LAN", title: "This computer is on a network cable" },
};
export const linkOf = (l: Link) => LINKS[l];

export type Tone = "good" | "fair" | "poor" | "none";
/** Round trips under about 20 ms feel direct; over 60 ms the pointer lags. */
export function latencyTone(ms: number | null | undefined): Tone {
  if (ms === null || ms === undefined) return "none";
  return ms < 20 ? "good" : ms < 60 ? "fair" : "poor";
}

export const number = (n: number | null | undefined, unit: string, digits = 0) => (n === null || n === undefined ? "—" : `${n.toFixed(digits)} ${unit}`);
export const mbit = (kbps: number | null | undefined) => number(kbps === null || kbps === undefined ? null : kbps / 1000, "Mbit/s", 1);

export function cableSpeed(c: Cable): string {
  if (c.data === "charge-only") return "POWER ONLY";
  if (c.data === "video") return "NATIVE VIDEO";
  if (c.mbps === null) return "DATA";
  return c.mbps >= 1000 ? `USB 3 · ${c.mbps / 1000} Gbit/s` : `USB 2.0 · ${c.mbps} Mbit/s`;
}

/** What to do next for the device on this cable; null when it's in use or nothing is needed. */
export function cableHint(c: Cable, hub: HubStatus): string | null {
  // Apple's service writes the serial number with a dash, USB without.
  const plain = (s: string) => s.replace(/-/g, "").toLowerCase();
  const apple = hub.apple.find((d) => plain(d.serial) === plain(c.id));
  const android = hub.usb.phones.find((p) => plain(p.serial) === plain(c.id));
  if (!hub.running && (c.data === "usb2" || c.data === "usb3")) return "Turn on sharing to use this cable.";
  if (apple) return apple.state === "ready" ? "Ready: DeskSpan on it can connect over this cable." : "Open the DeskSpan app on it.";
  if (android) return android.state === "ready" ? "Ready: DeskSpan on it can connect over this cable." : android.state === "allow" ? "Tap Allow on it (USB debugging)." : "Not responding: unplug it and plug it in again.";
  return null;
}

/** The log lines that matter to one device (its session, its name, general trouble), newest first. */
export function logFor(lines: string[], row: Row | null, max = 60): string[] {
  const session = row?.session ? new RegExp(`\\bsession ${row.session.session}\\b`) : null;
  return lines.filter((l) => / (WARN|ERROR) /.test(l) || (row && l.includes(row.name)) || session?.test(l) || / video /.test(l)).slice(-max).reverse();
}

/** "2026-12-31T17:26:22.591131Z  WARN deskspan_lib::server: text" → "17:26:22 WARN text" */
export const shortLine = (l: string) => l.replace(/^\S+T(\d\d:\d\d:\d\d)\S*\s+(\w+) [\w:]+: /, (_, at: string, level: string) => (level === "INFO" ? `${at} ` : `${at} ${level} `));
