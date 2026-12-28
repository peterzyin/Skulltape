// The player's decisions, without a browser. Times are milliseconds unless the name says otherwise.
import type { Settings } from '../bindings/Settings';
import type { Span } from '../bindings/Span';
import type { Track } from '../bindings/Track';

/** Below this, a difference is measurement noise. */
const IGNORE_MS = 4;
/** Above this, a slow correction would take too long: start the audio again at the right place. */
const RESTART_MS = 40;
const MAX_RATE_CHANGE = 0.02;

/**
 * How to bring picture and sound together. The video's speed changes, never the audio's: nobody sees
 * 2 % for half a second, but everybody hears a restart or a change of pitch.
 * `driftMs` is positive when the audio is ahead.
 */
export function correction(driftMs: number): { restart: boolean; videoRate: number } {
  const size = Math.abs(driftMs);
  if (size > RESTART_MS) return { restart: true, videoRate: 1 };
  if (size < IGNORE_MS) return { restart: false, videoRate: 1 };
  const change = Math.max(-MAX_RATE_CHANGE, Math.min(MAX_RATE_CHANGE, driftMs / 1000));
  // In steps, so that the rate is not set again on every tick.
  return { restart: false, videoRate: 1 + Math.round(change * 500) / 500 };
}

/** Where Play starts: at the playhead, or at the start when nothing is left to play. */
export function playFrom(at: number, range: Span, duration: number): number {
  const atEnd = at >= duration - 50 || Math.abs(at - range.endMs) < 50;
  return atEnd ? range.startMs : at;
}

/** Playback stops at the end of the range, but only when it runs into it from inside. */
export function reachesEnd(before: number, now: number, range: Span, duration: number): boolean {
  return range.endMs < duration && before < range.endMs && now >= range.endMs;
}

/** Jumping lands a little before the kill, so that it can be seen. */
const LEAD_MS = 1000;

export const beforeKill = (kill: number) => Math.max(0, kill - LEAD_MS);

/** `kills` in ascending order. */
export function nextKill(at: number, kills: number[]): number | null {
  const kill = kills.find((k) => k - LEAD_MS > at + 50);
  return kill === undefined ? null : beforeKill(kill);
}

export function previousKill(at: number, kills: number[]): number | null {
  // Pressing twice must go back two kills, also while playing.
  const kill = kills.findLast((k) => k - LEAD_MS < at - 700);
  return kill === undefined ? null : beforeKill(kill);
}

/** Loudest sample in each of `count` equal parts. */
export function peaks(channels: Float32Array[], count: number): Float32Array {
  const out = new Float32Array(count);
  const length = channels[0]?.length ?? 0;
  for (let i = 0; i < count; i++) {
    const end = Math.floor(((i + 1) * length) / count);
    let max = 0;
    for (const samples of channels) {
      // Every 4th sample is plenty for a picture and keeps a five-minute round fast.
      for (let s = Math.floor((i * length) / count); s < end; s += 4) {
        const v = Math.abs(samples[s]);
        if (v > max) max = v;
      }
    }
    out[i] = max;
  }
  return out;
}

/** Below this, even a track's loudest moment is only noise and must not be drawn as if it were loud. */
const FAINT = 0.003;

/**
 * How much of the lane a peak fills, 0 to 1. Measured against the track's own loudest peak, so that
 * a quiet voice has a shape too; the root lifts speech beside gunfire. At normal volume the loudest
 * moment leaves room, so that turning the track up can be seen.
 */
export const waveHeight = (peak: number, loudest: number, gain: number) =>
  Math.min(1, 0.7 * Math.sqrt(peak / Math.max(loudest, FAINT)) * gain);

/** The loudest peak in each of `count` columns, whether there are more columns than peaks or fewer. */
export function columns(peaks: Float32Array, count: number): Float32Array {
  const out = new Float32Array(count);
  for (let x = 0; x < count; x++) {
    const from = Math.floor((x * peaks.length) / count);
    const to = Math.max(from + 1, Math.floor(((x + 1) * peaks.length) / count));
    for (let i = from; i < to; i++) if (peaks[i] > out[x]) out[x] = peaks[i];
  }
  return out;
}

/**
 * Moves markers apart where they would cover each other, each as little as possible, and keeps them
 * between 0 and `width`. `at` in ascending order.
 */
export function spread(at: number[], gap: number, width: number): number[] {
  // Without the gaps, neighbors only have to stay in order: those that do not share their middle.
  const groups: { sum: number; count: number }[] = [];
  at.forEach((x, i) => {
    let group = { sum: x - i * gap, count: 1 };
    for (let last = groups.at(-1); last && last.sum / last.count > group.sum / group.count; last = groups.at(-1)) {
      group = { sum: group.sum + last.sum, count: group.count + last.count };
      groups.pop();
    }
    groups.push(group);
  });
  const room = Math.max(0, width - (at.length - 1) * gap);
  return groups
    .flatMap(({ sum, count }) => Array<number>(count).fill(Math.max(0, Math.min(room, sum / count))))
    .map((x, i) => x + i * gap);
}

/** -60 dB: a track that never gets louder has nothing to hear. */
export const isSilent = (peaks: Float32Array) => peaks.every((p) => p < 0.001);

const TRACKS: Track[] = ['game', 'voice', 'mic'];

/** The tracks that a new clip can have. */
export const recordedTracks = (settings: Pick<Settings, 'voiceApp' | 'recordMic'> | null): Track[] =>
  TRACKS.filter((track) => !(track === 'voice' && settings?.voiceApp === 'none') && !(track === 'mic' && settings?.recordMic === false));

/** What is known of the sound of a clip. */
export type Sound = { tracks: { track: Track; silent: boolean }[]; missing: Track[] };

/**
 * The tracks that get a lane: those with something to hear in any of the clips, and those that could not be loaded,
 * to say so. CS2 always has one, or there would be no timeline.
 */
export const shownTracks = (clips: Sound[]): Track[] =>
  TRACKS.filter((track) => track === 'game' || clips.some(({ tracks, missing }) => missing.includes(track) || tracks.some((t) => t.track === track && !t.silent)));
