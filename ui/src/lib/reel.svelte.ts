// Montages, and the one that is open: its clips in the timeline, their order, undo and saving. Which file plays
// is decided in app.svelte.ts.
import * as api from './api';
import type { App } from './app.svelte';
import type { Clip } from './bindings/Clip';
import type { Montage } from './bindings/Montage';
import type { MontagePart } from './bindings/MontagePart';
import type { Track } from './bindings/Track';
import type { TrackMix } from './bindings/TrackMix';
import { History } from './effects/history';
import { killTimes, moveEnd } from './library';
import { blocksOf, freeName, moved, SHORTEST_MS, splitAt, totalMs, withClips, type Block } from './montage';
import type { PlayerState } from './player/player';
import { readTrack } from './player/tracks';

type Sound = Pick<PlayerState, 'tracks' | 'missing'>;

const SAVE_MS = 400;
/** The library takes no more. */
const MOST_CLIPS = 100;

export class Reel {
  #app: App;
  #all = $state.raw<Montage[]>([]);
  /** Newest first. Those that have nothing to show are left out. */
  all = $derived.by(() => this.#all.filter((m) => m.id !== this.#app.deleted?.montage?.id && this.blocksOf(m).length > 0));

  openId = $state<string | null>(null);
  montage = $derived.by(() => this.all.find((m) => m.id === this.openId) ?? null);
  blocks = $derived.by(() => (this.montage ? this.blocksOf(this.montage) : []));
  totalMs = $derived(totalMs(this.blocks));
  /** What the width of the timeline stands for. Beside a single clip there is room for the next one. */
  widthMs = $derived.by(() => (this.blocks.length === 1 && !this.#app.fullscreen ? this.totalMs * 2 : this.totalMs));

  /** The clip under the playhead: the one that plays, and that the sidebar changes. */
  partId = $state<number | null>(null);
  /** Where the playhead goes, while the file for it is still loading. */
  heading = $state.raw<{ id: number; ms: number } | null>(null);
  /** The clip the playhead stands on, also while it is still loading. */
  index = $derived.by(() => this.blocks.findIndex((b) => b.part.id === (this.heading?.id ?? this.partId)));
  block = $derived.by(() => this.blocks.find((b) => b.part.id === this.partId) ?? null);
  next = $derived.by((): Block | undefined => this.blocks[this.blocks.findIndex((b) => b.part.id === this.partId) + 1]);
  /** The clip under the playhead as it is in this montage. */
  clip = $derived.by((): Clip | null => {
    if (!this.block) return null;
    const { trim, mix, effects } = this.block.part;
    return { ...this.block.clip, trim, mix, effects };
  });

  /** The playhead, in the time of the montage. */
  now = $derived.by(() => {
    const block = this.heading ? this.blocks.find((b) => b.part.id === this.heading!.id) : this.block;
    const ms = this.heading?.ms ?? this.#app.timeMs;
    return block ? block.at + Math.max(0, Math.min(block.ms, ms - block.span.startMs)) : 0;
  });
  /** Those that can be seen, in the time of the montage. */
  kills = $derived.by(() =>
    this.blocks.flatMap(({ clip, span, at }) =>
      killTimes(clip, clip.startedAt).flatMap((ms, i) => (ms >= span.startMs && ms <= span.endMs ? [{ time: at + ms - span.startMs, kill: clip.kills[i] }] : [])),
    ),
  );

  canUndo = $state(false);
  canRedo = $state(false);
  #history = new History<MontagePart[]>();

  /** What the timeline draws of each clip file. */
  #sounds = $state.raw<ReadonlyMap<string, Sound>>(new Map());

  constructor(app: App) {
    this.#app = app;
  }

  blocksOf(montage: Montage): Block[] {
    return blocksOf(montage.parts, (id) => this.#app.find(id));
  }

  // ---- The library ----

  /** Fresh from the backend, which may not know the edits still waiting here. */
  read(all: Montage[]) {
    const before = this.montage;
    this.#all = all.map((m) => this.#waiting.get(m.id) ?? this.#sent.get(m.id) ?? m);
    const now = this.montage;
    if (before && now && JSON.stringify(before.parts) !== JSON.stringify(now.parts)) this.#note(before.parts, 'outside');
  }

  /** Puts these clips into a new one, in this order. */
  async create(clips: Clip[]): Promise<Montage> {
    const montage = await api.saveMontage({ id: '', name: freeName(this.#all), createdAt: 0, parts: withClips([], clips) });
    this.#all = [montage, ...this.#all];
    return montage;
  }

  /** One without a name keeps the one it had. */
  rename(id: string, name: string) {
    const montage = this.#all.find((m) => m.id === id);
    if (montage && name) this.#put({ ...montage, name });
  }

  async delete(id: string) {
    this.#waiting.delete(id);
    this.#all = this.#all.filter((m) => m.id !== id);
    await api.deleteMontage(id);
  }

  /** These clips are deleted for good. */
  forgetClips(ids: ReadonlySet<string>) {
    const kept = (m: Montage) => ({ ...m, parts: m.parts.filter((p) => !ids.has(p.clipId)) });
    this.#all = this.#all.map(kept).filter((m) => m.parts.length > 0);
    for (const [id, m] of this.#waiting) this.#waiting.set(id, kept(m));
    this.#history.clear();
    this.#count();
  }

  // ---- Changes to the open one ----

  open(id: string | null) {
    this.openId = id;
    this.partId = id ? (this.blocks[0]?.part.id ?? null) : null;
    this.heading = null;
    this.#history.clear();
    this.#count();
  }

  /** `more` while a drag goes on: all of it is one step to undo. */
  #change(parts: MontagePart[], what: string, more = false) {
    if (!this.montage || parts === this.montage.parts) return;
    if (parts.length > MOST_CLIPS && parts.length > this.montage.parts.length) return this.#app.fail(`a montage can have at most ${MOST_CLIPS} clips`);
    this.#note(this.montage.parts, what, more);
    this.#put({ ...this.montage, parts });
  }

  #editPart(id: number, patch: Partial<MontagePart>, what: string, more = false) {
    if (this.montage) this.#change(this.montage.parts.map((p) => (p.id === id ? { ...p, ...patch } : p)), `${what} ${id}`, more);
  }

  /** To the clip under the playhead. */
  edit(patch: Pick<Partial<MontagePart>, 'trim' | 'effects'>, what: string, more = false) {
    if (this.partId !== null) this.#editPart(this.partId, patch, what, more);
  }

  add(clips: Clip[], gap?: number) {
    if (this.montage && clips.length) this.#change(withClips(this.montage.parts, clips, gap), 'add');
    this.#history.close(-Infinity);
  }

  move(id: number, gap: number) {
    if (this.montage) this.#change(moved(this.montage.parts, id, gap), 'move');
    this.#history.close(-Infinity);
  }

  remove(id: number) {
    if (this.montage && this.blocks.length > 1) this.#change(this.montage.parts.filter((p) => p.id !== id), 'remove');
    this.#history.close(-Infinity);
  }

  duplicate(id: number) {
    if (!this.montage) return;
    const i = this.montage.parts.findIndex((p) => p.id === id);
    const { trim, mix, effects } = this.montage.parts[i];
    const clip = this.blocks.find((b) => b.part.id === id)?.clip;
    if (clip) this.add([{ ...clip, trim, mix, effects }], i + 1);
  }

  /** In two at the playhead. */
  get halves() {
    return this.montage && this.block && !this.heading ? splitAt(this.montage.parts, this.block, this.#app.timeMs) : null;
  }

  split(halves = this.halves) {
    if (halves) this.#change(halves, 'split');
    this.#history.close(-Infinity);
  }

  /** Moves the start or the end of a clip, and says where it is now. */
  trim(id: number, end: 'startMs' | 'endMs', toMs: number, more: boolean): number | null {
    const block = this.blocks.find((b) => b.part.id === id);
    if (!block) return null;
    const { durationMs } = block.clip;
    const span = moveEnd(block.span, end, toMs, durationMs, SHORTEST_MS);
    this.#editPart(id, { trim: span.startMs === 0 && span.endMs === durationMs ? null : span }, `trim ${end}`, more);
    return span[end];
  }

  /** One lane is one track of the whole montage; `id` is for a single clip. */
  setTrack(track: Track, change: Partial<TrackMix>, id: number | null = null) {
    if (!this.montage) return;
    const mix = (p: MontagePart) => p.mix.map((m) => (m.track === track ? { ...m, ...change } : m));
    this.#change(this.montage.parts.map((p) => (id === null || p.id === id ? { ...p, mix: mix(p) } : p)), `${track} ${Object.keys(change)} ${id}`);
  }

  /** The look of the clip under the playhead for all of them. */
  spreadEffects() {
    const effects = this.block?.part.effects ?? null;
    if (this.montage) this.#change(this.montage.parts.map((p) => ({ ...p, effects })), 'spread');
    this.#history.close(-Infinity);
  }

  /** The drag is over. */
  settle() {
    this.#history.close();
    this.#history.dropIf((before) => JSON.stringify(before) === JSON.stringify(this.montage?.parts));
    this.#count();
  }

  undo() {
    if (this.montage && this.canUndo) this.#put({ ...this.montage, parts: this.#history.undo(this.montage.parts) });
    this.#count();
  }

  redo() {
    if (this.montage && this.canRedo) this.#put({ ...this.montage, parts: this.#history.redo(this.montage.parts) });
    this.#count();
  }

  #note(before: MontagePart[], what: string, more = false) {
    this.#history.add(before, what, more);
    this.#count();
  }

  #count() {
    this.canUndo = this.#history.canUndo;
    this.canRedo = this.#history.canRedo;
  }

  // ---- Saving, once nothing changed for a moment ----

  #waiting = new Map<string, Montage>();
  #sent = new Map<string, Montage>();
  #timer: ReturnType<typeof setTimeout> | undefined;

  #put(montage: Montage) {
    this.#all = this.#all.map((m) => (m.id === montage.id ? montage : m));
    this.#waiting.set(montage.id, montage);
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), SAVE_MS);
  }

  /** One after another, so that the last edit is also the last to arrive. */
  #saving: Promise<void> = Promise.resolve();

  flush(): Promise<void> {
    clearTimeout(this.#timer);
    return (this.#saving = this.#saving.then(async () => {
      for (const [id, montage] of [...this.#waiting]) {
        this.#waiting.delete(id);
        this.#sent.set(id, montage);
        await api.saveMontage(montage).catch((e) => this.#app.fail(e));
        this.#sent.delete(id);
      }
    }));
  }

  // ---- Waveforms ----

  /** `undefined` until it was read. */
  sound(clip: Clip): Sound | undefined {
    return this.#sounds.get(clip.file);
  }

  keepSound(file: string, { tracks, missing }: Sound) {
    if (!this.#sounds.has(file)) this.#sounds = new Map(this.#sounds).set(file, { tracks, missing });
  }

  /** Once, inside an effect root. Reads what the timeline has to draw, one clip after another. */
  start(audio: BaseAudioContext) {
    let reading = '';
    $effect(() => {
      // The clip that is looked at comes first.
      if (this.#app.playerState.phase !== 'ready') return;
      const missing = this.blocks.find((b) => !this.#sounds.has(b.clip.file))?.clip;
      if (!missing || reading === missing.file) return;
      reading = missing.file;
      void this.#read(audio, missing).then((sound) => {
        reading = '';
        this.keepSound(missing.file, sound);
      });
    });
  }

  async #read(audio: BaseAudioContext, clip: Clip): Promise<Sound> {
    try {
      const { tracks } = await api.openClip(clip.id);
      const read = await Promise.allSettled(tracks.map((t) => readTrack(audio, { track: t.track, url: api.fileUrl(t.file) })));
      return {
        tracks: read.flatMap((r) => (r.status === 'fulfilled' ? [r.value.look] : [])),
        missing: tracks.filter((_, i) => read[i].status === 'rejected').map((t) => t.track),
      };
    } catch {
      // Playing it says what is wrong.
      return { tracks: [], missing: [] };
    }
  }
}
