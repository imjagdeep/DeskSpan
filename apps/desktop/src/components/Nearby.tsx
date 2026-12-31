// Devices with DeskSpan open on the same network, to connect with one click.
// They show up and leave by themselves while this is on screen.

import { useEffect, useRef, useState } from "react";
import { api, type FoundComputer } from "../lib/api";
import { refreshHub, useHub } from "../lib/hub";
import { useSettings } from "../lib/settings";
import { toastError } from "../lib/store";

const KIND: Record<string, string> = { ipad: "iPad", iphone: "iPhone", android: "Android", computer: "Computer" };

export function Nearby({ computers }: { computers: boolean }) {
  const hub = useHub();
  const settings = useSettings();
  const [found, setFound] = useState<FoundComputer[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [asking, setAsking] = useState<string | null>(null);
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
            setFailed(false);
          }
        } catch (e) {
          console.warn("looking for devices", e);
          if (open) setFailed(true);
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
      await api.inviteScreen(d.name, d.address, settings?.control ?? false);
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
  const list = (found ?? []).filter((d) => (d.kind === "computer") === computers && !connected.has(d.address.replace(/:\d+$/, "")));

  return (
    <div className="nearby" aria-live="polite">
      {list.map((d) => (
        <div key={d.address} className="near-row">
          <div className="near-who">
            <div>{d.name}</div>
            <div className="muted small">{asking === d.address ? `Now choose Connect on ${d.name}` : (KIND[d.kind ?? ""] ?? "Ready")}</div>
          </div>
          <button className="primary" disabled={asking !== null} onClick={() => void connect(d)}>
            {asking === d.address ? "Waiting…" : "Connect"}
          </button>
        </div>
      ))}
      {list.length === 0 && (
        <p className="near-none muted small">
          <span className="pulse" aria-hidden="true" />
          {failed
            ? "Can't look around on this network right now. Trying again…"
            : computers
              ? "Looking for computers. Open DeskSpan on the other one and it appears here."
              : "Or open the DeskSpan app on it and it appears here."}
        </p>
      )}
    </div>
  );
}
