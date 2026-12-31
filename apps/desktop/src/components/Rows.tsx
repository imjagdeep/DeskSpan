// Settings the way the system shows them: a group of rows, what it is on the
// left and one control on the right.

import type { ReactNode } from "react";

export function Group({ title, note, children }: { title?: string; note?: ReactNode; children: ReactNode }) {
  return (
    <section className="group">
      {title && <h2>{title}</h2>}
      <div className="rows">{children}</div>
      {note && <p className="group-note">{note}</p>}
    </section>
  );
}

function Label({ label, hint }: { label: ReactNode; hint?: ReactNode }) {
  return (
    <span className="grow">
      {label}
      {hint && <span className="row-hint">{hint}</span>}
    </span>
  );
}

export function Row({ label, hint, children }: { label: ReactNode; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="set-row">
      <Label label={label} hint={hint} />
      {children}
    </div>
  );
}

export function SwitchRow({ label, hint, on, onChange }: { label: string; hint?: ReactNode; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className="set-row">
      <Label label={label} hint={hint} />
      <input type="checkbox" checked={on} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

export function Choice<T extends string | number>({ label, value, options, onChange }: {
  label: string;
  value: T;
  options: { id: T; label: string; hint?: string }[];
  onChange: (id: T) => void;
}) {
  return (
    <div className="segmented" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={o.id} title={o.hint} aria-pressed={value === o.id} className={value === o.id ? "active" : ""} onClick={() => onChange(o.id)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}
