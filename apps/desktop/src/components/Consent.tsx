// The questions that need a yes on this computer: a device wants its screen,
// or another computer wants this one as its screen. Over every page; gone by
// itself when the other side gives up.

import { useEffect, useRef, useState } from "react";
import { api, type RequestView } from "../lib/api";
import { refreshHub, useHub, useInvited } from "../lib/hub";
import { road } from "../lib/home";
import { useSettings } from "../lib/settings";
import { UsbIcon, WifiIcon } from "./Icons";

export function Consent() {
  const hub = useHub();
  const invited = useInvited();
  const first = hub?.requests[0];
  if (first) return <Allow key={first.id} r={first} more={(hub?.requests.length ?? 1) - 1} />;
  if (invited)
    return (
      <Question
        key={invited.id}
        title={`Use this computer as a screen for ${invited.host}?`}
        text="Only connect to a computer you know."
        yes="Connect"
        no="Not now"
        onAnswer={(yes) => api.answerInvite(invited.id, yes)}
      />
    );
  return null;
}

function Allow({ r, more }: { r: RequestView; more: number }) {
  const settings = useSettings();
  const [picked, setPicked] = useState<boolean | null>(null);
  // Another computer's DeskSpan wants its mouse and keyboard to work.
  const control = picked ?? (r.computer || (settings?.control ?? false));
  return (
    <Question
      title={`Allow ${r.name} to connect?`}
      text="It will see this computer's screen. Only allow a device you know."
      yes="Allow & Connect"
      no="Deny"
      badge={
        <span className="road">
          {r.link === "usb" ? <UsbIcon size={14} /> : <WifiIcon size={14} />}
          {r.computer ? "Computer" : "Device"} • {road(r.link)}
        </span>
      }
      onAnswer={(yes) => api.answerRequest(r.id, yes, control)}
    >
      <label className="check-row">
        <input type="checkbox" checked={control} onChange={(e) => setPicked(e.target.checked)} />
        <span>Let it control this computer too</span>
      </label>
      {more > 0 && <div className="muted small">{more === 1 ? "1 more device is waiting." : `${more} more devices are waiting.`}</div>}
    </Question>
  );
}

function Question(p: {
  title: string;
  text: string;
  yes: string;
  no: string;
  badge?: React.ReactNode;
  children?: React.ReactNode;
  onAnswer: (yes: boolean) => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  // The box, not a button: a key pressed at the wrong moment must not allow.
  useEffect(() => box.current?.focus(), []);
  const answer = async (yes: boolean) => {
    if (busy) return;
    setBusy(true);
    try {
      await p.onAnswer(yes);
    } catch (e) {
      // It gave up a moment ago: the refresh below takes the question away.
      console.info("question already gone", e);
    }
    await refreshHub();
    setBusy(false);
  };
  return (
    <div className="ask-back">
      <div
        ref={box}
        className="ask"
        role="alertdialog"
        aria-modal="true"
        aria-label={p.title}
        tabIndex={-1}
        onKeyDown={(e) => {
          if (e.key === "Escape") void answer(false);
          if (e.key === "Tab") keepInside(e, box.current);
        }}
      >
        {p.badge}
        <h2>{p.title}</h2>
        <p>{p.text}</p>
        {p.children}
        <div className="ask-buttons">
          <button className="big" disabled={busy} onClick={() => void answer(false)}>
            {p.no}
          </button>
          <button className="big primary" disabled={busy} onClick={() => void answer(true)}>
            {p.yes}
          </button>
        </div>
      </div>
    </div>
  );
}

/** Tab stays in the question while it is open. */
function keepInside(e: React.KeyboardEvent, box: HTMLElement | null) {
  const all = box?.querySelectorAll<HTMLElement>("button:not(:disabled), input");
  if (!box || !all?.length) return;
  const edge = e.shiftKey ? all[0] : all[all.length - 1];
  if (document.activeElement === edge || document.activeElement === box) {
    e.preventDefault();
    (e.shiftKey ? all[all.length - 1] : all[0]).focus();
  }
}
