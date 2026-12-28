// Slow motion: which moment of the finished video shows which moment of the recording, as in
// crates/effects/src/time.rs. The player stays in the time of the recording and only runs slower there.
// Times are ms from the start of the file.
import type { Slow } from '../bindings/Slow';
import { smooth } from './formulas';

/** Speed of the recording at `u`, 1 being normal. */
export function speed(slow: Slow, kills: number[], u: number): number {
  const least = slow.speed / 100;
  let result = 1;
  for (const q of kills) {
    const away = Math.max(q - slow.beforeMs - u, u - q - slow.holdMs);
    if (away <= 0) return least;
    if (away < slow.easeMs) result = Math.min(result, least + (1 - least) * smooth(away / slow.easeMs));
  }
  return result;
}

export class TimeMap {
  /** Finished time at each ms of the recording. */
  readonly #out: Float64Array;
  /** Where it runs slower, in the time of the recording. Whole ms, in order, and apart from each other. */
  readonly parts: [from: number, to: number][] = [];

  constructor(slow: Slow, kills: number[], lengthMs: number) {
    const length = Math.ceil(lengthMs);
    for (const q of kills.toSorted((a, b) => a - b)) {
      const from = Math.max(0, Math.floor(q - slow.beforeMs - slow.easeMs));
      const to = Math.min(length, Math.ceil(q + slow.holdMs + slow.easeMs));
      const last = this.parts.at(-1);
      if (last && from <= last[1]) last[1] = Math.max(last[1], to);
      else if (from < to) this.parts.push([from, to]);
    }
    this.#out = new Float64Array(length + 1);
    let part = 0;
    for (let u = 0; u < length; u++) {
      while (part < this.parts.length && u >= this.parts[part][1]) part++;
      const slowed = part < this.parts.length && u >= this.parts[part][0];
      // The speed in the middle of a ms stands for all of it.
      this.#out[u + 1] = this.#out[u] + (slowed ? 1 / speed(slow, kills, u + 0.5) : 1);
    }
  }

  toOutput(u: number): number {
    const last = this.#out.length - 1;
    if (u <= 0) return u;
    if (u >= last) return this.#out[last] + u - last;
    const i = Math.floor(u);
    return this.#out[i] + (this.#out[i + 1] - this.#out[i]) * (u - i);
  }

  toSource(t: number): number {
    const last = this.#out.length - 1;
    if (t <= 0) return t;
    if (t >= this.#out[last]) return last + t - this.#out[last];
    let [low, high] = [0, last];
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if (this.#out[middle] <= t) low = middle;
      else high = middle;
    }
    return low + (t - this.#out[low]) / (this.#out[high] - this.#out[low]);
  }

  /** The average speed over the next `ms` of the finished video. */
  speedFrom(u: number, ms: number): number {
    return (this.toSource(this.toOutput(u) + ms) - u) / ms;
  }
}

/** `null` if nothing runs slower. `slow` is `effective`, `kills` from `starts`. */
export function timeMap(slow: Slow, kills: number[], lengthMs: number): TimeMap | null {
  if (!slow.on || slow.speed >= 100) return null;
  const map = new TimeMap(slow, kills, lengthMs);
  return map.parts.length ? map : null;
}
