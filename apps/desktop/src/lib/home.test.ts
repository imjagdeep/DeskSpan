import { describe, expect, it } from "vitest";
import type { HubStatus, Screen, SessionView } from "./api";
import { edgeTo, health, homeState, PICTURE_WAIT, shownAddress } from "./home";

const hub = (over: Partial<HubStatus>): HubStatus => ({
  running: true, port: 47800, problem: null, urls: [], pair_url: null, code: null, qr_svg: null, expires_in: 0, sessions: [], requests: [],
  usb: { setup: "off", error: null, phones: [] }, apple: [], ...over,
});
const session = (over: Partial<SessionView>): SessionView => ({
  session: 1, device_id: "a", name: "iPad", address: "192.168.1.9", since: 0, screen: null, screen_on: true, via_usb: false, link: "wifi-5", picture: null, stats: null, ...over,
});
const yes = { screen: true, control: true };

const at = (x: number, y: number, over: Partial<Screen> = {}): Screen => ({
  id: `${x},${y}`, name: "iPad", connection: "DeskSpan", x, y, w: 1180, h: 820, main: false, mirror_of: null, deskspan: true, ...over,
});

describe("home", () => {
  it("says which edge leads to the device", () => {
    const main = at(0, 0, { w: 1710, h: 1112, main: true, deskspan: false });
    expect(edgeTo("iPad", [main, at(-1180, 0)])).toBe("left");
    expect(edgeTo("iPad", [main, at(1710, 300)])).toBe("right");
    expect(edgeTo("iPad", [main, at(200, -820)])).toBe("top");
    expect(edgeTo("iPad", [main, at(200, 1112)])).toBe("bottom");
    // Two devices: by name. A copy, or beyond another screen: nothing to say.
    expect(edgeTo("Pixel", [main, at(-1180, 0), at(1710, 0, { name: "Pixel" })])).toBe("right");
    expect(edgeTo("iPad", [main, at(0, 0, { mirror_of: "0,0" })])).toBe(null);
    expect(edgeTo("iPad", [main, at(3000, 0)])).toBe(null);
    expect(edgeTo("iPad", [])).toBe(null);
  });

  it("is in exactly one state", () => {
    const problem = { kind: "port-busy" as const, text: "x" };
    expect(homeState(null)).toBe("loading");
    expect(homeState(hub({ running: false }))).toBe("off");
    expect(homeState(hub({ running: false, problem }))).toBe("problem");
    expect(homeState(hub({}))).toBe("ready");
    expect(homeState(hub({ sessions: [session({})] }))).toBe("connected");
    // An old problem never hides working sharing.
    expect(homeState(hub({ problem }))).toBe("ready");
  });

  it("never waits for a picture without a way out", () => {
    const s = session({});
    expect(health(s, 3, yes)).toMatchObject({ tone: "wait", stuck: false });
    expect(health(s, PICTURE_WAIT, yes)).toMatchObject({ tone: "warn", stuck: true });
    expect(health(session({ screen_on: false }), 0, yes).stuck).toBe(true);
    expect(health(s, 60, { screen: false, control: true }).text).toMatch(/permission/);
  });

  it("says how it's going in plain words", () => {
    expect(health(session({ stats: { rtt_ms: 4 } }), 0, yes)).toEqual({ tone: "good", text: "Smooth", stuck: false });
    expect(health(session({ stats: { rtt_ms: 4, fps: 59.7 } }), 0, yes).text).toBe("Smooth • 60 fps");
    expect(health(session({ stats: { fps: 2 } }), 0, yes).text).toBe("Smooth");
    expect(health(session({ stats: { rtt_ms: 200 } }), 0, yes)).toMatchObject({ tone: "warn", text: "Slow Wi-Fi — try USB" });
    for (const stats of [{ rtt_ms: 200 }, { delay_ms: 400 }, {}]) expect(health(session({ stats }), 0, yes).text).not.toMatch(/\bms\b|rtt/i);
  });

  it("shows the address without the technical parts", () => {
    expect(shownAddress("http://192.168.1.5:47800/")).toBe("192.168.1.5:47800");
  });
});
