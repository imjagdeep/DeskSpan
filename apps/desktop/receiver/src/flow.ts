// The way from "opened the page" to "the picture is on", and back after a
// drop. One view at a time and one clock: every view that waits for something
// is set together with how long it may take and what happens then, so none of
// them can stay for ever.

import { parseInbound, type Auth, type Inbound, type Outbound, type ScreenInfo } from "@deskspan/protocol";

export type EndReason = "closed" | "bye" | "denied" | "late" | "unreachable" | "no-picture" | "unsupported";

export type View =
  | { k: "connecting" }
  | { k: "code"; message: string }
  /** Allow is showing on the computer */
  | { k: "waiting"; host: string }
  | { k: "starting"; host: string; note: string }
  | { k: "live"; host: string }
  /** it was live; getting it back by itself */
  | { k: "lost"; host: string }
  | { k: "ended"; host: string; why: EndReason; text: string };

export interface Saved {
  id?: string;
  key?: string;
  name?: string;
}

export interface Socket {
  send(text: string): void;
  close(): void;
}

export interface Deps {
  open(on: { open: () => void; message: (text: string) => void; close: () => void }): Socket;
  show(v: View): void;
  /** The answer to an offer; throws if this browser can't. */
  offer(sdp: string): Promise<string>;
  ice(c: RTCIceCandidateInit): void;
  /** Ends the picture; the last frame stays behind the card. */
  stop(): void;
  control(on: boolean): void;
  saved(): Saved;
  save(s: Saved): void;
  name(): string;
  screen(): ScreenInfo;
}

export const LIMIT = {
  connect: 8_000,
  answer: 10_000,
  /** the computer itself gives up after 120 s */
  allow: 130_000,
  offer: 20_000,
  /** an extra display and, the first time, the video encoder */
  picture: 30_000,
  /** a new offer after the picture failed */
  again: 8_000,
} as const;
const SOON = 300;
const MAX_WAIT = 15_000;

export class Flow {
  view: View = { k: "connecting" };
  private sock: Socket | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private host = "your computer";
  private auth: Auth | null = null;
  /** let in once on this page: after a drop, come back by itself */
  private known = false;
  /** the picture was on: show "lost" until it is again */
  private wasLive = false;
  private wait = SOON;
  private noPicture = 0;
  private note = "";

  constructor(
    private d: Deps,
    private token: string | null,
    /** another computer's DeskSpan window */
    private viewer: boolean,
  ) {}

  start() {
    // A saved key goes first, also with a link: the link is the way back in
    // if the key stopped working.
    this.auth = this.first();
    if (this.auth) this.connect();
    else this.set({ k: "code", message: "" });
  }

  private first(): Auth | null {
    const s = this.d.saved();
    if (s.id && s.key) return { kind: "device", id: s.id, key: s.key };
    if (this.token) return { kind: "token", token: this.token };
    return this.viewer ? { kind: "ask" } : null;
  }

  // ---------- what the person does ----------

  submit(code: string) {
    this.auth = { kind: "code", code };
    if (this.sock) this.hello();
    else this.connect();
  }

  /** No code: the computer just asks its user. */
  ask() {
    this.auth = { kind: "ask" };
    if (this.sock) this.hello();
    else this.connect();
  }

  retry() {
    this.noPicture = 0;
    this.wait = SOON;
    this.auth = this.first() ?? { kind: "ask" };
    this.connect();
  }

  leave() {
    this.end("closed", "");
  }

  /** Awake again, or the network came back: don't sit out the pause. */
  wake() {
    if (this.view.k === "lost") this.connect();
  }

  // ---------- what the picture does ----------

  firstFrame() {
    if (this.view.k !== "starting" && this.view.k !== "lost") return;
    this.wasLive = true;
    this.noPicture = 0;
    this.wait = SOON;
    this.set({ k: "live", host: this.host });
  }

  /** The computer notices too and sends a new offer; if not, start over. */
  pictureFailed() {
    if (this.view.k !== "live" && this.view.k !== "starting" && this.view.k !== "lost") return;
    this.d.stop();
    this.progress({ k: "starting", host: this.host, note: "" }, LIMIT.again, () => this.dropped());
  }

  send(m: Outbound) {
    this.sock?.send(JSON.stringify(m));
  }

  // ---------- inside ----------

  /** The only place the view changes. */
  private set(v: View, limit?: number, then?: () => void) {
    clearTimeout(this.timer);
    this.timer = limit !== undefined && then ? setTimeout(then, limit) : undefined;
    this.view = v;
    this.d.show(v);
  }

  /** On the way back after a drop the card stays the same. */
  private progress(v: View, limit: number, then: () => void) {
    this.set(this.wasLive ? { k: "lost", host: this.host } : v, limit, then);
  }

  private hang() {
    const s = this.sock;
    this.sock = null;
    s?.close();
    this.d.stop();
  }

  private connect() {
    this.hang();
    this.note = "";
    this.progress({ k: "connecting" }, LIMIT.connect, () => this.dropped());
    let mine: Socket | null = null;
    // Whatever an older connection still says is ignored.
    const current = (f: () => void) => {
      if (mine && this.sock === mine) f();
    };
    mine = this.d.open({
      open: () => current(() => this.hello()),
      message: (t) =>
        current(() => {
          const m = parseInbound(t);
          if (m) this.on(m);
        }),
      close: () =>
        current(() => {
          this.sock = null;
          // The computer hangs up on a slow typist; the code still works.
          if (this.view.k !== "code") this.dropped();
        }),
    });
    this.sock = mine;
  }

  private hello() {
    if (!this.auth) return;
    this.progress({ k: "connecting" }, LIMIT.answer, () => this.dropped());
    this.send({ t: "hello", name: this.d.name(), screen: this.d.screen(), auth: this.auth, viewer: this.viewer });
  }

  private dropped() {
    this.hang();
    if (!this.known) {
      this.end("unreachable", "");
      return;
    }
    this.auth = this.first() ?? { kind: "ask" };
    const pause = this.wait;
    this.wait = Math.min(this.wait * 2, MAX_WAIT);
    this.progress({ k: "connecting" }, pause, () => this.connect());
  }

  private pictureLate() {
    this.noPicture++;
    if (this.noPicture < 2) this.dropped();
    else this.end("no-picture", this.note);
  }

  private end(why: EndReason, text: string) {
    this.hang();
    this.wasLive = false;
    this.set({ k: "ended", host: this.host, why, text });
  }

  private on(m: Inbound) {
    switch (m.t) {
      case "need-code": {
        // The key was forgotten there, or the link is old. Never a dead end:
        // the computer asks its user instead.
        const was = this.auth?.kind;
        if (was === "device") this.d.save({ name: this.d.saved().name });
        if (was === "ask") {
          this.set({ k: "code", message: "" });
          return;
        }
        this.auth = was === "device" && this.token ? { kind: "token", token: this.token } : { kind: "ask" };
        if (was === "token") this.token = null;
        this.hello();
        return;
      }
      case "wrong-code":
        this.set({ k: "code", message: m.left > 0 ? "That code didn't match. Try again." : "That code didn't match. The computer now shows a new one." });
        return;
      case "wait":
        this.token = null;
        if (m.host) this.host = m.host;
        this.wasLive = false;
        this.set({ k: "waiting", host: this.host }, LIMIT.allow, () => this.end("late", ""));
        return;
      case "denied":
        this.end(m.late ? "late" : "denied", "");
        return;
      case "welcome":
        this.known = true;
        this.token = null;
        this.host = m.host;
        if (m.key) this.d.save({ id: m.id, key: m.key, name: this.d.saved().name });
        this.d.control(m.control);
        this.progress({ k: "starting", host: this.host, note: "" }, LIMIT.offer, () => this.pictureLate());
        this.send({ t: "screen-start" });
        return;
      case "offer":
        void this.answer(m.sdp);
        return;
      case "ice":
        this.d.ice(m.c);
        return;
      case "control":
        this.d.control(m.on);
        return;
      case "notice":
        this.note = m.text;
        // Same clock: only the words change.
        if (this.view.k === "starting") {
          this.view = { ...this.view, note: m.text };
          this.d.show(this.view);
        }
        return;
      case "bye":
        this.end("bye", m.reason);
    }
  }

  private async answer(sdp: string) {
    const s = this.sock;
    this.d.stop();
    this.progress({ k: "starting", host: this.host, note: this.note }, LIMIT.picture, () => this.pictureLate());
    try {
      const answer = await this.d.offer(sdp);
      if (this.sock === s) this.send({ t: "answer", sdp: answer });
    } catch (e) {
      console.warn("offer", e);
      if (this.sock === s && s) this.end("unsupported", "");
    }
  }
}

/** The card for a view: what happened, and what to do. */
export function card(v: View): { title: string; text: string; busy: boolean; go: string | null; close: string | null } {
  const c = (title: string, text: string, busy: boolean, go: string | null, close: string | null) => ({ title, text, busy, go, close });
  switch (v.k) {
    case "connecting":
      return c("Connecting…", "", true, null, "Cancel");
    case "code":
      return c("Enter the code", v.message || "In DeskSpan on your computer, choose Another Computer to see it.", false, null, null);
    case "waiting":
      return c(`Waiting for ${v.host}…`, "Click Allow on your computer.", true, null, "Cancel");
    case "starting":
      return c(`Connected to ${v.host}`, v.note || "Starting the picture…", true, null, "Cancel");
    case "live":
      return c("", "", false, null, null);
    case "lost":
      return c(`Lost connection to ${v.host}`, "Reconnecting by itself…", true, "Reconnect", "Close");
    case "ended":
      switch (v.why) {
        case "closed":
          return c("Disconnected", `${v.host} still knows this device.`, false, "Reconnect", null);
        case "bye":
          return c("Disconnected", v.text, false, "Reconnect", null);
        case "denied":
          return c("Not allowed", `${v.host} said no. You can ask again.`, false, "Try Again", null);
        case "late":
          return c("Nobody answered", `Click Allow on ${v.host} when it asks.`, false, "Try Again", null);
        case "unreachable":
          return c("Can't find your computer", "Check that DeskSpan is open there and that both are on the same Wi-Fi.", false, "Try Again", null);
        case "no-picture":
          return c("The picture didn't start", v.text || "Look at DeskSpan on your computer: it may need permission to show the screen.", false, "Try Again", null);
        case "unsupported":
          return c("This browser can't show the picture", "Update it, or open the page in Safari, Chrome, Edge or Firefox.", false, "Try Again", null);
      }
  }
}
