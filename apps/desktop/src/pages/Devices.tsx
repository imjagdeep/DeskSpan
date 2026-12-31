// Devices the user has allowed, one group each: how it is used, its picture,
// control, rename, remove.

import { useCallback, useEffect, useState } from "react";
import { Empty, PageHeader } from "../components/Common";
import { DevicesIcon } from "../components/Icons";
import { Choice, Row, SwitchRow } from "../components/Rows";
import { api, type Device } from "../lib/api";
import { since, useHub } from "../lib/hub";
import { PRESETS, describe, presetOf } from "../lib/picture";
import { toast, toastError, useAppInfo } from "../lib/store";

export function Devices() {
  const hub = useHub();
  const info = useAppInfo();
  // Making a device's display the main screen works on macOS for now.
  const canMain = info?.platform === "macos";
  const [list, setList] = useState<Device[] | null>(null);
  const load = useCallback(() => api.devices().then(setList).catch(toastError), []);
  // The hub changes when a device is added, connects or is removed.
  useEffect(() => void load(), [load, hub]);

  const online = new Set(hub?.sessions.map((s) => s.device_id) ?? []);

  const [editing, setEditing] = useState<{ id: string; name: string } | null>(null);
  const rename = async () => {
    if (!editing) return;
    try {
      await api.renameDevice(editing.id, editing.name);
      setEditing(null);
      await load();
    } catch (e) {
      toastError(e);
    }
  };

  const remove = async (d: Device) => {
    try {
      await api.removeDevice(d.id);
      toast(`${d.name} removed. It needs a new code to connect again.`);
      await load();
    } catch (e) {
      toastError(e);
    }
  };

  const setExtend = async (d: Device, extend: boolean) => {
    try {
      await api.setExtend(d.id, extend);
      await load();
      if (online.has(d.id)) toast(`${d.name} switches to ${extend ? "extend" : "mirror"} the next time it connects.`);
    } catch (e) {
      toastError(e);
    }
  };

  const setMain = async (d: Device, on: boolean) => {
    try {
      await api.setMainDisplay(d.id, on);
      await load();
      if (online.has(d.id)) toast(`${d.name} ${on ? "becomes" : "stops being"} the main display the next time it connects.`);
    } catch (e) {
      toastError(e);
    }
  };

  const setPicture = async (d: Device, id: string) => {
    const preset = PRESETS.find((p) => p.id === id);
    if (!preset) return;
    try {
      await api.setPicture(d.id, preset.picture);
      await load();
      if (online.has(d.id)) toast(`${d.name} gets the new picture the next time it connects.`);
    } catch (e) {
      toastError(e);
    }
  };

  const setControl = async (d: Device, on: boolean) => {
    try {
      await api.setControl(d.id, on);
      await load();
    } catch (e) {
      toastError(e);
    }
  };

  return (
    <div className="page">
      <PageHeader title="My devices" />
      {list === null ? null : list.length === 0 ? (
        <Empty Icon={DevicesIcon} title="No devices yet" text="Devices you allow show up here." />
      ) : (
        list.map((d) => (
          // Several: only the connected ones start open.
          <details key={d.id} className="group device" open={list.length === 1 || online.has(d.id)}>
            <summary>
              <span className="device-icon">
                <DevicesIcon size={20} />
              </span>
              <span className="grow">
                <span className="device-name">{d.name}</span>
                <span className={online.has(d.id) ? "row-hint online" : "row-hint"}>
                  {online.has(d.id) ? "Connected" : `Last seen ${since(d.last_seen)}`}
                </span>
              </span>
            </summary>
            <div className="rows">
              <Row label="Use as" hint={d.extend ? "Its own extra display: drag windows onto it" : "Shows the same picture as the main screen"}>
                <Choice
                  label={`${d.name}: use as`}
                  value={d.extend ? "extend" : "mirror"}
                  options={[
                    { id: "extend", label: "Extend" },
                    { id: "mirror", label: "Mirror" },
                  ]}
                  onChange={(v) => void setExtend(d, v === "extend")}
                />
              </Row>
              {canMain && d.extend && (
                <SwitchRow
                  label="Main display"
                  hint="The menu bar and new windows go there. For a Mac with no monitor."
                  on={d.main}
                  onChange={(on) => void setMain(d, on)}
                />
              )}
              <Row label="Picture" hint={d.picture ? describe(d.picture) : undefined}>
                <select aria-label={`${d.name}: picture`} value={presetOf(d.picture)} onChange={(e) => void setPicture(d, e.target.value)}>
                  {presetOf(d.picture) === "custom" && d.picture && <option value="custom">{describe(d.picture)}</option>}
                  {PRESETS.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.label}
                    </option>
                  ))}
                </select>
              </Row>
              <SwitchRow label="Touch & pen control" hint="It may move the pointer and type on this computer" on={d.control} onChange={(on) => void setControl(d, on)} />
              {editing?.id === d.id ? (
                <form
                  className="set-row"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void rename();
                  }}
                >
                  <input
                    autoFocus
                    className="grow"
                    aria-label="Name for this device"
                    maxLength={60}
                    value={editing.name}
                    onChange={(e) => setEditing({ id: d.id, name: e.target.value })}
                    onKeyDown={(e) => e.key === "Escape" && setEditing(null)}
                  />
                  <button type="button" onClick={() => setEditing(null)}>
                    Cancel
                  </button>
                  <button type="submit" className="primary">
                    Save
                  </button>
                </form>
              ) : (
                <div className="set-row row-buttons">
                  <button className="remove" onClick={() => void remove(d)}>
                    Remove
                  </button>
                  <button onClick={() => setEditing({ id: d.id, name: d.name })}>Rename…</button>
                </div>
              )}
            </div>
          </details>
        ))
      )}
    </div>
  );
}
