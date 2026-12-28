// The sound of slow motion, as in crates/effects/src/sound.rs but for each track by itself. Only the slow
// parts are made: everything else is copied, so a long clip takes no longer than a short one.
import type { SlowSound } from '../bindings/SlowSound';
import type { TimeMap } from '../effects/time';

const PER_MS = 48;
/** Half of a piece, 10 ms. */
const HALF = 480;
/** How far a piece may be moved to fit the one before, 5 ms. */
const PLAY = 240;
/** Of a mute, 20 ms. */
const FADE = 960;

/** `channels` at 48 kHz, as long as the finished video. */
export function retime(channels: Float32Array[], time: TimeMap, how: SlowSound): Float32Array<ArrayBuffer>[] {
  const length = channels[0]?.length ?? 0;
  const place = (u: number) => Math.round(time.toOutput(u) * PER_MS);
  const out = channels.map(() => new Float32Array(place(length / PER_MS)));
  let from = 0;
  const copy = (until: number) => {
    const to = place(from / PER_MS);
    // Rounding can leave one sample too many.
    const end = Math.min(until, length, from + out[0].length - to);
    channels.forEach((c, i) => end > from && out[i].set(c.subarray(from, end), to));
  };
  for (const [start, end] of time.parts) {
    if (start * PER_MS >= length) break;
    copy(start * PER_MS);
    from = end * PER_MS;
    const [a, b] = [place(start), Math.min(place(end), out[0].length)];
    if (how === 'keepPitch') keepPitch(channels, out, time, a, b);
    else slowed(channels, out, time, a, b);
    if (how === 'mute') mute(out, a, b);
  }
  if (from < length) copy(length);
  return out;
}

/** Played slower, so the pitch falls. */
function slowed(channels: Float32Array[], out: Float32Array[], time: TimeMap, a: number, b: number) {
  // Straight lines between places 1 ms apart.
  for (let block = a; block < b; block += PER_MS) {
    const first = time.toSource(block / PER_MS) * PER_MS;
    const step = (time.toSource(block / PER_MS + 1) * PER_MS - first) / PER_MS;
    const stop = Math.min(block + PER_MS, b);
    channels.forEach((c, n) => {
      for (let i = block; i < stop; i++) {
        const at = first + (i - block) * step;
        const whole = Math.floor(at);
        const x = at - whole;
        const [p, q, r, s] = [c[whole - 1] ?? 0, c[whole] ?? 0, c[whole + 1] ?? 0, c[whole + 2] ?? 0];
        out[n][i] = q + 0.5 * x * (r - p + x * (2 * p - 5 * q + 4 * r - s + x * (3 * (q - r) + s - p)));
      }
    });
  }
}

/** Short pieces at normal speed, each placed where it continues the one before best. */
function keepPitch(channels: Float32Array[], out: Float32Array[], time: TimeMap, a: number, b: number) {
  const mono = (i: number) => channels.reduce((sum, c) => sum + (c[i] ?? 0), 0);
  const wanted = (at: number) => Math.round(time.toSource(at / PER_MS) * PER_MS);
  // The piece that plays before `a` is the recording itself, and the last one leads back into it.
  let before = wanted(a) - HALF;
  for (let at = a; at < b; at += HALF) {
    const next = before + HALF;
    const last = at + HALF >= b;
    const start = last ? wanted(b) - (b - at) : fitting(mono, next, wanted(at + HALF) - HALF);
    const stop = Math.min(at + HALF, b);
    channels.forEach((c, n) => {
      for (let i = at; i < stop; i++) {
        const fade = Math.sin((Math.PI / 2) * ((i - at + 0.5) / (stop - at))) ** 2;
        out[n][i] = (c[next + i - at] ?? 0) * (1 - fade) + (c[start + i - at] ?? 0) * fade;
      }
    });
    before = start;
  }
}

/** The start near `wanted` that sounds most like going on from `next`. */
function fitting(mono: (i: number) => number, next: number, wanted: number): number {
  const ours = Array.from({ length: HALF / 2 }, (_, i) => mono(next + 2 * i));
  const near = Array.from({ length: 2 * PLAY + HALF + 1 }, (_, i) => mono(wanted - PLAY + i));
  const power = ours.reduce((sum, v) => sum + v * v, 1e-6);
  const score = (by: number) => {
    let [both, theirs] = [0, 1e-6];
    for (let i = 0; i < ours.length; i++) {
      const v = near[by + PLAY + 2 * i];
      both += ours[i] * v;
      theirs += v * v;
    }
    return both / Math.sqrt(theirs * power) - (0.05 * Math.abs(by)) / PLAY;
  };
  const best = (from: number, to: number, step: number) => {
    let [top, found] = [-Infinity, 0];
    for (let by = Math.max(from, -PLAY); by <= Math.min(to, PLAY); by += step) {
      const s = score(by);
      if (s > top) [top, found] = [s, by];
    }
    return found;
  };
  const rough = best(-PLAY, PLAY, 6);
  return wanted + best(rough - 5, rough + 5, 1);
}

function mute(out: Float32Array[], a: number, b: number) {
  for (const c of out) {
    for (let i = a; i < b; i++) c[i] *= Math.max(0, 1 - (i - a) / FADE, 1 - (b - 1 - i) / FADE);
  }
}
