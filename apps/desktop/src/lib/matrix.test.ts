import { describe, expect, it, vi } from "vitest";
import type { Cable, Device, HubStatus, SessionView } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const { cableHint, cableSpeed, latencyTone, logFor, mbit, number, rows, shortLine } = await import("./matrix");

const device = (id: string, last_seen: number): Device => ({ id, name: `Device ${id}`, added: 0, last_seen, control: true, extend: false, main: false, picture: null });
const session = (n: number, device_id: string, since: number): SessionView => ({ session: n, device_id, name: device_id, address: "192.168.1.9", since, screen: null, screen_on: true, via_usb: false, link: "wifi-5", picture: null, stats: null });
const hub = (over: Partial<HubStatus>): HubStatus => ({
  running: true, port: 47800, problem: null, urls: [], pair_url: null, code: null, qr_svg: null, expires_in: 0, sessions: [], requests: [], usb: { setup: "off", error: null, phones: [] }, apple: [], ...over,
});
const cable = (over: Partial<Cable>): Cable => ({ id: "00008103001A2B3C", name: "iPad", data: "usb2", mbps: 480, advice: "", ...over });

describe("device matrix", () => {
  it("puts connected devices first, then the most recent", () => {
    const r = rows(hub({ sessions: [session(2, "c", 50), session(1, "a", 40)] }), [device("a", 1), device("b", 5), device("c", 1), device("d", 9)]);
    expect(r.map((x) => x.id)).toEqual(["a", "c", "d", "b"]);
    expect(r[0].name).toBe("Device a");
    expect(r[2].session).toBeNull();
  });

  it("shows a dash for what isn't measured", () => {
    expect(number(null, "ms")).toBe("—");
    expect(mbit(9240)).toBe("9.2 Mbit/s");
    expect(latencyTone(undefined)).toBe("none");
    expect([5, 30, 90].map(latencyTone)).toEqual(["good", "fair", "poor"]);
  });

  it("names what the cable does and what to do next", () => {
    expect(cableSpeed(cable({}))).toBe("USB 2.0 · 480 Mbit/s");
    expect(cableSpeed(cable({ data: "usb3", mbps: 5000 }))).toBe("USB 3 · 5 Gbit/s");
    expect(cableSpeed(cable({ data: "charge-only", mbps: null }))).toBe("POWER ONLY");
    const apple = [{ serial: "00008103-001A2B3C", name: "iPad", state: "open-app" as const }];
    expect(cableHint(cable({}), hub({ apple }))).toBe("Open the DeskSpan app on it.");
    expect(cableHint(cable({}), hub({ apple, running: false }))).toBe("Turn on sharing to use this cable.");
    expect(cableHint(cable({ id: "x" }), hub({}))).toBeNull();
  });

  it("keeps the log to one device and general trouble", () => {
    const lines = ["t  INFO x: session 1: connection lost", "t  INFO x: session 12: connection lost", "t  WARN x: no sound", "t  INFO x: adb found"];
    const [row] = rows(hub({ sessions: [session(1, "Kitchen iPad", 1)] }), []);
    expect(logFor(lines, row)).toEqual([lines[2], lines[0]]);
    expect(shortLine("2026-12-31T17:26:22.591131Z  WARN deskspan_lib::server: session 1: lost")).toBe("17:26:22 WARN session 1: lost");
    expect(shortLine("2026-12-31T17:26:22.591131Z  INFO deskspan_lib::video: 30 fps")).toBe("17:26:22 30 fps");
  });
});
