import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { useEffect, useState } from "react";
import { PageHeader } from "../components/Common";
import { DeskLabTools } from "../components/DeskLab";
import { Choice, Group, Row, SwitchRow } from "../components/Rows";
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

      {s && <PictureGroup picture={s.picture ?? DEFAULT_PICTURE} onChange={(picture) => void save({ picture })} />}

      {s && (
        <Group title="Sound">
          <SwitchRow
            label="Play this computer's sound on the device"
            hint="Tap the sound button there to mute it"
            on={s.sound}
            onChange={(sound) => void save({ sound })}
          />
        </Group>
      )}

      {s && (
        <Group
          title="Start-up"
          note={
            info?.platform === "macos" && (
              <>
                For a Mac with no monitor: turn on both, turn on automatic login in System Settings › Users &amp; Groups, and set the device to
                Extend and Main display under My devices.
              </>
            )
          }
        >
          <SwitchRow
            label="Share when DeskSpan opens"
            hint="Your devices find this computer by themselves. A new one still needs your yes."
            on={s.start_on_launch}
            onChange={(start_on_launch) => void save({ start_on_launch })}
          />
          {startup !== null && (
            <SwitchRow
              label="Open when the computer starts"
              hint={`Waits quietly in the ${windows ? "tray" : "menu bar"}`}
              on={startup}
              onChange={(on) => void setStartWith(on)}
            />
          )}
        </Group>
      )}

      {s && (
        <Group title="Network">
          <SwitchRow
            label="Allow connections over VPNs and other networks"
            hint="Off: only your home or office network and cables. On: Tailscale and similar too."
            on={s.listen_everywhere}
            onChange={(listen_everywhere) => void save({ listen_everywhere })}
          />
          <Row label="Port" hint={`Change it only if another app already uses ${s.port}`}>
            <input
              className="port"
              inputMode="numeric"
              aria-label="Port"
              value={port}
              onChange={(e) => setPort(e.target.value.replace(/\D/g, "").slice(0, 5))}
              onBlur={savePort}
              onKeyDown={(e) => e.key === "Enter" && savePort()}
            />
          </Row>
          <Row label="Connection details" hint="Speed, picture size and the log, for when something isn't right">
            <button onClick={onDetails}>Show…</button>
          </Row>
        </Group>
      )}

      <Group title="Appearance">
        <Row label="Theme">
          <Choice
            label="Theme"
            value={theme}
            options={[
              { id: "system", label: "Automatic" },
              { id: "light", label: "Light" },
              { id: "dark", label: "Dark" },
            ]}
            onChange={(t: Theme) => setTheme(t)}
          />
        </Row>
      </Group>

      <Group title="About">
        <div className="set-row about-row">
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
        <SwitchRow
          label="Download updates automatically"
          hint="Looks on GitHub once a day and asks before restarting"
          on={auto}
          onChange={setAutoUpdate}
        />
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
      </Group>
    </div>
  );
}

/** The default picture: size, frame rate and the battery saver. */
function PictureGroup({ picture, onChange }: { picture: Picture; onChange: (p: Picture) => void }) {
  const sizes: { id: PictureSize; label: string; hint: string }[] = [
    { id: "full", label: "Full", hint: "Up to 4K: sharpest text, most work for both devices" },
    { id: "balanced", label: "Balanced", hint: "Up to 2560 wide: sharp on most screens" },
    { id: "light", label: "Light", hint: "Up to 1600 wide: easiest on Wi-Fi and batteries" },
  ];
  return (
    <Group title="Picture" note="Used from the next connection, for devices without their own choice under My devices.">
      <Row label="Size" hint={sizes.find((z) => z.id === picture.size)?.hint}>
        <Choice label="Picture size" value={picture.size} options={sizes} onChange={(size) => onChange({ ...picture, size })} />
      </Row>
      <Row label="Frame rate" hint="A ceiling: big screens may manage fewer">
        <Choice
          label="Frame rate"
          value={picture.fps}
          options={[30, 60, 120].map((f) => ({ id: f, label: `${f} fps` }))}
          onChange={(fps) => onChange({ ...picture, fps })}
        />
      </Row>
      <SwitchRow
        label="Battery saver"
        hint="Less work for both devices, a little softer picture"
        on={picture.saver}
        onChange={(saver) => onChange({ ...picture, saver })}
      />
    </Group>
  );
}
