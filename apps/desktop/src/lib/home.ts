// What the Home page shows, worked out from what the computer reports.
// One function decides the state, so two parts of the page can't disagree.

import type { HubStatus, Link, Permissions, Screen, SessionView, TunnelDevice, UsbPhone } from "./api";

export type HomeState = "loading" | "off" | "problem" | "ready" | "connected";

export function homeState(hub: HubStatus | null): HomeState {
  if (!hub) return "loading";
  if (hub.running) return hub.sessions.length > 0 ? "connected" : "ready";
  return hub.problem ? "problem" : "off";
}

/** The road a device is on, in one word. */
export const road = (l: Link): string => (l === "usb" ? "USB" : l === "lan" ? "Network" : "Wi-Fi");

/** "http://192.168.1.5:47800/" → "192.168.1.5:47800" */
export const shownAddress = (url: string) => url.replace(/^https?:\/\//, "").replace(/\/$/, "");

/** A picture that hasn't come after this long needs a push. */
export const PICTURE_WAIT = 15;

export interface Health {
  tone: "good" | "warn" | "wait";
  text: string;
  /** Offer "Try again". */
  stuck: boolean;
}

/** One line about a connected device. `waited`: seconds without a picture. */
export function health(s: SessionView, waited: number, allowed: Permissions | null): Health {
  if (!s.screen_on) return { tone: "wait", text: "Not showing the screen", stuck: true };
  if (!s.stats) {
    if (allowed && !allowed.screen) return { tone: "warn", text: "Waiting for permission to show your screen", stuck: false };
    return waited < PICTURE_WAIT ? { tone: "wait", text: "Starting the picture…", stuck: false } : { tone: "warn", text: "No picture yet", stuck: true };
  }
  if ((s.stats.rtt_ms ?? 0) > 80 || (s.stats.delay_ms ?? 0) > 150) {
    const why = s.link === "usb" ? "Running slowly" : s.link === "wifi-2.4" ? "Slow Wi-Fi — try 5 GHz or USB" : s.link === "lan" ? "Slow network — try USB" : "Slow Wi-Fi — try USB";
    return { tone: "warn", text: why, stuck: false };
  }
  const fps = s.stats.fps ?? 0;
  // A still picture sends few frames: then the number would only worry people.
  return { tone: "good", text: fps >= 24 ? `Smooth • ${Math.round(fps)} fps` : "Smooth", stuck: false };
}

/** What to do next for an iPhone or iPad on the cable. */
export function appleStep(d: TunnelDevice): string {
  switch (d.state) {
    case "ready":
      return "Ready. In DeskSpan on it, tap Computer on the USB cable";
    case "open-app":
      return "Open the DeskSpan app on it";
    case "allow":
      return "Unlock it and tap Trust";
    case "offline":
      return "Not answering. Unplug it and plug it in again";
  }
}

/** What to do next for an Android phone or tablet on the cable. */
export function androidStep(p: UsbPhone): string {
  switch (p.state) {
    case "ready":
      return "Ready. DeskSpan opens on it by itself";
    case "allow":
      return "Unlock it and tap Allow";
    case "offline":
      return "Not answering. Unplug it and plug it in again";
  }
}

export const onCable = (hub: HubStatus) => hub.apple.length + hub.usb.phones.length;

/** Which edge of the main screen leads to a device's own screen; null when it
 * isn't right beside it (or shows a copy). */
export function edgeTo(name: string, screens: Screen[]): "left" | "right" | "top" | "bottom" | null {
  const main = screens.find((s) => s.main);
  const ours = screens.filter((s) => s.deskspan && s.mirror_of === null);
  const it = ours.length === 1 ? ours[0] : ours.find((s) => s.name === name);
  if (!main || !it || it.main) return null;
  const beside = it.y < main.y + main.h && it.y + it.h > main.y;
  const above = it.x < main.x + main.w && it.x + it.w > main.x;
  if (beside && it.x + it.w === main.x) return "left";
  if (beside && it.x === main.x + main.w) return "right";
  if (above && it.y + it.h === main.y) return "top";
  if (above && it.y === main.y + main.h) return "bottom";
  return null;
}
