import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { card, Flow, LIMIT, type Deps, type Saved, type View } from "./flow";

interface Sock {
  on: Parameters<Deps["open"]>[0];
  sent: Record<string, unknown>[];
  closed: boolean;
}

function setup(o: { token?: string; saved?: Saved; viewer?: boolean; offerFails?: boolean } = {}) {
  const socks: Sock[] = [];
  const views: View[] = [];
  let saved: Saved = o.saved ?? {};
  const flow = new Flow(
    {
      open: (on) => {
        const s: Sock = { on, sent: [], closed: false };
        socks.push(s);
        return { send: (t) => s.sent.push(JSON.parse(t) as Record<string, unknown>), close: () => (s.closed = true) };
      },
      show: (v) => views.push(v),
      offer: () => (o.offerFails ? Promise.reject(new Error("no")) : Promise.resolve("v=0")),
      ice: () => undefined,
      stop: () => undefined,
      control: () => undefined,
      saved: () => saved,
      save: (s) => (saved = s),
      name: () => "iPad",
      screen: () => ({ w: 1, h: 1, dpr: 1 }),
    },
    o.token ?? null,
    o.viewer ?? false,
  );
  const last = () => socks[socks.length - 1];
  const say = (m: object) => last().on.message(JSON.stringify(m));
  const goLive = async () => {
    last().on.open();
    say({ t: "welcome", id: "a", key: "k", host: "Studio Mac", control: true });
    say({ t: "offer", sdp: "x" });
    await vi.advanceTimersByTimeAsync(0);
    flow.firstFrame();
  };
  return { flow, socks, views, last, say, goLive, saved: () => saved };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const FINAL = new Set(["code", "live", "ended"]);

describe("connection flow", () => {
  it("goes from the link to the picture", async () => {
    const t = setup({ token: "aa" });
    t.flow.start();
    t.last().on.open();
    expect(t.last().sent[0]).toMatchObject({ t: "hello", auth: { kind: "token", token: "aa" } });
    t.say({ t: "wait", host: "Studio Mac" });
    expect(card(t.flow.view)).toMatchObject({ title: "Waiting for Studio Mac…", text: "Click Allow on your computer.", busy: true });
    await t.goLive();
    expect(t.flow.view).toEqual({ k: "live", host: "Studio Mac" });
    expect(t.saved()).toMatchObject({ id: "a", key: "k" });
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(t.flow.view.k).toBe("live");
  });

  it("no waiting view lasts for ever when the computer goes silent", async () => {
    const steps: ((t: ReturnType<typeof setup>) => void)[] = [
      () => undefined,
      (t) => t.last().on.open(),
      (t) => (t.last().on.open(), t.say({ t: "wait" })),
      (t) => (t.last().on.open(), t.say({ t: "need-code" })),
    ];
    for (const step of steps) {
      const t = setup({ token: "aa" });
      t.flow.start();
      step(t);
      expect(FINAL.has(t.flow.view.k)).toBe(false);
      await vi.advanceTimersByTimeAsync(LIMIT.allow + LIMIT.connect);
      expect(t.flow.view.k).toBe("ended");
      expect(card(t.flow.view).go).toBe("Try Again");
    }
  });

  it("gives up on a picture that never comes, saying why", async () => {
    const t = setup({ saved: { id: "a", key: "k" } });
    t.flow.start();
    for (let i = 0; i < 2; i++) {
      t.last().on.open();
      t.say({ t: "welcome", id: "a", host: "Studio Mac", control: false });
      t.say({ t: "notice", text: "macOS didn't allow it" });
      await vi.advanceTimersByTimeAsync(LIMIT.offer + 1_000);
    }
    expect(t.flow.view).toMatchObject({ k: "ended", why: "no-picture", text: "macOS didn't allow it" });
  });

  it("comes back by itself, however many tries it takes", async () => {
    const t = setup({ token: "aa" });
    t.flow.start();
    await t.goLive();
    t.last().on.close();
    for (let i = 0; i < 8; i++) {
      expect(card(t.flow.view)).toMatchObject({ title: "Lost connection to Studio Mac", go: "Reconnect", close: "Close" });
      const n = t.socks.length;
      await vi.advanceTimersByTimeAsync(16_000);
      expect(t.socks.length).toBeGreaterThan(n);
      t.last().on.close();
    }
    t.flow.wake();
    expect(t.last().closed).toBe(false);
    t.last().on.open();
    // With its key, not the used link.
    expect(t.last().sent[0]).toMatchObject({ auth: { kind: "device", id: "a", key: "k" } });
    await t.goLive();
    expect(t.flow.view.k).toBe("live");
  });

  it("waits for a new offer when only the picture broke, then starts over", async () => {
    const t = setup({ token: "aa" });
    t.flow.start();
    await t.goLive();
    t.flow.pictureFailed();
    t.say({ t: "offer", sdp: "y" });
    await vi.advanceTimersByTimeAsync(0);
    t.flow.firstFrame();
    expect(t.flow.view.k).toBe("live");
    expect(t.socks.length).toBe(1);
    t.flow.pictureFailed();
    await vi.advanceTimersByTimeAsync(LIMIT.again + 400);
    expect(t.socks.length).toBe(2);
    expect(t.socks[0].closed).toBe(true);
  });

  it("tells a no from nobody there, and asks again", () => {
    const t = setup({ token: "aa" });
    t.flow.start();
    t.last().on.open();
    t.say({ t: "wait", host: "Studio Mac" });
    t.say({ t: "denied" });
    // The goodbye that follows doesn't change the words.
    t.say({ t: "bye", reason: "x" });
    t.last().on.close();
    expect(card(t.flow.view).title).toBe("Not allowed");
    t.flow.retry();
    t.last().on.open();
    expect(t.last().sent[0]).toMatchObject({ auth: { kind: "ask" } });
    t.say({ t: "denied", late: true });
    expect(card(t.flow.view).title).toBe("Nobody answered");
  });

  it("an old link or a forgotten key isn't a dead end", () => {
    const t = setup({ token: "aa", saved: { id: "a", key: "old", name: "Mine" } });
    t.flow.start();
    t.last().on.open();
    t.say({ t: "need-code" });
    t.say({ t: "need-code" });
    expect(t.last().sent.map((m) => (m.auth as { kind: string }).kind)).toEqual(["device", "token", "ask"]);
    expect(t.saved()).toEqual({ name: "Mine" });
  });

  it("lets someone type slowly", async () => {
    const t = setup();
    t.flow.start();
    expect(t.flow.view.k).toBe("code");
    t.flow.submit("111111");
    t.last().on.open();
    t.say({ t: "wrong-code", left: 4 });
    // The computer hangs up after 15 s without a hello.
    t.last().on.close();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(t.flow.view.k).toBe("code");
    t.flow.submit("222222");
    t.last().on.open();
    expect(t.last().sent[0]).toMatchObject({ auth: { kind: "code", code: "222222" } });
  });

  it("ignores what an old connection still says", async () => {
    const t = setup({ token: "aa" });
    t.flow.start();
    await t.goLive();
    const old = t.last();
    t.flow.leave();
    old.on.message(JSON.stringify({ t: "welcome", id: "a", host: "X", control: true }));
    old.on.close();
    expect(card(t.flow.view)).toMatchObject({ title: "Disconnected", go: "Reconnect" });
    await vi.advanceTimersByTimeAsync(100_000);
    expect(t.socks.length).toBe(1);
  });

  it("says so when the browser can't show it", async () => {
    const t = setup({ token: "aa", offerFails: true });
    t.flow.start();
    t.last().on.open();
    t.say({ t: "welcome", id: "a", host: "Studio Mac", control: true });
    t.say({ t: "offer", sdp: "x" });
    await vi.advanceTimersByTimeAsync(0);
    expect(t.flow.view).toMatchObject({ k: "ended", why: "unsupported" });
  });
});
