// Phones and tablets with the DeskSpan app open, to connect with one click.
// They show up and leave by themselves while this is on screen.

import { useEffect, useRef, useState } from "react";
import { api, errorText, type FoundComputer } from "../lib/api";
import { refreshHub, useHub } from "../lib/hub";
import { toast, toastError, useAppInfo } from "../lib/store";

const KIND: Record<string, string> = { ipad: "iPad", iphone: "iPhone", android: "Android" };

export function Nearby() {
  const hub = useHub();
  const info = useAppInfo();
  const [found, setFound] = useState<FoundComputer[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [control, setControl] = useState(false);
  const busy = useRef(false);

  useEffect(() => {
    let open = true;
    let timer = 0;
    const look = async () => {
      // Not while a device is being asked: it stays in the list.
      if (!busy.current && !document.hidden) {
        try {
          const list = await api.findScreens();
          if (open && !busy.current) {
            setFound(list);
            setError(null);
          }
        } catch (e) {
          if (open) setError(errorText(e));
        }
      }
      if (open) timer = window.setTimeout(() => void look(), 2500);
    };
    void look();
    return () => {
      open = false;
      window.clearTimeout(timer);
    };
  }, []);

  const connect = async (d: FoundComputer) => {
    busy.current = true;
    setAsking(d.address);
    try {
      await api.inviteScreen(d.name, d.address, control);
      toast(`${d.name} is connecting`);
      await refreshHub();
    } catch (e) {
      toastError(e);
    } finally {
      busy.current = false;
      setAsking(null);
    }
  };

  // By address: two iPads can have the same name.
  const connected = new Set(hub?.sessions.map((s) => s.address));
  const list = (found ?? []).filter((d) => !connected.has(d.address.replace(/:\d+$/, "")));
  const settings = info?.platform === "windows" || info?.platform === "macos";

  return (
    <div className="card nearby">
      <div className="card-head">
        <h2>Phones and tablets nearby</h2>
        <span className="muted small">Looking…</span>
      </div>
      {error && <p className="error-text small">{error}</p>}
      {list.map((d) => (
        <div key={d.address} className="list-row">
          <div>
            <div>{d.name}</div>
            <div className="device-meta">{asking === d.address ? `Tap Connect on ${d.name}` : (KIND[d.kind ?? ""] ?? "Ready")}</div>
          </div>
          <div className="actions">
            <button className="primary" disabled={asking !== null} onClick={() => void connect(d)}>
              {asking === d.address ? "Waiting…" : "Connect"}
            </button>
          </div>
        </div>
      ))}
      {list.length > 0 && (
        <label className="check-row">
          <input type="checkbox" checked={control} onChange={(e) => setControl(e.target.checked)} />
          <span>Touch and pen there also control this computer</span>
        </label>
      )}
      {found !== null && list.length === 0 && (
        <p className="muted small">
          Open the DeskSpan app on your phone or tablet, on the same Wi-Fi as this computer. It shows up here by itself.
        </p>
      )}
      <details className="muted small">
        <summary>No Wi-Fi, or it doesn't show up?</summary>
        <p>
          Turn on the phone's hotspot and connect this computer to it, or share this computer's connection and connect the phone to that. Guest
          Wi-Fi often keeps devices apart; a hotspot or a USB cable works there.
        </p>
        {settings && (
          <div className="row">
            <button onClick={() => void api.openLink("wifi").catch(toastError)}>Wi-Fi settings</button>
            <button onClick={() => void api.openLink("hotspot").catch(toastError)}>{info?.platform === "windows" ? "Make a hotspot" : "Internet Sharing"}</button>
          </div>
        )}
      </details>
    </div>
  );
}
