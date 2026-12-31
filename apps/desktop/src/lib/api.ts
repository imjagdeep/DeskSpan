// Typed wrappers over the Rust commands. Errors arrive as plain strings.

import { invoke } from "@tauri-apps/api/core";
import type { Telemetry } from "@deskspan/protocol";
import type { Picture } from "./picture";

export interface AppInfo {
  version: string;
  platform: string;
  /** This computer's name, as receivers see it. */
  host_name: string;
}

export interface Settings {
  port: number;
  /** Off: home/office networks and this computer only. */
  listen_everywhere: boolean;
  start_on_launch: boolean;
  autostart_applied: boolean;
  /** Send the computer's sound to the devices. */
  sound: boolean;
  /** Devices become an extra display; off: they show a copy. */
  extend: boolean;
  /** Newly allowed devices may use touch, pen, mouse and keys here. */
  control: boolean;
  /** The main screen's picture, and devices without their own. */
  picture: Picture;
}

export interface ScreenInfo {
  w: number;
  h: number;
  dpr: number;
}

export interface SessionView {
  session: number;
  device_id: string;
  name: string;
  address: string;
  /** Unix seconds */
  since: number;
  screen: ScreenInfo | null;
  /** Using this computer's screen (not just connected) */
  screen_on: boolean;
  /** Connected by USB cable */
  via_usb: boolean;
  link: Link;
  /** Set once the picture is on. */
  picture: PictureView | null;
  /** The screen's own figures, about once a second. */
  stats: Telemetry | null;
}

/** The road a screen is on; the Wi-Fi band is this computer's. */
export type Link = "usb" | "wifi-2.4" | "wifi-5" | "wifi-6" | "wifi" | "lan";

export interface PictureView {
  /** its own extra display, rather than a copy of the main screen */
  extend: boolean;
  encoder: string;
  /** what the encoder aims for now; it follows the network */
  target_kbps: number;
}

/** An iPhone or iPad on a USB cable. */
export interface TunnelDevice {
  serial: string;
  name: string;
  state: "ready" | "open-app" | "allow" | "offline";
}

export type CableData = "charge-only" | "usb2" | "usb3" | "video" | "unknown";
export interface Cable {
  /** USB serial number, or the port for a plug without data */
  id: string;
  name: string;
  data: CableData;
  mbps: number | null;
  advice: string;
}
export interface CableReport {
  cables: Cable[];
  /** whether a plug without data can be told from an empty port here */
  sees_charge_only: boolean;
}

export interface RequestView {
  id: string;
  name: string;
  address: string;
  /** another computer (Connect), not a phone or tablet */
  computer: boolean;
  link: Link;
}

/** Another computer asks to use this one as its screen. */
export interface Invited {
  id: number;
  host: string;
}

/** What macOS lets DeskSpan do; always yes elsewhere. */
export interface Permissions {
  screen: boolean;
  control: boolean;
}

export interface UsbPhone {
  serial: string;
  model: string;
  /** "ready", "allow" (tap Allow on the phone), "offline" */
  state: "ready" | "allow" | "offline";
}

export interface UsbView {
  setup: "off" | "preparing" | "ready" | "error";
  error: string | null;
  phones: UsbPhone[];
}

export interface HubStatus {
  running: boolean;
  port: number;
  /** why sharing couldn't start */
  problem: { kind: "port-busy" | "other"; text: string } | null;
  /** best first; empty while sharing: this computer is on no network */
  urls: string[];
  pair_url: string | null;
  code: string | null;
  qr_svg: string | null;
  expires_in: number;
  sessions: SessionView[];
  requests: RequestView[];
  usb: UsbView;
  apple: TunnelDevice[];
}

export interface VideoStatus {
  state: "idle" | "preparing" | "streaming" | "error";
  width: number;
  height: number;
  fps: number;
  error: string | null;
}

export interface Device {
  id: string;
  name: string;
  /** Unix seconds */
  added: number;
  last_seen: number;
  control: boolean;
  /** Extend (its own extra display) or mirror the main screen */
  extend: boolean;
  /** Extend only (macOS): its display becomes the main screen */
  main: boolean;
  /** Its own picture settings; null follows Settings */
  picture: Picture | null;
}

export type LabToolId = "deskzero" | "deskmedic" | "deskfolio" | "deskshot" | "deskspan";
export interface LabTool {
  id: LabToolId;
  installed: boolean;
}

/** One screen on the computer (Displays page). */
export interface Screen {
  id: string;
  name: string;
  /** "HDMI", "DisplayPort", "USB-C", "VGA", "DVI", "Built-in", "Wireless", "DeskSpan", "Virtual", "External" */
  connection: string;
  x: number;
  y: number;
  w: number;
  h: number;
  main: boolean;
  mirror_of: string | null;
  deskspan: boolean;
}

export interface ScreenLayout {
  screens: Screen[];
  can_arrange: boolean;
  can_mirror: boolean;
  mode: "extend" | "duplicate";
}

/** Another DeskSpan computer sharing on the network. */
export interface FoundComputer {
  name: string;
  /** "ip:port", on this computer's network where possible */
  address: string;
  addresses: string[];
  /** as a screen: "ipad", "iphone", "android", "computer" */
  kind: string | null;
}

export const api = {
  screensLayout: () => invoke<ScreenLayout>("screens_layout"),
  screensArrange: (places: { id: string; x: number; y: number }[]) => invoke<void>("screens_arrange", { places }),
  screensSetMain: (id: string) => invoke<void>("screens_set_main", { id }),
  screensSetMode: (duplicate: boolean) => invoke<void>("screens_set_mode", { duplicate }),

  appInfo: () => invoke<AppInfo>("app_info"),
  /** DeskSpan computers sharing on the network (takes ~1.5 s). */
  findComputers: () => invoke<FoundComputer[]>("find_computers"),
  /** Phones and tablets with the DeskSpan app open (takes 1.5 to 5 s). */
  findScreens: () => invoke<FoundComputer[]>("find_screens"),
  /** Ask one to be a screen; ends when someone there answered. */
  inviteScreen: (name: string, address: string, control: boolean) => invoke<void>("invite_screen", { name, address, control }),
  /** Its screen in a DeskSpan window. */
  openViewer: (name: string, address: string) => invoke<void>("open_viewer", { name, address }),
  getSettings: () => invoke<Settings>("get_settings"),
  /** Saved (and tidied) settings come back. */
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),

  startSharing: () => invoke<void>("start_sharing"),
  stopSharing: () => invoke<void>("stop_sharing"),
  hubStatus: () => invoke<HubStatus>("hub_status"),
  cableReport: () => invoke<CableReport>("cable_report"),
  /** The newest log lines, oldest first. */
  recentLog: () => invoke<string[]>("recent_log"),
  /** Show the picture on a connected device now: a copy, or an extra display. */
  showOn: (session: number, extend: boolean) => invoke<void>("session_show", { session, extend }),
  /** The picture isn't coming: start it again. */
  restartPicture: (session: number) => invoke<void>("session_restart", { session }),
  /** Another computer asks this one to be its screen. */
  invited: () => invoke<Invited | null>("screen_invite"),
  answerInvite: (id: number, yes: boolean) => invoke<void>("answer_invite", { id, yes }),
  permissions: () => invoke<Permissions>("permissions"),
  disconnect: (session: number) => invoke<void>("session_disconnect", { session }),
  videoStatus: () => invoke<VideoStatus>("video_status"),
  /** A fresh QR link and code; the old ones stop working. */
  newPairing: () => invoke<void>("new_pairing"),
  /** Android by USB cable: find or download Google's adb, then watch the cable. */
  usbSetup: () => invoke<void>("usb_setup"),
  usbOff: () => invoke<void>("usb_off"),
  /** Windows: the virtual display driver for extending. */
  extendDriverStatus: () => invoke<"installed" | "missing" | "not-needed">("extend_driver_status"),
  installExtendDriver: () => invoke<void>("install_extend_driver"),
  answerRequest: (id: string, allow: boolean, control: boolean) => invoke<void>("answer_request", { id, allow, control }),

  devices: () => invoke<Device[]>("devices_list"),
  removeDevice: (id: string) => invoke<void>("device_remove", { id }),
  setControl: (id: string, control: boolean) => invoke<void>("device_set_control", { id, control }),
  /** Used the next time the device connects. */
  setExtend: (id: string, extend: boolean) => invoke<void>("device_set_extend", { id, extend }),
  /** Used the next time the device connects. */
  setMainDisplay: (id: string, main: boolean) => invoke<void>("device_set_main", { id, main }),
  /** Used the next time the device connects; null follows Settings. */
  setPicture: (id: string, picture: Picture | null) => invoke<void>("device_set_picture", { id, picture }),
  renameDevice: (id: string, name: string) => invoke<void>("device_rename", { id, name }),

  openLink: (id: "site" | "repo" | "issues" | "releases" | "developer" | "page" | "screen-permission" | "control-permission" | "wifi" | "hotspot" | LabToolId) =>
    invoke<void>("open_link", { id }),
  /** The other DeskLab tools and whether each is installed here. */
  desklabTools: () => invoke<LabTool[]>("desklab_tools"),
  /** Start an installed DeskLab tool, optionally with a file for it to open. */
  openTool: (id: LabToolId, file?: string) => invoke<void>("open_tool", { id, file: file ?? null }),
  notifyUpdate: (version: string) => invoke<void>("notify_update", { version }),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}
