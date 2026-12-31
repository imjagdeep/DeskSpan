// Device Matrix: every paired device, how it's connected and how the picture
// is doing, with the Session Inspector for the selected one beside it.

import { useCallback, useEffect, useState } from "react";
import { Empty, PageHeader } from "../components/Common";
import { Nearby } from "../components/Nearby";
import { DevicesIcon } from "../components/Icons";
import type { Page } from "../components/Sidebar";
import { api, type CableReport, type Device, type HubStatus } from "../lib/api";
import { refreshHub, since, useHub } from "../lib/hub";
import { cableHint, cableSpeed, latencyTone, linkOf, logFor, mbit, number, rows, select, shortLine, useSelected, type Row } from "../lib/matrix";
import { toastError } from "../lib/store";

/** Ask again every `ms` while the page is open; the last good answer stays. */
function usePolled<T>(ask: () => Promise<T>, ms: number): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let open = true;
    let failed = false;
    const run = () =>
      ask()
        .then((v) => {
          failed = false;
          if (open) setValue(v);
        })
        .catch((e) => {
          // Once, not every few seconds.
          if (open && !failed) toastError(e);
          failed = true;
        });
    void run();
    const t = window.setInterval(run, ms);
    return () => {
      open = false;
      window.clearInterval(t);
    };
  }, [ask, ms]);
  return value;
}

export function Matrix({ onNavigate }: { onNavigate: (p: Page) => void }) {
  const hub = useHub();
  const selected = useSelected();
  const [devices, setDevices] = useState<Device[] | null>(null);
  const cable = usePolled(api.cableReport, 3000);
  const log = usePolled(api.recentLog, 2000);
  const watching = (hub?.sessions.length ?? 0) > 0;

  // A device was added, connected, renamed or removed.
  const who = hub?.sessions.map((s) => s.session).join() ?? "";
  useEffect(() => void api.devices().then(setDevices).catch(toastError), [who]);
  // The figures move every second while a screen is connected.
  useEffect(() => {
    if (!watching) return;
    const t = window.setInterval(() => void refreshHub(), 1000);
    return () => window.clearInterval(t);
  }, [watching]);

  const act = useCallback((f: () => Promise<void>) => void f().then(refreshHub).catch(toastError), []);

  if (!hub || !devices) return <div className="page muted">…</div>;
  const list = rows(hub, devices);
  const current = list.find((r) => r.id === selected) ?? list[0] ?? null;

  return (
    <div className="page matrix-page">
      <PageHeader title="Device Matrix">
        {hub.requests.length > 0 && (
          <button className="primary" onClick={() => onNavigate("share")}>
            {hub.requests.length === 1 ? `${hub.requests[0].name} wants to connect` : `${hub.requests.length} devices want to connect`}
          </button>
        )}
        {hub.running ? (
          <button onClick={() => onNavigate("share")}>Add a device</button>
        ) : (
          <button className="primary" onClick={() => act(api.startSharing)}>
            Start sharing
          </button>
        )}
      </PageHeader>

      <div className="matrix-grid">
        <div>
          <Nearby />
          {list.length === 0 ? (
            <Empty Icon={DevicesIcon} title="No devices yet" text="Devices you connect are listed here." />
          ) : (
            <div className="matrix" role="listbox" aria-label="Devices">
              {list.map((r) => (
                <DeviceRow key={r.id} r={r} chosen={r.id === current?.id} act={act} />
              ))}
            </div>
          )}
          <Cables report={cable} hub={hub} />
        </div>
        <Inspector r={current} log={log ?? []} onSettings={() => onNavigate("devices")} />
      </div>
    </div>
  );
}

function DeviceRow({ r, chosen, act }: { r: Row; chosen: boolean; act: (f: () => Promise<void>) => void }) {
  const s = r.session;
  const extend = s?.screen_on ? s.picture?.extend : undefined;
  const link = s && linkOf(s.link);
  return (
    <div
      className={chosen ? "matrix-row chosen" : "matrix-row"}
      role="option"
      aria-selected={chosen}
      tabIndex={0}
      onClick={() => select(r.id)}
      onKeyDown={(e) => {
        if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
          e.preventDefault();
          select(r.id);
        }
      }}
    >
      <span className={s ? "dot on" : "dot"} />
      <div className="matrix-who">
        <div className="matrix-name">{r.name}</div>
        <div className="device-meta">{s ? (s.screen_on ? (extend ? "Extending" : "Mirroring") : "Connected, no picture") : r.device ? `Last here ${since(r.device.last_seen)}` : "Offline"}</div>
      </div>
      {link && (
        <span className={s.link === "usb" ? "tag tag-usb" : "tag"} title={link.title}>
          {link.badge}
        </span>
      )}
      {s?.screen_on && (
        <span className={`latency ${latencyTone(s.stats?.rtt_ms)}`} title="Network round trip">
          {number(s.stats?.rtt_ms, "ms", 1)}
        </span>
      )}
      {s && (
        <div className="matrix-actions" onClick={(e) => e.stopPropagation()}>
          <button className={extend === false ? "small-btn on" : "small-btn"} aria-pressed={extend === false} onClick={() => act(() => api.showOn(s.session, false))}>
            Mirror
          </button>
          <button className={extend === true ? "small-btn on" : "small-btn"} aria-pressed={extend === true} onClick={() => act(() => api.showOn(s.session, true))}>
            Extend
          </button>
          <button className="small-btn" onClick={() => act(() => api.disconnect(s.session))}>
            Disconnect
          </button>
        </div>
      )}
    </div>
  );
}

function Cables({ report, hub }: { report: CableReport | null; hub: HubStatus }) {
  if (!report) return null;
  return (
    <div className="card">
      <h2>USB ports</h2>
      {report.cables.length === 0 ? (
        <p className="muted small">
          No phone or tablet on a cable.
          {!report.sees_charge_only && " This computer can't tell a cable that only carries power from an empty port: if a plugged-in device isn't listed, try another cable."}
        </p>
      ) : (
        report.cables.map((c) => {
          const hint = cableHint(c, hub);
          return (
            <div key={c.id} className="cable">
              <div className="cable-head">
                <span>{c.name}</span>
                <span className={c.data === "charge-only" ? "tag tag-warn" : "tag"}>{cableSpeed(c)}</span>
              </div>
              <div className="muted small">{c.advice}</div>
              {hint && <div className="small">{hint}</div>}
            </div>
          );
        })
      )}
    </div>
  );
}

function Inspector({ r, log, onSettings }: { r: Row | null; log: string[]; onSettings: () => void }) {
  const s = r?.session ?? null;
  const t = s?.stats ?? null;
  const lines = logFor(log, r);
  const facts: [string, string][] = [
    ["Resolution", t?.width && t.height ? `${t.width}×${t.height}` : "—"],
    ["Codec", t?.codec ?? "—"],
    ["Encoder", s?.picture?.encoder ?? "—"],
    ["Decoder", t?.decoder ?? "—"],
    ["Frame rate", number(t?.fps, "fps")],
    ["Bitrate", s?.picture ? `${mbit(t?.kbps)} of ${mbit(s.picture.target_kbps)}` : "—"],
    ["Round trip", number(t?.rtt_ms, "ms", 1)],
    ["Delay on the device", number(t?.delay_ms, "ms")],
    ["Frames dropped", t?.dropped?.toString() ?? "—"],
    ["Packets lost", t?.lost?.toString() ?? "—"],
  ];
  return (
    <aside className="card inspector" aria-label="Session Inspector">
      <div className="card-head">
        <h2>Session Inspector</h2>
        {r?.device && (
          <button className="link small" onClick={onSettings}>
            Device settings
          </button>
        )}
      </div>
      <div className="muted small">{!r ? "Connect a device to see its figures here." : s ? `${r.name} · ${s.address} · since ${since(s.since)}` : `${r.name} isn't connected.`}</div>
      {s && (
        <dl className="facts">
          {facts.map(([k, v]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
      )}
      <h3>Log (UTC, newest first)</h3>
      <pre className="log selectable" tabIndex={0}>
        {lines.length === 0 ? "Nothing yet." : lines.map(shortLine).join("\n")}
      </pre>
    </aside>
  );
}
