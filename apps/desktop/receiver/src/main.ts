// The receiver: pair with DeskSpan on the computer, then show its screen
// full size and (if allowed there) send touch, pen and mouse back.

import "./style.css";
import { toScreen } from "./geometry";
import { guessDeviceName, type InputEvent, type ScreenInfo } from "@deskspan/protocol";
import { card, Flow, type Saved, type View } from "./flow";
import { lagging, summarize, telemetry, type Stat } from "./stats";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

// The computer to talk to: the page's own server, or (in the DeskSpan Screen
// app, whose page is local) the address it was opened with: ?host=ip:port.
const HOST = (() => {
  const h = new URLSearchParams(location.search).get("host");
  return h && /^[\w.:[\]-]+$/.test(h) ? h : location.host;
})();
// Opened in another computer's DeskSpan window (Connect): that window is
// the screen already, and ?name= is that computer's name.
const PARAMS = new URLSearchParams(location.search);
const IN_APP = PARAMS.get("viewer") === "1";
/** ...in a window that goes full screen when the title asks (lib.rs). */
const APP_FULL = IN_APP && PARAMS.get("full") === "1";
const APP_NAME = (PARAMS.get("name") ?? "").slice(0, 60);
const video = $<HTMLVideoElement>("screen");
const last = $<HTMLCanvasElement>("last");
const panel = $<HTMLElement>("panel");
const spinner = $<HTMLElement>("spinner");
const title = $<HTMLElement>("title");
const text = $<HTMLElement>("text");
const codeForm = $<HTMLFormElement>("code-form");
const codeInput = $<HTMLInputElement>("code");
const go = $<HTMLButtonElement>("go");
const close = $<HTMLButtonElement>("close");
const handle = $<HTMLButtonElement>("handle");
const bar = $<HTMLElement>("bar");
const infoBtn = $<HTMLButtonElement>("info");
const dot = $<HTMLElement>("dot");
const slow = $<HTMLElement>("slow");
const soundBtn = $<HTMLButtonElement>("sound");
const touchBtn = $<HTMLButtonElement>("touch");
const fullBtn = $<HTMLButtonElement>("full");
const leaveBtn = $<HTMLButtonElement>("leave");
const about = $<HTMLElement>("about");
const aboutTitle = $<HTMLElement>("about-title");
const aboutText = $<HTMLElement>("about-text");
const first = $<HTMLButtonElement>("first");
const filesInput = $<HTMLInputElement>("files");
const cameraInput = $<HTMLInputElement>("camera");
const sendList = $<HTMLUListElement>("send-list");

// ---------- saved device (browser storage; may be unavailable) ----------

// One pairing per computer: the app talks to several from one origin.
const STORE = HOST === location.host ? "deskspan-device" : `deskspan-device@${HOST}`;

function loadSaved(): Saved {
  try {
    const raw = localStorage.getItem(STORE);
    const v: unknown = raw ? JSON.parse(raw) : {};
    return typeof v === "object" && v !== null ? (v as Saved) : {};
  } catch {
    // Private window or blocked storage: pair each time.
    return {};
  }
}

function save(s: Saved) {
  try {
    localStorage.setItem(STORE, JSON.stringify(s));
  } catch {
    // Not remembered: the next visit asks for a code again.
  }
}

let saved = loadSaved();
const deviceName = () => saved.name || APP_NAME || guessDeviceName(navigator.userAgent, navigator.maxTouchPoints || 0);

// A one-time link from the QR code: #t=<token>. Taken out of the address bar
// so it isn't bookmarked or shared by accident.
let token: string | null = null;
{
  const m = /(?:^#|&)t=([0-9a-f]{16,64})/.exec(location.hash);
  if (m) token = m[1];
  if (location.hash) history.replaceState(null, "", location.pathname);
}

// ---------- what is on screen ----------

const live = () => document.body.classList.contains("live");
let brief = 0;

function show(v: View) {
  const c = card(v);
  const on = v.k === "live";
  document.body.classList.toggle("live", on);
  document.body.classList.toggle("frozen", v.k === "lost");
  // A drop of a second or two only holds the picture still.
  if (v.k !== "lost") {
    window.clearTimeout(brief);
    brief = 0;
    document.body.classList.remove("brief");
  } else if (!brief) {
    document.body.classList.add("brief");
    brief = window.setTimeout(() => document.body.classList.remove("brief"), 2000);
  }
  panel.hidden = on;
  spinner.hidden = !c.busy;
  if (title.textContent !== c.title) title.textContent = c.title;
  if (text.textContent !== c.text) text.textContent = c.text;
  const wasCode = !codeForm.hidden;
  codeForm.hidden = v.k !== "code";
  if (v.k === "code" && !wasCode) codeInput.focus();
  go.hidden = c.go === null;
  go.textContent = c.go;
  close.hidden = c.close === null;
  close.textContent = c.close;
  if (on) {
    aboutTitle.textContent = `Connected to ${v.host}`;
    requestWake();
    flashBar();
    offerFirstTap();
  } else {
    releaseKeys();
    touches.clear();
    hideBar();
    handle.hidden = true;
    first.hidden = true;
    if (v.k === "ended") {
      releaseWake();
      // Nothing to see any more: give the screen back, and fill it next time.
      if (appFull) {
        askAppFull(false);
        offered = false;
      }
    }
  }
}

// ---------- connection ----------

let pc: RTCPeerConnection | null = null;
let input: RTCDataChannel | null = null;
/** the computer lets this device control it */
let control = false;
/** ...and the person here wants touches to go there */
let touchOn = true;

function screenInfo(): ScreenInfo {
  return { w: Math.round(window.innerWidth), h: Math.round(window.innerHeight), dpr: window.devicePixelRatio || 1 };
}

const flow = new Flow(
  {
    open: (on) => {
      const sock = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${HOST}/ws`);
      sock.onopen = on.open;
      sock.onmessage = (ev) => {
        if (typeof ev.data === "string") on.message(ev.data);
      };
      sock.onclose = on.close;
      return {
        send: (t) => {
          if (sock.readyState === WebSocket.OPEN) sock.send(t);
        },
        close: () => sock.close(),
      };
    },
    show,
    offer: onOffer,
    ice: (c) => void pc?.addIceCandidate(c).catch((e: unknown) => console.warn("ice", e)),
    stop: closePeer,
    control: (on) => {
      if (!on) releaseKeys();
      control = on;
      controls();
    },
    saved: () => saved,
    save: (s) => {
      saved = s;
      save(s);
    },
    name: deviceName,
    screen: screenInfo,
  },
  token,
  IN_APP,
);

async function onOffer(sdp: string): Promise<string> {
  // Same network only: no STUN/TURN servers, nothing leaves the network.
  const peer = new RTCPeerConnection({ iceServers: [] });
  pc = peer;
  peer.onicecandidate = (ev) => {
    if (ev.candidate && pc === peer) flow.send({ t: "ice", c: ev.candidate.toJSON() });
  };
  peer.ontrack = (ev) => {
    const stream = ev.streams[0] ?? new MediaStream([ev.track]);
    if (video.srcObject !== stream) video.srcObject = stream;
    // Only offer sound when the computer sends some.
    soundBtn.hidden = stream.getAudioTracks().length === 0;
    play();
  };
  peer.ondatachannel = (ev) => {
    if (ev.channel.label === "input") input = ev.channel;
  };
  peer.onconnectionstatechange = () => {
    if (peer.connectionState === "failed" && pc === peer) flow.pictureFailed();
  };
  await peer.setRemoteDescription({ type: "offer", sdp });
  const answer = await peer.createAnswer();
  await peer.setLocalDescription(answer);
  return peer.localDescription?.sdp ?? answer.sdp ?? "";
}

/** Some browsers (Low Power Mode on an iPhone) refuse to start without a tap. */
function play() {
  video.play().catch((e: unknown) => {
    if (e instanceof DOMException && e.name === "NotAllowedError") {
      if (!video.muted) {
        // A new picture may start silently at least.
        setMuted(true);
        play();
        return;
      }
      first.textContent = "Tap to show the screen";
      first.hidden = false;
    }
  });
}

// "Live" is when a picture is really there, not when one was promised.
for (const e of ["playing", "resize", "timeupdate"]) {
  video.addEventListener(e, () => {
    if (pc && video.videoWidth > 0 && video.readyState >= 2) flow.firstFrame();
  });
}

// ---------- how it is going ----------

let lastVideo: Stat | null = null;
let slowFor = 0;
window.setInterval(() => {
  const peer = pc;
  if (!peer) return;
  peer
    .getStats()
    .then((report) => {
      if (pc !== peer) return;
      const all = [...report.values()] as Stat[];
      // The computer shows these and fits the picture to the network.
      const t = telemetry(all, lastVideo);
      lastVideo = summarize(all, lastVideo).video;
      if (!t) return;
      flow.send({ t: "stats", ...t });
      // Three seconds in a row, so one hiccup doesn't raise it.
      slowFor = lagging(t) ? slowFor + 1 : 0;
      health(slowFor >= 3);
    })
    .catch((e: unknown) => console.warn("stats", e));
}, 1000);

function health(bad: boolean) {
  dot.classList.toggle("warn", bad);
  slow.hidden = !bad;
  infoBtn.setAttribute("aria-label", bad ? "Slow connection. Details" : "Connected. Details");
  aboutText.textContent = bad ? "Slow connection. Move closer to the router, or use a USB cable." : "Working smoothly.";
}
health(false);

function closePeer() {
  input = null;
  lastVideo = null;
  slowFor = 0;
  health(false);
  if (!pc) return;
  keepLast();
  pc.onicecandidate = null;
  pc.ontrack = null;
  pc.onconnectionstatechange = null;
  pc.close();
  pc = null;
  video.srcObject = null;
}

/** The last picture stays, dimmed, while it reconnects. */
function keepLast() {
  if (!video.videoWidth || video.readyState < 2) return;
  last.width = video.videoWidth;
  last.height = video.videoHeight;
  last.getContext("2d")?.drawImage(video, 0, 0);
}

// ---------- the card's buttons ----------

codeForm.addEventListener("submit", (ev) => {
  ev.preventDefault();
  const code = codeInput.value.replace(/\D/g, "");
  codeInput.value = "";
  if (code.length === 6) flow.submit(code);
  else codeInput.focus();
});
// The sixth digit is enough.
codeInput.addEventListener("input", () => {
  if (codeInput.value.replace(/\D/g, "").length === 6) codeForm.requestSubmit();
});
$("ask").addEventListener("click", () => flow.ask());
go.addEventListener("click", () => flow.retry());
close.addEventListener("click", () => flow.leave());
window.addEventListener("online", () => flow.wake());

// ---------- send files ----------

filesInput.addEventListener("change", () => void sendFiles(filesInput));
cameraInput.addEventListener("change", () => void sendFiles(cameraInput));
$("camera-row").hidden = !navigator.maxTouchPoints;

/** One file to /api/send, with progress. Resolves with the saved name. */
function upload(file: File, bar: HTMLProgressElement): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!saved.id || !saved.key) {
      reject(new Error("connect again first"));
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open("POST", `http://${HOST}/api/send?name=${encodeURIComponent(file.name || "photo.jpg")}`);
    xhr.setRequestHeader("X-DeskSpan-Device", saved.id);
    xhr.setRequestHeader("X-DeskSpan-Key", saved.key);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) bar.value = e.loaded / e.total;
    };
    xhr.onload = () => {
      if (xhr.status === 200) {
        try {
          resolve((JSON.parse(xhr.responseText) as { saved?: string }).saved ?? file.name);
        } catch {
          resolve(file.name);
        }
      } else reject(new Error(xhr.responseText || `failed (${xhr.status})`));
    };
    xhr.onerror = () => reject(new Error("the connection broke off"));
    xhr.send(file);
  });
}

let sending = false;
async function sendFiles(picker: HTMLInputElement) {
  const files = Array.from(picker.files ?? []);
  picker.value = "";
  if (files.length === 0 || sending) return;
  sending = true;
  let sent = 0;
  for (const file of files) {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = file.name || "photo";
    const bar = document.createElement("progress");
    bar.max = 1;
    bar.value = 0;
    li.append(name, bar);
    sendList.prepend(li);
    try {
      const stored = await upload(file, bar);
      bar.remove();
      name.textContent = `${stored} ✓`;
      name.classList.add("done");
      sent++;
    } catch (e) {
      bar.remove();
      name.textContent = `${file.name}: ${e instanceof Error ? e.message : "not sent"}`;
      name.classList.add("failed");
    }
  }
  sending = false;
  if (sent > 0) flow.send({ t: "sent", count: sent });
}

// ---------- the floating controls ----------

leaveBtn.addEventListener("click", () => flow.leave());

function setMuted(m: boolean) {
  video.muted = m;
  soundBtn.setAttribute("aria-pressed", String(!m));
  soundBtn.setAttribute("aria-label", m ? "Turn sound on" : "Turn sound off");
}
setMuted(true);
soundBtn.addEventListener("click", () => {
  // Browsers only start sound after a tap: this is one.
  setMuted(!video.muted);
  play();
});

function controls() {
  touchBtn.hidden = !control;
  touchBtn.setAttribute("aria-pressed", String(touchOn));
  touchBtn.setAttribute("aria-label", touchOn ? "Stop controlling the computer" : "Control the computer");
  // While touches go to the computer, a tap can't bring the controls up.
  handle.hidden = !(live() && control && touchOn);
}
touchBtn.addEventListener("click", () => {
  releaseKeys();
  touchOn = !touchOn;
  controls();
});

let barTimer = 0;
function flashBar() {
  bar.hidden = false;
  bar.classList.remove("away");
  controls();
  window.clearTimeout(barTimer);
  barTimer = window.setTimeout(() => {
    // Not from under a mouse or the keyboard, or with its panel open.
    const mouse = window.matchMedia("(hover: hover)").matches && bar.matches(":hover");
    if (!about.hidden || mouse || bar.querySelector(":focus-visible")) flashBar();
    else bar.classList.add("away");
  }, 3000);
}
function hideBar() {
  window.clearTimeout(barTimer);
  bar.hidden = true;
  showAbout(false);
}
function showAbout(on: boolean) {
  about.hidden = !on;
  infoBtn.setAttribute("aria-expanded", String(on));
}
infoBtn.addEventListener("click", () => showAbout(about.hidden !== false));
bar.addEventListener("pointerdown", flashBar);
handle.addEventListener("click", flashBar);
document.addEventListener("pointermove", (e) => {
  if (live() && e.pointerType === "mouse" && (e.clientY < 10 || !(control && touchOn))) flashBar();
});

// ---------- full screen ----------

type FsElement = HTMLElement & { webkitRequestFullscreen?: () => void };
const canFullScreen = () => {
  const el = document.documentElement as FsElement;
  return !!(el.requestFullscreen || el.webkitRequestFullscreen);
};
const inFullScreen = () =>
  !!document.fullscreenElement || window.matchMedia("(display-mode: fullscreen), (display-mode: standalone)").matches;

function enterFullScreen() {
  const el = document.documentElement as FsElement;
  if (el.requestFullscreen) void el.requestFullscreen({ navigationUI: "hide" }).catch(() => undefined);
  else el.webkitRequestFullscreen?.();
}

const PLAIN_TITLE = document.title;
let appFull = false;
function setAppFull(on: boolean) {
  appFull = on;
  document.title = on ? "DeskSpan (full screen)" : PLAIN_TITLE;
  marksFull();
}
if (APP_FULL) {
  // The window says so when it changed another way.
  (window as Window & { deskspanFull?: (on: boolean) => void }).deskspanFull = (on) => {
    // Still on its way there: the first sizes come before it is full.
    if (on || Date.now() - asked > 1500) setAppFull(on);
  };
}
let asked = 0;
function askAppFull(on: boolean) {
  asked = Date.now();
  setAppFull(on);
}

const wantsFull = () => !IN_APP && canFullScreen() && !inFullScreen();
fullBtn.hidden = !APP_FULL && !canFullScreen();

/** Browsers only go full screen after a tap, so offer one big button, once. */
let offered = false;
function offerFirstTap() {
  if (APP_FULL) {
    // An app may just do it. Left once, it stays a window.
    if (!offered) askAppFull(true);
    offered = true;
    return;
  }
  first.hidden = offered || !wantsFull();
  first.textContent = "Tap for full screen";
  offered = true;
  if (!first.hidden) window.setTimeout(() => (first.hidden = true), 6000);
}
first.addEventListener("click", () => {
  first.hidden = true;
  play();
  if (wantsFull()) enterFullScreen();
});
function marksFull() {
  fullBtn.setAttribute("aria-label", appFull || document.fullscreenElement ? "Leave full screen" : "Full screen");
}
document.addEventListener("fullscreenchange", marksFull);
marksFull();

fullBtn.addEventListener("click", () => {
  if (APP_FULL) return askAppFull(!appFull);
  if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
  else enterFullScreen();
});

// iOS ignores user-scalable=no: no accidental zoom.
for (const e of ["gesturestart", "gesturechange"]) document.addEventListener(e, (ev) => ev.preventDefault(), { passive: false });
document.addEventListener(
  "touchmove",
  (e) => {
    if (live() && !about.contains(e.target as Node)) e.preventDefault();
  },
  { passive: false },
);

// ---------- screen size, wake lock ----------

let resizeTimer = 0;
window.addEventListener("resize", () => {
  window.clearTimeout(resizeTimer);
  resizeTimer = window.setTimeout(() => flow.send({ t: "screen", ...screenInfo() }), 300);
});

type WakeLockLike = { release: () => Promise<void> };
let wake: WakeLockLike | null = null;
function requestWake() {
  const nav = navigator as Navigator & { wakeLock?: { request: (t: "screen") => Promise<WakeLockLike> } };
  if (!nav.wakeLock || wake) return;
  nav.wakeLock
    .request("screen")
    .then((l) => (wake = l))
    .catch(() => undefined);
}
function releaseWake() {
  void wake?.release().catch(() => undefined);
  wake = null;
}
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    wake = null;
    if (live()) {
      requestWake();
      // Phones pause the picture in the background.
      play();
    }
    flow.wake();
  }
});

// ---------- input back to the computer ----------

function sendInput(ev: InputEvent) {
  if (control && touchOn && input && input.readyState === "open") input.send(JSON.stringify(ev));
}

const POINTER: Record<string, "t" | "p" | "m"> = { touch: "t", pen: "p", mouse: "m" };
const touches = new Set<number>();

function pointer(e: PointerEvent, kind: "d" | "m" | "u" | "c") {
  const spot = toScreen(e.clientX, e.clientY, video.getBoundingClientRect(), video.videoWidth, video.videoHeight);
  if (kind === "d" && !spot.inside) return;
  sendInput({
    k: "p",
    e: kind,
    id: e.pointerId,
    pt: POINTER[e.pointerType] ?? "m",
    x: spot.x,
    y: spot.y,
    pr: e.pressure,
    tx: e.tiltX || 0,
    ty: e.tiltY || 0,
    b: e.buttons,
  });
}

video.addEventListener("pointerdown", (e) => {
  if (!about.hidden) showAbout(false);
  if (!control || !touchOn) {
    flashBar();
    return;
  }
  if (e.pointerType === "touch") {
    touches.add(e.pointerId);
    if (touches.size >= 3) {
      flashBar();
      return;
    }
  }
  video.setPointerCapture(e.pointerId);
  pointer(e, "d");
});
video.addEventListener("pointermove", (e) => {
  if (e.buttons || e.pointerType !== "touch") pointer(e, "m");
});
video.addEventListener("pointerup", (e) => {
  touches.delete(e.pointerId);
  pointer(e, "u");
});
video.addEventListener("pointercancel", (e) => {
  touches.delete(e.pointerId);
  pointer(e, "c");
});
video.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    const spot = toScreen(e.clientX, e.clientY, video.getBoundingClientRect(), video.videoWidth, video.videoHeight);
    sendInput({ k: "w", x: spot.x, y: spot.y, dx: e.deltaX, dy: e.deltaY });
  },
  { passive: false },
);
video.addEventListener("contextmenu", (e) => e.preventDefault());

// Keys go to the computer while its screen shows and control is allowed.
// Shortcuts the OS keeps for itself (Alt+Tab, Command+Tab) stay here.
const MAC_KEYBOARD = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
const keysDown = new Set<string>();
function keyEvent(e: KeyboardEvent, kind: "d" | "u") {
  // F11 always switches; Esc leaves, unless it belongs to the other computer.
  const theirs = live() && control && touchOn;
  if (APP_FULL && kind === "d" && (e.code === "F11" || (e.code === "Escape" && appFull && !theirs))) {
    e.preventDefault();
    if (!e.repeat) askAppFull(!appFull);
    return;
  }
  if (!theirs || !e.code) return;
  // The page's own fields (the code form) keep their keys.
  if (e.target instanceof HTMLInputElement) return;
  // A button reached with the keyboard is pressed here, not there.
  if (bar.querySelector(":focus-visible") && ["Enter", "Space", "Tab"].includes(e.code)) return;
  e.preventDefault();
  if (kind === "d") keysDown.add(e.code);
  else if (!keysDown.delete(e.code)) return;
  sendInput({ k: "k", e: kind, code: e.code, mac: MAC_KEYBOARD });
}
function releaseKeys() {
  for (const code of keysDown) sendInput({ k: "k", e: "u", code, mac: MAC_KEYBOARD });
  keysDown.clear();
}
window.addEventListener("keydown", (e) => keyEvent(e, "d"));
window.addEventListener("keyup", (e) => keyEvent(e, "u"));
// Switching away mid-press: nothing stays held on the computer.
window.addEventListener("blur", releaseKeys);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") releaseKeys();
});

if ("RTCPeerConnection" in window) flow.start();
else show({ k: "ended", host: "", why: "unsupported", text: "" });
