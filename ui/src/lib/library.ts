// Questions about the clip list, without a browser or Svelte.
import type { Clip } from './bindings/Clip';
import type { MatchGroup } from './bindings/MatchGroup';
import type { Span } from './bindings/Span';
import { sameEffects } from './effects/table';
import { killCount } from './format';

export type Filter = { minKills: number; favourites: boolean };

export const ALL: Filter = { minKills: 0, favourites: false };

/** The filter as it was stored, or none if that cannot be read. */
export function readFilter(stored: string | null): Filter {
  try {
    const { minKills, favourites } = JSON.parse(stored ?? '');
    return { minKills: [2, 3, 4, 5].includes(minKills) ? minKills : 0, favourites: favourites === true };
  } catch {
    return ALL;
  }
}

/** What changed in the open clip, seen from the player. */
export function changes(before: Clip, now: Clip) {
  const differ = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b);
  return {
    file: before.file !== now.file || before.startedAt !== now.startedAt || before.durationMs !== now.durationMs,
    trim: differ([before.trim?.startMs, before.trim?.endMs], [now.trim?.startMs, now.trim?.endMs]),
    mix: differ(
      before.mix.map((m) => [m.track, m.on, m.gain]),
      now.mix.map((m) => [m.track, m.on, m.gain]),
    ),
    effects: !sameEffects(before.effects, now.effects),
  };
}

/** Newest match first, and newest round first within it. Matches without a clip to show are left out. */
export function visible(groups: MatchGroup[], { minKills, favourites }: Filter): MatchGroup[] {
  return groups
    .map(({ match, clips }) => ({
      match,
      clips: clips.filter((c) => killCount(c) >= minKills && (c.favourite || !favourites)).toReversed(),
    }))
    .filter((g) => g.clips.length > 0);
}

/** The clip `step` places further down, or the first one if `id` is not in the list. */
export function neighbour(groups: MatchGroup[], id: string | null, step: number): Clip | undefined {
  const clips = groups.flatMap((g) => g.clips);
  const at = clips.findIndex((c) => c.id === id);
  return at < 0 ? clips[0] : clips[at + step];
}

export function replaceClip(groups: MatchGroup[], clip: Clip): MatchGroup[] {
  return groups.map((g) =>
    g.match.id === clip.matchId ? { ...g, clips: g.clips.map((c) => (c.id === clip.id ? clip : c)) } : g,
  );
}

/** A match without clips disappears too. */
export function withoutClips(groups: MatchGroup[], ids: ReadonlySet<string>): MatchGroup[] {
  return groups.map((g) => ({ ...g, clips: g.clips.filter((c) => !ids.has(c.id)) })).filter((g) => g.clips.length > 0);
}

/** Every clip from one to another, as they stand in the list. */
export function between(groups: MatchGroup[], from: string | null, to: string): string[] {
  const ids = groups.flatMap((g) => g.clips.map((c) => c.id));
  const [a, b] = [from === null ? -1 : ids.indexOf(from), ids.indexOf(to)];
  return a < 0 ? [to] : ids.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/** When each kill happens, in the time of a file that starts at `startedAt`. */
export const killTimes = (clip: Clip, startedAt: number) => clip.kills.map((k) => k.at - startedAt);

/** Moves one end of a span; the ends stay in the file and at least `minMs` apart. */
export function moveEnd(span: Span, end: 'startMs' | 'endMs', to: number, durationMs: number, minMs: number): Span {
  const ms = Math.round(to);
  return end === 'startMs'
    ? { ...span, startMs: Math.max(0, Math.min(ms, span.endMs - minMs)) }
    : { ...span, endMs: Math.min(durationMs, Math.max(ms, span.startMs + minMs)) };
}
