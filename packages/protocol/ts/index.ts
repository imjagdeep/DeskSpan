// Messages between a screen (this page) and DeskSpan on the computer: the
// TypeScript side of ../src/lib.rs. JSON text over a WebSocket at /ws; video,
// sound and input then go over WebRTC.

export interface ScreenInfo {
  /** CSS pixels */
  w: number;
  h: number;
  /** device pixels per CSS pixel */
  dpr: number;
}

export type Auth =
  | { kind: "token"; token: string }
  | { kind: "code"; code: string }
  | { kind: "device"; id: string; key: string }
  /** from another computer's DeskSpan window: no code, just Allow there */
  | { kind: "ask" };

/** How the picture is doing, measured on the screen; what can't be measured is left out. */
export interface Telemetry {
  fps?: number | null;
  /** network round trip */
  rtt_ms?: number | null;
  /** half the round trip + buffer + decoding (not capture and encoding) */
  delay_ms?: number | null;
  kbps?: number | null;
  /** totals since the picture started */
  dropped?: number | null;
  lost?: number | null;
  width?: number | null;
  height?: number | null;
  codec?: string | null;
  decoder?: string | null;
}

/** Receiver → computer */
export type Outbound =
  | { t: "hello"; name: string; screen: ScreenInfo; auth: Auth; viewer: boolean }
  | { t: "answer"; sdp: string }
  | { t: "ice"; c: RTCIceCandidateInit }
  | ({ t: "screen" } & ScreenInfo)
  /** "Use as screen" / back to the home page */
  | { t: "screen-start" }
  | { t: "screen-stop" }
  /** A batch of files went to /api/send. */
  | { t: "sent"; count: number }
  /** Once a second while the picture is on. */
  | ({ t: "stats" } & Telemetry);

/** Computer → receiver */
export type Inbound =
  | { t: "need-code" }
  | { t: "wrong-code"; left: number }
  /** the computer's name; missing from DeskSpan before 0.2 */
  | { t: "wait"; host?: string }
  /** late: nobody answered in time */
  | { t: "denied"; late?: boolean }
  | { t: "welcome"; id: string; key?: string; host: string; control: boolean }
  | { t: "offer"; sdp: string }
  | { t: "ice"; c: RTCIceCandidateInit }
  | { t: "control"; on: boolean }
  | { t: "notice"; text: string }
  | { t: "bye"; reason: string };

const KINDS = new Set(["need-code", "wrong-code", "wait", "denied", "welcome", "offer", "ice", "control", "notice", "bye"]);

/** A message from the computer, or null if it isn't one we know. */
export function parseInbound(text: string): Inbound | null {
  let m: unknown;
  try {
    m = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof m !== "object" || m === null) return null;
  const t = (m as { t?: unknown }).t;
  if (typeof t !== "string" || !KINDS.has(t)) return null;
  const o = m as Record<string, unknown>;
  switch (t) {
    case "wait":
      return o.host === undefined || typeof o.host === "string" ? (o as unknown as Inbound) : null;
    case "denied":
      return o.late === undefined || typeof o.late === "boolean" ? (o as unknown as Inbound) : null;
    case "wrong-code":
      return typeof o.left === "number" ? (o as unknown as Inbound) : null;
    case "welcome":
      return typeof o.id === "string" && typeof o.host === "string" && typeof o.control === "boolean" && (o.key === undefined || typeof o.key === "string")
        ? (o as unknown as Inbound)
        : null;
    case "offer":
      return typeof o.sdp === "string" ? (o as unknown as Inbound) : null;
    case "ice":
      return typeof o.c === "object" && o.c !== null ? (o as unknown as Inbound) : null;
    case "bye":
      return typeof o.reason === "string" ? (o as unknown as Inbound) : null;
    case "notice":
      return typeof o.text === "string" ? (o as unknown as Inbound) : null;
    case "control":
      return typeof o.on === "boolean" ? (o as unknown as Inbound) : null;
    default:
      return o as unknown as Inbound;
  }
}

/** Input sent back over the "input" data channel (only when allowed). */
export type InputEvent =
  /** pointer: d(own) m(ove) u(p) c(ancel); x/y 0..1 of the picture */
  | { k: "p"; e: "d" | "m" | "u" | "c"; id: number; pt: "t" | "p" | "m"; x: number; y: number; pr: number; tx: number; ty: number; b: number }
  /** wheel / two-finger scroll, in CSS pixels */
  | { k: "w"; x: number; y: number; dx: number; dy: number }
  /** a key by position (KeyboardEvent.code): d(own) or u(p); mac = a Mac keyboard */
  | { k: "k"; e: "d" | "u"; code: string; mac: boolean };

/** "iPad", "Android tablet", "Windows PC"… a starting name the user can change. */
export function guessDeviceName(ua: string, touchPoints: number): string {
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && touchPoints > 1)) return "iPad";
  if (/iPhone/.test(ua)) return "iPhone";
  if (/Android/.test(ua)) return /Mobile/.test(ua) ? "Android phone" : "Android tablet";
  if (/CrOS/.test(ua)) return "Chromebook";
  if (/Windows/.test(ua)) return "Windows PC";
  if (/Macintosh/.test(ua)) return "Mac";
  if (/Linux/.test(ua)) return "Linux computer";
  return "Browser";
}
