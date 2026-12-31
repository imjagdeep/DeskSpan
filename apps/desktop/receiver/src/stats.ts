// "30 fps · 42 ms": how smooth and how far behind the picture is, from the
// browser's own WebRTC statistics. The delay is the part this device can
// measure: half the network round trip, the jitter buffer, and decoding
// (capture and encoding on the computer add a little more).

import type { Telemetry } from "@deskspan/protocol";

export interface Summary {
  fps: number | null;
  /** milliseconds */
  delay: number | null;
}

export type Stat = Record<string, unknown> & { type: string };

const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);

/** `prev` is the last report's video entry, for per-second jitter/decoding figures. */
export function summarize(stats: Iterable<Stat>, prev: Stat | null): { summary: Summary; video: Stat | null } {
  let video: Stat | null = null;
  let rtt: number | null = null;
  for (const s of stats) {
    if (s.type === "inbound-rtp" && s.kind === "video") video = s;
    if (s.type === "candidate-pair" && (s.nominated === true || s.selected === true) && s.state === "succeeded") {
      rtt = num(s.currentRoundTripTime) ?? rtt;
    }
  }
  if (!video) return { summary: { fps: null, delay: null }, video: null };

  // Differences since the last report, so the figure follows what's happening now.
  const delta = (key: string) => {
    const now = num(video?.[key]);
    const before = prev ? num(prev[key]) : 0;
    return now === null || before === null ? null : now - before;
  };
  const emitted = delta("jitterBufferEmittedCount");
  const buffer = delta("jitterBufferDelay");
  const decoded = delta("framesDecoded");
  const decodeTime = delta("totalDecodeTime");

  let delay = 0;
  let known = false;
  if (rtt !== null) {
    delay += (rtt / 2) * 1000;
    known = true;
  }
  if (emitted && buffer !== null && emitted > 0) {
    delay += (buffer / emitted) * 1000;
    known = true;
  }
  if (decoded && decodeTime !== null && decoded > 0) {
    delay += (decodeTime / decoded) * 1000;
    known = true;
  }
  const fps = num(video.framesPerSecond);
  return {
    summary: { fps: fps === null ? null : Math.round(fps), delay: known ? Math.round(delay) : null },
    video,
  };
}

export function label(s: Summary): string {
  const parts: string[] = [];
  if (s.fps !== null) parts.push(`${s.fps} fps`);
  if (s.delay !== null) parts.push(`${s.delay} ms`);
  return parts.join(" · ");
}

/** The figures for the computer's Session Inspector; null before there is video. */
export function telemetry(stats: Iterable<Stat>, prev: Stat | null): Telemetry | null {
  const all = [...stats];
  const { summary, video } = summarize(all, prev);
  if (!video) return null;
  const pair = all.find((s) => s.type === "candidate-pair" && (s.nominated === true || s.selected === true) && s.state === "succeeded");
  const rtt = num(pair?.currentRoundTripTime);
  const codec = all.find((s) => s.type === "codec" && s.id === video.codecId)?.mimeType;
  const [bytes, at, bytesBefore, before] = [num(video.bytesReceived), num(video.timestamp), num(prev?.bytesReceived), num(prev?.timestamp)];
  const kbps = bytes !== null && at !== null && bytesBefore !== null && before !== null && at > before && bytes >= bytesBefore ? Math.round(((bytes - bytesBefore) * 8) / (at - before)) : null;
  return {
    fps: num(video.framesPerSecond),
    rtt_ms: rtt === null ? null : Math.round(rtt * 10000) / 10,
    delay_ms: summary.delay,
    kbps,
    dropped: num(video.framesDropped),
    // Can go below zero when packets arrive twice.
    lost: Math.max(0, num(video.packetsLost) ?? 0),
    width: num(video.frameWidth),
    height: num(video.frameHeight),
    codec: typeof codec === "string" ? codec.replace(/^video\//, "") : null,
    decoder: typeof video.decoderImplementation === "string" ? video.decoderImplementation : null,
  };
}
