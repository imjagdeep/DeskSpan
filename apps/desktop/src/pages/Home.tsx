// Home: one thing to do at a time. Ready: choose how to use the other screen
// and connect it. Connected: how it's going and a few switches.

import { relaunch } from "@tauri-apps/plugin-process";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useCallback, useEffect, useRef, useState } from "react";
import { DisplaysIcon, SettingsIcon, SoundIcon, TouchIcon, UsbIcon, WifiIcon } from "../components/Icons";
import { Nearby } from "../components/Nearby";
import { api, type Device, type HubStatus, type Permissions, type SessionView } from "../lib/api";
import { androidStep, appleStep, edgeTo, health, homeState, onCable, road, shownAddress } from "../lib/home";
import { refreshHub, useDevices, useHub } from "../lib/hub";
import { PRESETS, presetOf, type PresetId } from "../lib/picture";
import { saveSettings, useSettings } from "../lib/settings";
import { toastError, useAppInfo } from "../lib/store";

/** Runs one thing at a time, then shows the new state. */
function useAct() {
  const [busy, setBusy] = useState(false);
  const act = useCallback(async (f: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      toastError(e);
    }
    await refreshHub();
    setBusy(false);
  }, []);
  return { busy, act };
}

function usePermissions(): Permissions | null {
  const mac = useAppInfo()?.platform === "macos";
  const [p, setP] = useState<Permissions | null>(null);
  useEffect(() => {
    if (!mac) return;
    const look = () => void api.permissions().then(setP).catch(toastError);
    look();
    const t = window.setInterval(look, 3000);
    return () => window.clearInterval(t);
  }, [mac]);
  return p;
}

export function Home({ onArrange }: { onArrange: () => void }) {
  const hub = useHub();
  const { busy, act } = useAct();
  const allowed = usePermissions();
  const [adding, setAdding] = useState(false);
  const state = homeState(hub);
  // Setup comes back by itself when the last device leaves.
  useEffect(() => setAdding(false), [state]);

  if (!hub) return <div className="page home muted">…</div>;

  if (state === "off" || state === "problem")
    return (
      <div className="page home">
        <Head title={state === "off" ? "Sharing is off" : "DeskSpan couldn't start sharing"} />
        <ModeCards />
        <div className="card start-card">
          {state === "off" ? (
            <p>Turn it on and your other devices can find this computer. Nothing connects without your yes.</p>
          ) : (
            <p>{hub.problem?.kind === "port-busy" ? "Another app is using DeskSpan's connection. Try again, or let DeskSpan use a different one." : hub.problem?.text}</p>
          )}
          <div className="row center">
            <button className="big primary" disabled={busy} onClick={() => void act(startSharing)}>
              {busy ? "Starting…" : state === "off" ? "Turn on sharing" : "Try again"}
            </button>
            {hub.problem?.kind === "port-busy" && (
              <button className="big" disabled={busy} onClick={() => void act(stepAround)}>
                Use a different one
              </button>
            )}
          </div>
        </div>
      </div>
    );

  const connected = state === "connected";
  return (
    <div className="page home">
      <Head title={connected ? (hub.sessions.length === 1 ? "Connected" : `${hub.sessions.length} screens connected`) : "Ready to connect"} on>
        <button className="link" disabled={busy} onClick={() => void act(api.stopSharing)}>
          Turn off sharing
        </button>
      </Head>
      {allowed && !allowed.screen && <NeedsYes what="screen" />}
      {connected && hub.sessions.map((s) => <Active key={s.session} s={s} allowed={allowed} onArrange={onArrange} />)}
      {connected && !adding ? (
        <button className="link add" onClick={() => setAdding(true)}>
          Add another device
        </button>
      ) : (
        <>
          <ModeCards />
          <ConnectCard hub={hub} />
          <Drawer />
        </>
      )}
    </div>
  );
}

/** What went wrong is on the page itself (hub.problem), not in a passing message. */
const startSharing = () => api.startSharing().catch((e: unknown) => console.info("sharing didn't start", e));

/** The next free door: another app keeps the usual one. */
async function stepAround() {
  const s = await api.getSettings();
  if (await saveSettings({ port: s.port >= 65000 ? 47800 : s.port + 1 })) await startSharing();
}

function Head({ title, on, children }: { title: string; on?: boolean; children?: React.ReactNode }) {
  return (
    <header className="home-head">
      <span className={on ? "dot on" : "dot"} />
      <h1>{title}</h1>
      <div className="grow" />
      {children}
    </header>
  );
}

// ---------- Extend or Mirror ----------

function ModeCards() {
  const s = useSettings();
  const { busy, act } = useAct();
  const windows = useAppInfo()?.platform === "windows";
  const linux = useAppInfo()?.platform === "linux";
  const extend = (s?.extend ?? true) && !linux;
  const pick = (v: boolean) => void act(() => saveSettings({ extend: v }));
  return (
    <>
      <div className="modes" role="radiogroup" aria-label="How to use the other screen">
        <button className={extend ? "mode on" : "mode"} role="radio" aria-checked={extend} disabled={busy || !s || linux} onClick={() => pick(true)}>
          <ExtendArt />
          <strong>Extend Desktop</strong>
          <span>{linux ? "Not available on Linux yet" : "More room: move windows onto it"}</span>
        </button>
        <button className={extend ? "mode" : "mode on"} role="radio" aria-checked={!extend} disabled={busy || !s} onClick={() => pick(false)}>
          <MirrorArt />
          <strong>Mirror Screen</strong>
          <span>The same picture on both</span>
        </button>
      </div>
      {windows && extend && <ExtraScreen />}
    </>
  );
}

const ExtendArt = () => (
  <svg viewBox="0 0 120 56" className="art" aria-hidden="true">
    <rect x="8" y="6" width="58" height="38" rx="5" />
    <path d="M28 51h18" />
    <rect x="76" y="14" width="36" height="30" rx="5" />
    <rect x="50" y="18" width="42" height="17" rx="3" className="fill" />
  </svg>
);
const MirrorArt = () => (
  <svg viewBox="0 0 120 56" className="art" aria-hidden="true">
    <rect x="8" y="6" width="58" height="38" rx="5" />
    <path d="M28 51h18" />
    <rect x="76" y="14" width="36" height="30" rx="5" />
    <rect x="20" y="16" width="34" height="18" rx="3" className="fill" />
    <rect x="83" y="22" width="22" height="13" rx="3" className="fill" />
  </svg>
);

/** Windows needs a small add-on before it can have an extra screen. */
function ExtraScreen() {
  const [missing, setMissing] = useState(false);
  const { busy, act } = useAct();
  const look = useCallback(() => api.extendDriverStatus().then((v) => setMissing(v === "missing")), []);
  useEffect(() => void look().catch(toastError), [look]);
  if (!missing) return null;
  return (
    <div className="card hint">
      <div className="grow">
        <strong>One more step for Extend</strong>
        <div className="muted small">Windows needs a free add-on for extra screens (Virtual Display Driver, from GitHub). It asks for permission once. Until then the device shows a copy.</div>
      </div>
      <button className="primary" disabled={busy} onClick={() => void act(() => api.installExtendDriver().then(look))}>
        {busy ? "Adding…" : "Add it"}
      </button>
    </div>
  );
}

// ---------- connecting a device ----------

function ConnectCard({ hub }: { hub: HubStatus }) {
  const [computer, setComputer] = useState(false);
  const tab = (on: boolean, label: string) => (
    <button role="tab" aria-selected={computer === on} className={computer === on ? "active" : ""} onClick={() => setComputer(on)}>
      {label}
    </button>
  );
  return (
    <section className="card connect-card" aria-label="Connect your device">
      <h2>Connect Your Device</h2>
      <div className="segmented" role="tablist">
        {tab(false, "Phone / Tablet")}
        {tab(true, "Another Computer")}
      </div>
      {computer ? <ComputerTab hub={hub} /> : <PhoneTab hub={hub} />}
    </section>
  );
}

function NoNetwork() {
  const linux = useAppInfo()?.platform === "linux";
  return (
    <div className="no-net">
      <strong>This computer isn't on a network</strong>
      <div className="muted small">Join Wi-Fi, or plug the device in with a USB cable.</div>
      {!linux && (
        <button className="primary" onClick={() => void api.openLink("wifi").catch(toastError)}>
          Open Wi-Fi settings
        </button>
      )}
    </div>
  );
}

function PhoneTab({ hub }: { hub: HubStatus }) {
  const cable = onCable(hub) > 0;
  return (
    <div role="tabpanel">
      {hub.qr_svg ? (
        <>
          <div className="qr">
            <img alt="QR code to connect a phone or tablet" src={`data:image/svg+xml;utf8,${encodeURIComponent(hub.qr_svg)}`} />
          </div>
          <p className="scan">Scan with its camera</p>
        </>
      ) : (
        <NoNetwork />
      )}
      <div className="roads">
        {hub.urls.length > 0 && (
          <span className="road" title="Both devices need to be on the same Wi-Fi or network">
            <WifiIcon size={14} /> Same Wi-Fi
          </span>
        )}
        <span className={cable ? "road road-on" : "road"} title="Plug the device into this computer">
          <UsbIcon size={14} /> {cable ? "USB cable found" : "or USB cable"}
        </span>
      </div>
      {hub.apple.map((d) => (
        <CableRow key={d.serial} name={d.name} step={appleStep(d)} />
      ))}
      {hub.usb.phones.map((p) => (
        <CableRow key={p.serial} name={p.model} step={androidStep(p)} />
      ))}
      <Nearby computers={false} />
    </div>
  );
}

const CableRow = ({ name, step }: { name: string; step: string }) => (
  <div className="near-row">
    <UsbIcon size={18} />
    <div className="near-who">
      <div>{name}</div>
      <div className="muted small">{step}</div>
    </div>
  </div>
);

function ComputerTab({ hub }: { hub: HubStatus }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const link = hub.pair_url;
  const copy = async () => {
    if (!link) return;
    try {
      await writeText(link);
      setCopied(true);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setCopied(false), 2000);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <div role="tabpanel">
      <Nearby computers />
      {link && hub.urls[0] ? (
        <div className="by-link">
          <div className="muted small">No DeskSpan on it? Open this link in its browser.</div>
          <button className="big" onClick={() => void copy()}>
            {copied ? "Copied" : "Copy Link"}
          </button>
          <details>
            <summary className="small">Use a code instead</summary>
            <div className="muted small">
              Open{" "}
              <button className="link" title="See the page on this computer" onClick={() => void api.openLink("page").catch(toastError)}>
                {shownAddress(hub.urls[0])}
              </button>{" "}
              there and type
            </div>
            <div className="pair-code selectable" aria-label={`Code ${hub.code ?? ""}`}>
              {hub.code ?? "……"}
            </div>
          </details>
        </div>
      ) : (
        <NoNetwork />
      )}
    </div>
  );
}

// ---------- the Settings drawer ----------

const PICTURES: { id: PresetId; label: string }[] = [
  { id: "sharp", label: "Sharpest text" },
  { id: "balanced", label: "Balanced" },
  { id: "smooth", label: "Smooth motion" },
  { id: "smoothest", label: "Smoothest (fast devices)" },
  { id: "saver", label: "Save battery" },
];

function Drawer() {
  const s = useSettings();
  const hub = useHub();
  const linux = useAppInfo()?.platform === "linux";
  const { busy, act } = useAct();
  if (!s || !hub) return null;
  const now = presetOf(s.picture);
  const usb = hub.usb;
  return (
    <details className="card drawer">
      <summary>
        <SettingsIcon size={16} /> Settings
      </summary>
      {!linux && <Switch label="Audio" hint="Play this computer's sound on the device" on={s.sound} onChange={(v) => void act(() => saveSettings({ sound: v }))} />}
      <Switch label="Touch & pen control" hint="New devices may control this computer" on={s.control} onChange={(v) => void act(() => saveSettings({ control: v }))} />
      <label className="set-row">
        <span className="grow">
          Picture
          <span className="muted small block">Used from the next connection</span>
        </span>
        <select
          value={now}
          disabled={busy}
          onChange={(e) => {
            const p = PRESETS.find((x) => x.id === e.target.value)?.picture;
            if (p) void act(() => saveSettings({ picture: p }));
          }}
        >
          {now === "custom" && <option value="custom">My own (in Settings)</option>}
          {PICTURES.map((p) => (
            <option key={p.id} value={p.id}>
              {p.label}
            </option>
          ))}
        </select>
      </label>
      <div className="set-row">
        <span className="grow">
          Android over USB
          <span className="muted small block">
            {usb.setup === "ready"
              ? "On. On the phone, turn on USB debugging in Developer options."
              : (usb.error ?? "Faster than Wi-Fi. Gets a small free tool from Google the first time.")}
          </span>
        </span>
        <button disabled={busy || usb.setup === "preparing"} onClick={() => void act(usb.setup === "ready" ? api.usbOff : api.usbSetup)}>
          {usb.setup === "ready" ? "Turn off" : usb.setup === "preparing" || busy ? "Setting up…" : usb.setup === "error" ? "Try again" : "Set up"}
        </button>
      </div>
    </details>
  );
}

function Switch({ label, hint, on, onChange }: { label: string; hint: string; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="set-row">
      <span className="grow">
        {label}
        <span className="muted small block">{hint}</span>
      </span>
      <input type="checkbox" role="switch" checked={on} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

// ---------- connected ----------

function Active({ s, allowed, onArrange }: { s: SessionView; allowed: Permissions | null; onArrange: () => void }) {
  const device: Device | undefined = useDevices().find((d) => d.id === s.device_id);
  const settings = useSettings();
  const platform = useAppInfo()?.platform;
  const { busy, act } = useAct();
  const waited = useWaiting(s);
  const h = health(s, waited, allowed);
  const extend = device?.extend ?? s.picture?.extend ?? false;
  const control = device?.control ?? false;
  const fellBack = extend && s.picture?.extend === false;
  const edge = useEdge(s, extend && !fellBack);
  return (
    <section className="card active" aria-label={device?.name ?? s.name}>
      <div className="active-top">
        <span className={`light ${h.tone}`} />
        <div className="grow">
          <div className="active-name">Connected to {device?.name ?? s.name}</div>
          <div className="muted small" role="status">
            {h.tone === "good" ? `${road(s.link)} • ${h.text}` : h.text}
          </div>
        </div>
        {h.stuck && (
          <button className="primary" disabled={busy} onClick={() => void act(() => api.restartPicture(s.session))}>
            Try again
          </button>
        )}
        <button disabled={busy} onClick={() => void act(() => api.disconnect(s.session))}>
          Disconnect
        </button>
      </div>
      <div className="active-tools">
        <div className="segmented" role="group" aria-label="Display mode">
          <button className={extend ? "active" : ""} aria-pressed={extend} disabled={busy || platform === "linux"} onClick={() => void act(() => api.showOn(s.session, true))}>
            Extend
          </button>
          <button className={extend ? "" : "active"} aria-pressed={!extend} disabled={busy} onClick={() => void act(() => api.showOn(s.session, false))}>
            Mirror
          </button>
        </div>
        {platform !== "linux" && settings && (
          <Tool Icon={SoundIcon} label="Audio" on={settings.sound} disabled={busy} onClick={() => void act(() => saveSettings({ sound: !settings.sound }))} />
        )}
        <Tool Icon={TouchIcon} label="Touch & pen" on={control} disabled={busy || !device} onClick={() => void act(() => api.setControl(s.device_id, !control))} />
      </div>
      {edge && (
        <div className="muted small note">
          <span className="grow">
            To reach it, move the pointer past the <strong>{edge}</strong> edge of your main screen.
          </span>
          <button onClick={onArrange}>Change side…</button>
        </div>
      )}
      {fellBack && (
        <div className="muted small note">
          <DisplaysIcon size={14} /> An extra screen isn't available right now, so it shows a copy.
        </div>
      )}
      {fellBack && platform === "windows" && <ExtraScreen />}
      {control && allowed && !allowed.control && <NeedsYes what="control" />}
    </section>
  );
}

function Tool({ Icon, label, on, disabled, onClick }: { Icon: typeof SoundIcon; label: string; on: boolean; disabled: boolean; onClick: () => void }) {
  return (
    <button className={on ? "tool on" : "tool"} aria-pressed={on} disabled={disabled} onClick={onClick}>
      <Icon size={16} /> {label} {on ? "On" : "Off"}
    </button>
  );
}

/** Where this device's screen is; looked up again when the window comes back,
 * since System Settings can move it too. */
function useEdge(s: SessionView, extend: boolean) {
  const [edge, setEdge] = useState<ReturnType<typeof edgeTo>>(null);
  const showing = extend && s.stats !== null;
  useEffect(() => {
    if (!showing) return setEdge(null);
    let gone = false;
    const look = () => {
      void api
        .screensLayout()
        .then((l) => !gone && setEdge(edgeTo(s.name, l.screens)))
        .catch(toastError);
    };
    look();
    window.addEventListener("focus", look);
    return () => {
      gone = true;
      window.removeEventListener("focus", look);
    };
  }, [showing, s.name]);
  return edge;
}

/** Seconds this session has been without a picture. */
function useWaiting(s: SessionView): number {
  const key = `${s.session}/${s.screen_on}/${s.stats !== null}/${s.picture?.extend}`;
  const start = useRef({ key, at: Date.now() });
  if (start.current.key !== key) start.current = { key, at: Date.now() };
  const [, tick] = useState(0);
  useEffect(() => {
    if (s.stats) return;
    const t = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(t);
  }, [s.stats]);
  return s.stats ? 0 : (Date.now() - start.current.at) / 1000;
}

/** macOS: something has to be switched on in System Settings. */
function NeedsYes({ what }: { what: "screen" | "control" }) {
  const [opened, setOpened] = useState(false);
  const screen = what === "screen";
  return (
    <div className="card hint" role="status">
      <div className="grow">
        <strong>{screen ? "Let DeskSpan show your screen" : "Let the device control this Mac"}</strong>
        <div className="muted small">
          {screen ? "macOS asks for this once. Turn on DeskSpan under Screen Recording, then restart it. Already on? Remove it there with − and add it again." : "macOS asks for this once. Turn on DeskSpan under Accessibility."}
        </div>
      </div>
      <button
        className={opened && screen ? "" : "primary"}
        onClick={() => {
          setOpened(true);
          void api.openLink(screen ? "screen-permission" : "control-permission").catch(toastError);
        }}
      >
        Open settings
      </button>
      {opened && screen && (
        <button className="primary" onClick={() => void relaunch().catch(toastError)}>
          Restart DeskSpan
        </button>
      )}
    </div>
  );
}
