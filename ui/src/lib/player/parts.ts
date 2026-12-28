// The files of motion blur (crates/media/src/motion.rs), without a browser: plain H.264 in parts of about a
// second.
import type { MotionPart } from '../bindings/MotionPart';

/** One frame as the decoder takes it. */
export type Coded = { data: Uint8Array; key: boolean };

/** Where each unit of the stream begins, after its start code. */
function* units(file: Uint8Array): Generator<{ begin: number; type: number; at: number }> {
  for (let i = 0; i + 3 < file.length; i++) {
    if (file[i] === 0 && file[i + 1] === 0 && file[i + 2] === 1) {
      // The start code may have a zero more.
      yield { begin: i > 0 && file[i - 1] === 0 ? i - 1 : i, type: file[i + 3] & 31, at: i + 3 };
      i += 3;
    }
  }
}

const KEY = 5;
const PARAMETERS = 7;
/** Our encoder puts one before each frame. */
const DELIMITER = 9;

export function frames(file: Uint8Array): Coded[] {
  const starts: { begin: number; key: boolean }[] = [];
  for (const { begin, type } of units(file)) {
    if (type === DELIMITER) starts.push({ begin, key: false });
    else if (type === KEY && starts.length) starts.at(-1)!.key = true;
  }
  return starts.map(({ begin, key }, i) => ({ key, data: file.subarray(begin, starts[i + 1]?.begin) }));
}

/** The name of the format for `VideoDecoder`, `null` if this is no such file. */
export function codec(file: Uint8Array): string | null {
  for (const { type, at } of units(file)) {
    if (type === PARAMETERS) return `avc1.${[...file.subarray(at + 1, at + 4)].map((b) => b.toString(16).padStart(2, '0')).join('')}`;
  }
  return null;
}

/** Index of the last of `sorted` that is not after `value`, -1 if all are. */
export function lastBefore<T>(sorted: T[], value: number, of: (item: T) => number): number {
  let [low, high] = [-1, sorted.length];
  while (high - low > 1) {
    const middle = (low + high) >> 1;
    if (of(sorted[middle]) <= value) low = middle;
    else high = middle;
  }
  return low;
}

/** Times are rounded, and so is the clock of a video. */
const NEAR_MS = 0.5;

/** The part at this moment of the clip, -1 if nothing has to be drawn there. */
export function partAt(parts: MotionPart[], ms: number): number {
  const i = lastBefore(parts, ms + NEAR_MS, (p) => p.startMs);
  return i >= 0 && ms + NEAR_MS < parts[i].endMs ? i : -1;
}

/**
 * The frame of a part to show. `before` is the one on the screen while playing: the clock and the screen do not
 * tick together, and without some patience a frame would now and then be shown twice and the next one never.
 */
export function frameAt({ times, endMs }: MotionPart, ms: number, before: number | null): number {
  const i = Math.max(0, lastBefore(times, ms + NEAR_MS, (t) => t));
  if (before === null) return i;
  const into = (ms - times[i]) / ((times[i + 1] ?? endMs) - times[i]);
  // Once it was shown early, it stays.
  if (((i === before && into > 0.7) || (i === before - 1 && into > 0.5)) && i + 1 < times.length) return i + 1;
  if (i === before + 2 && into < 0.3) return i - 1;
  return i;
}

/** Neighbours that are alike become one, for the bar in the timeline. */
export function stretches(parts: MotionPart[], ready: ReadonlySet<string>): { startMs: number; endMs: number; ready: boolean }[] {
  const out: { startMs: number; endMs: number; ready: boolean }[] = [];
  for (const { startMs, endMs, file } of parts) {
    const last = out.at(-1);
    const there = ready.has(file);
    if (last && last.ready === there && startMs - last.endMs < NEAR_MS) last.endMs = endMs;
    else out.push({ startMs, endMs, ready: there });
  }
  return out;
}

/** The part to make next: from the playhead on, then what is left before it. -1 if all are there. */
export function nextPart(parts: MotionPart[], ready: ReadonlySet<string>, ms: number, range: { startMs: number; endMs: number }): number {
  const missing = (p: MotionPart) => !ready.has(p.file) && p.endMs > range.startMs && p.startMs < range.endMs;
  const ahead = parts.findIndex((p) => p.endMs > ms && missing(p));
  return ahead >= 0 ? ahead : parts.findIndex(missing);
}
