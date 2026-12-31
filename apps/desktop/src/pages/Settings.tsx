import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { useEffect, useState } from "react";
import { PageHeader } from "../components/Common";
import { DeskLabTools } from "../components/DeskLab";
import { api, type Settings } from "../lib/api";
import { saveSettings, useSettings } from "../lib/settings";
import { DEFAULT_PICTURE, type Picture, type PictureSize } from "../lib/picture";
import { setAutoUpdate, setTheme, toastError, useAppInfo, useAutoUpdate, useTheme, type Theme } from "../lib/store";
import { checkAndDownload, installNow, useUpdate } from "../lib/updates";

export function SettingsPage({ onDetails }: { onDetails: () => void }) {
  const info = useAppInfo();
  const theme = useTheme();
  const auto = useAutoUpdate();
  const st = useUpdate();
  const busy = st.kind === "checking" || st.kind === "downloading" || st.kind === "installing";
  const s = useSettings();
  const [port, setPort] = useState("");
  const [startup, setStartup] = useState<boolean | null>(null);

  useEffect(() => {
    isEnabled()
      .then(setStartup)
      .catch(() => setStartup(null));
  }, []);

  const saved = s?.port;
  useEffect(() => {
    if (saved !== undefined) setPort(String(saved));
  }, [saved]);
  const save = (patch: Partial<Settings>) => saveSettings(patch);

  const savePort = () => {
    const n = Number(port);
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      toastError("Choose a port between 1024 and 65535.");
      if (s) setPort(String(s.port));
      return;
    }
    if (s && n !== s.port) void save({ port: n });
  };

  const setStartWith = async (on: boolean) => {
    try {
      await (on ? enable() : disable());
      setStartup(await isEnabled());
    } catch (e) {
      toastError(e);
    }
  };

  const windows = info?.platform === "windows";

  return (
    <div className="page">
      <PageHeader title="Settings" />

      {s && (
        <div className="card">
          <h2>Network</h2>
          <label className="check-row">
            <input type="checkbox" checked={s.listen_everywhere} onChange={(e) => void save({ listen_everywhere: e.target.checked })} />
            <span>
              Also allow connections over VPNs and other networks
              <span className="muted small block">
                Off: only devices on your home or office network (and USB tethering) can reach DeskSpan. Turn on to use it over Tailscale or a
                similar VPN.
              </span>
            </span>
          </label>
          <div className="setting-line">
            <span>
              Port
              <span className="muted small block">Change it only if another app already uses {s.port}.</span>
            </span>
            <input
              className="mono"
              style={{ width: 90 }}
              inputMode="numeric"
              aria-label="Port"
              value={port}
              onChange={(e) => setPort(e.target.value.replace(/\D/g, "").slice(0, 5))}
              onBlur={savePort}
              onKeyDown={(e) => e.key === "Enter" && savePort()}
            />
          </div>
        </div>
      )}

      {s && <PictureCard picture={s.picture ?? DEFAULT_PICTURE} onChange={(picture) => void save({ picture })} />}

      {s && (
        <div className="card">
          <h2>Sound</h2>
          <label className="check-row">
            <input type="checkbox" checked={s.sound} onChange={(e) => void save({ sound: e.target.checked })} />
            <span>
              Send the computer's sound to the devices
              <span className="muted small block">
                Videos and calls play on the phone or tablet showing the screen (tap the sound button there). Windows and macOS; on a Mac it uses the same
                Screen Recording permission as the picture.
              </span>
            </span>
          </label>
        </div>
      )}

      {s && (
        <div className="card">
          <h2>Start-up</h2>
          <label className="check-row">
            <input type="checkbox" checked={s.start_on_launch} onChange={(e) => void save({ start_on_launch: e.target.checked })} />
            <span>
              Turn on sharing when DeskSpan starts
              <span className="muted small block">Phones and tablets then find this computer by themselves. A new one still needs your yes.</span>
            </span>
          </label>
          {startup !== null && (
            <label className="check-row">
              <input type="checkbox" checked={startup} onChange={(e) => void setStartWith(e.target.checked)} />
              <span>
                Start with the computer
                <span className="muted small block">DeskSpan waits quietly in the {windows ? "tray" : "menu bar"}.</span>
              </span>
            </label>
          )}
          {info?.platform === "macos" && (
            <p className="muted small">
              A Mac with no monitor (like a Mac mini with an iPad as its screen): turn on both options above, turn on automatic login in System
              Settings › Users &amp; Groups (macOS doesn't let apps share the login window), and under Devices set the iPad to Extend and Main
              display.
            </p>
          )}
        </div>
      )}

      <div className="card">
        <div className="setting-line">
          <span>
            Something not right?
            <span className="muted small block">Speed, picture size and the log for each device.</span>
          </span>
          <button onClick={onDetails}>Connection details</button>
        </div>
      </div>

      <div className="card">
        <h2>Appearance</h2>
        <div className="segmented" role="group" aria-label="Theme">
          {(["system", "light", "dark"] as Theme[]).map((t) => (
            <button key={t} className={theme === t ? "active" : ""} onClick={() => setTheme(t)}>
              {t === "system" ? "System" : t === "light" ? "Light" : "Dark"}
            </button>
          ))}
        </div>
      </div>

      <div className="card">
        <div className="about-row">
          <div>
            <div className="about-title">
              DeskSpan <span className="muted">{info?.version}</span>
            </div>
            <div className="muted small">
              {st.kind === "idle" && (auto ? "Updates download automatically." : "Automatic updates are off.")}
              {st.kind === "checking" && "Checking GitHub for a newer version…"}
              {st.kind === "latest" && "You have the latest version."}
              {st.kind === "downloading" && `Downloading ${st.version}${st.pct != null ? ` (${st.pct}%)` : ""}…`}
              {st.kind === "ready" && `Version ${st.version} is downloaded and ready.`}
              {st.kind === "installing" && `Installing ${st.version}… DeskSpan restarts by itself.`}
              {st.kind === "error" && <span className="error-text">Couldn't update: {st.message}</span>}
            </div>
          </div>
          {st.kind === "ready" ? (
            <button className="primary" onClick={() => void installNow()}>
              Restart to update
            </button>
          ) : (
            <button disabled={busy} onClick={() => void checkAndDownload(true)}>
              Check for updates
            </button>
          )}
        </div>
        <label className="check-row">
          <input type="checkbox" checked={auto} onChange={(e) => setAutoUpdate(e.target.checked)} />
          <span>
            Download updates automatically
            <span className="muted small block">
              Checks GitHub once a day, downloads new versions in the background (signature-checked) and asks you to restart. Your screen
              only ever goes to the devices you allow, over your own network.
            </span>
          </span>
        </label>
        <div className="more-tools">
          <DeskLabTools own="deskspan" />
          <div className="muted small made-by">
            OpenH264 Video Codec provided by Cisco Systems, Inc. (downloaded from Cisco the first time you share; BSD licence).
          </div>
          <div className="muted small made-by">
            Open source, MIT licence. Made by Jagdeep Sandhu ·{" "}
            <button className="link" onClick={() => api.openLink("developer").catch(toastError)}>
              github.com/imjagdeep
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

/** The default picture: size, frame rate and the battery saver. */
function PictureCard({ picture, onChange }: { picture: Picture; onChange: (p: Picture) => void }) {
  const sizes: { id: PictureSize; label: string; hint: string }[] = [
    { id: "full", label: "Full", hint: "Up to 4K: sharpest text, most work for both devices" },
    { id: "balanced", label: "Balanced", hint: "Up to 2560 wide: sharp on most screens" },
    { id: "light", label: "Light", hint: "Up to 1600 wide: easiest on Wi-Fi and batteries" },
  ];
  return (
    <div className="card">
      <h2>Picture</h2>
      <p className="muted small">
        For the main screen and for devices without their own choice (set one under Devices). Takes effect the next time a device connects.
      </p>
      <div className="setting-line">
        <span>Size</span>
        <div className="segmented" role="group" aria-label="Picture size">
          {sizes.map((z) => (
            <button key={z.id} title={z.hint} className={picture.size === z.id ? "active" : ""} onClick={() => onChange({ ...picture, size: z.id })}>
              {z.label}
            </button>
          ))}
        </div>
      </div>
      <div className="setting-line">
        <span>
          Frame rate
          <span className="muted small block">120 suits ProMotion iPads and fast phones; a ceiling, big screens may manage fewer.</span>
        </span>
        <div className="segmented" role="group" aria-label="Frame rate">
          {[30, 60, 120].map((f) => (
            <button key={f} className={picture.fps === f ? "active" : ""} onClick={() => onChange({ ...picture, fps: f })}>
              {f} fps
            </button>
          ))}
        </div>
      </div>
      <label className="check-row">
        <input type="checkbox" checked={picture.saver} onChange={(e) => onChange({ ...picture, saver: e.target.checked })} />
        <span>
          Battery saver
          <span className="muted small block">Fewer bits per frame: less work for the computer and the device, a little softer picture.</span>
        </span>
      </label>
    </div>
  );
}
