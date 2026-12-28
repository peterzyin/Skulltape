// A montage's clips in one timeline, without a browser. Montage time runs through all of them; each clip keeps
// the time of its own file.
import type { Clip } from './bindings/Clip';
import type { Montage } from './bindings/Montage';
import type { MontagePart } from './bindings/MontagePart';
import type { Span } from './bindings/Span';

/** The shortest a clip can get. */
export const SHORTEST_MS = 500;

/** A clip as it stands in the timeline. */
export type Block = {
  part: MontagePart;
  clip: Clip;
  /** What is kept of the file. */
  span: Span;
  /** Where it begins in the montage. */
  at: number;
  ms: number;
};

const spanOf = (part: MontagePart, clip: Clip): Span => part.trim ?? { startMs: 0, endMs: clip.durationMs };

/** Clips that are gone are left out. */
export function blocksOf(parts: MontagePart[], find: (id: string) => Clip | undefined): Block[] {
  let at = 0;
  return parts.flatMap((part) => {
    const clip = find(part.clipId);
    if (!clip) return [];
    const span = spanOf(part, clip);
    const block = { part, clip, span, at, ms: span.endMs - span.startMs };
    at += block.ms;
    return [block];
  });
}

export const totalMs = (blocks: Block[]) => blocks.reduce((sum, b) => sum + b.ms, 0);

/** What is shown at a moment of the montage. A join belongs to the clip that begins there. */
export function placeAt(blocks: Block[], ms: number): { block: Block; ms: number } | null {
  const block = blocks.findLast((b) => b.at <= ms) ?? blocks[0];
  if (!block) return null;
  const into = Math.max(0, Math.min(block.ms, ms - block.at));
  return { block, ms: block.span.startMs + into };
}

/** Between which clips something dropped at this moment goes: 0 is before the first. */
export const gapAt = (blocks: Block[], ms: number) => blocks.filter((b) => b.at + b.ms / 2 < ms).length;

const freeId = (parts: MontagePart[]) => Math.max(0, ...parts.map((p) => p.id)) + 1;

/** Puts clips in at a gap, as they are now. Later changes to a clip leave the montage alone. */
export function withClips(parts: MontagePart[], clips: Clip[], gap = parts.length): MontagePart[] {
  const id = freeId(parts);
  const added = clips.map(({ id: clipId, trim, mix, effects }, i) => ({ id: id + i, clipId, trim, mix, effects }));
  return parts.toSpliced(gap, 0, ...added);
}

/** Moves a clip to a gap, counted before it is taken out. */
export function moved(parts: MontagePart[], id: number, gap: number): MontagePart[] {
  const from = parts.findIndex((p) => p.id === id);
  if (from < 0 || gap === from || gap === from + 1) return parts;
  return parts.toSpliced(from, 1).toSpliced(gap > from ? gap - 1 : gap, 0, parts[from]);
}

/** Two clips instead of one, `null` where one of them would be too short. The second one gets a new id. */
export function splitAt(parts: MontagePart[], { part, span }: Block, ms: number): MontagePart[] | null {
  const at = Math.round(ms);
  if (at - span.startMs < SHORTEST_MS || span.endMs - at < SHORTEST_MS) return null;
  const first = { ...part, trim: { startMs: span.startMs, endMs: at } };
  const second = { ...part, id: freeId(parts), trim: { startMs: at, endMs: span.endMs } };
  return parts.toSpliced(parts.findIndex((p) => p.id === part.id), 1, first, second);
}

/** `Montage 3`, if there is a `Montage 1` and a `Montage 2`. */
export function freeName(montages: Montage[]): string {
  const taken = new Set(montages.map((m) => m.name.toLowerCase()));
  for (let n = 1; ; n++) if (!taken.has(`montage ${n}`)) return `Montage ${n}`;
}
