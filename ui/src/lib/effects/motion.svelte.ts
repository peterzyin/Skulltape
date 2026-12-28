// Motion blur in the player: asks the backend for the parts of the open clip one after another, from the
// playhead on, and knows which are there. lib/player/strip.ts draws them.
import * as api from '../api';
import type { App } from '../app.svelte';
import type { Effects } from '../bindings/Effects';
import type { MotionPart } from '../bindings/MotionPart';
import type { Span } from '../bindings/Span';
import { nextPart, partAt } from '../player/parts';
import { DEFAULTS } from './table';

type MotionState = 'idle' | 'working' | 'game' | 'failed';

/** While a value is dragged, nothing is made. */
const REST_MS = 250;
/** CS2 is asked for again this often. */
const GAME_MS = 5000;

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export class Motion {
  #app: App;
  /** Everything that decides how the parts look, as JSON, or empty if there is nothing to make. */
  #wish = $derived.by(() => {
    const { clip, playback, extending } = this.#app;
    const e = this.#app.look.saved;
    if (!clip || !playback || extending || !e) return '';
    const blur = e.blur.on && e.blur.amount > 0;
    const slow = e.slow.on && e.slow.smooth && e.slow.speed < 100 && clip.kills.length > 0;
    if (!blur && !slow) return '';
    // The player draws the rest itself, so a change there leaves the parts alone.
    const effects: Effects = { ...DEFAULTS, timing: e.timing, blur: e.blur, slow: e.slow };
    return JSON.stringify({ id: clip.id, effects, trim: clip.trim, startedAt: clip.startedAt, durationMs: clip.durationMs });
  });

  /** Of the open clip, in order. */
  parts = $state.raw<MotionPart[]>([]);
  ready = $state.raw<ReadonlySet<string>>(new Set());
  state = $state<MotionState>('idle');
  /** 0 to 1, inside the trim. */
  done = $derived.by(() => {
    const { startMs, endMs } = this.#app.range;
    const inside = this.parts.filter((p) => p.endMs > startMs && p.startMs < endMs);
    return inside.length ? inside.filter((p) => this.ready.has(p.file)).length / inside.length : 1;
  });

  #clipId = '';
  /** Goes up with each wish, which ends the work for the one before. */
  #turn = 0;
  /** The part being made. */
  #at = -1;

  constructor(app: App) {
    this.#app = app;
  }

  /** Once, inside an effect root. */
  start() {
    void api.onMotionPart((file) => this.#made(file));
    $effect(() => {
      const wish = this.#wish;
      const turn = ++this.#turn;
      const id = wish ? (JSON.parse(wish) as { id: string }).id : '';
      // The parts of the same clip stay until the new ones are known.
      if (id !== this.#clipId) this.parts = [];
      this.#clipId = id;
      this.state = 'idle';
      if (this.#at >= 0) this.#stop();
      if (!wish) return;
      const timer = setTimeout(() => void this.#work(wish, turn), REST_MS);
      return () => clearTimeout(timer);
    });
  }

  #stop() {
    this.#at = -1;
    api.stopMotion().catch(() => {});
  }

  #made(file: string) {
    const i = this.parts.findIndex((p) => p.file === file);
    if (i < 0) return;
    this.ready = new Set(this.ready).add(file);
    if (this.#at >= 0) this.#at = i + 1;
  }

  async #work(wish: string, turn: number) {
    const { id, effects, trim } = JSON.parse(wish) as { id: string; effects: Effects; trim: Span | null };
    const current = () => turn === this.#turn;
    const read = async () => {
      const parts = await api.motionParts({ id, effects, trim });
      if (!current()) return;
      this.ready = new Set(parts.filter((p) => p.ready).map((p) => p.file));
      this.parts = parts;
    };
    try {
      await read();
      let before = '';
      while (current()) {
        const next = nextPart(this.parts, this.ready, this.#app.timeMs, this.#app.range);
        if (next < 0) break;
        const from = this.parts[next].file;
        if (from === before) {
          // It should be there. The message may only be late, or somebody emptied the folder.
          await wait(200);
          await read();
          if (current() && !this.ready.has(from)) throw 'the motion blur could not be saved. Is the disk full?';
          before = '';
          continue;
        }
        this.state = 'working';
        this.#at = next;
        try {
          const end = await api.renderMotion({ id, effects, trim, from });
          if (!current()) return;
          before = from;
          if (end === 'game') {
            before = '';
            this.state = 'game';
            await wait(GAME_MS);
          }
        } catch (e) {
          // By a jump, or by an export, which the next call waits for.
          if (e !== 'cancelled') throw e;
          await wait(50);
        }
      }
      if (current()) this.state = 'idle';
    } catch (e) {
      if (!current()) return;
      this.state = 'failed';
      this.#app.fail(e);
    } finally {
      if (current()) this.#at = -1;
    }
  }

  /** After a jump: what is looked at comes first. */
  aim() {
    if (this.state !== 'working' || this.#at < 0) return;
    const here = partAt(this.parts, this.#app.timeMs);
    if (here < 0 || this.ready.has(this.parts[here].file)) return;
    // It gets there soon by itself.
    if (this.#at <= here && here - this.#at <= 2) return;
    this.#stop();
  }
}
