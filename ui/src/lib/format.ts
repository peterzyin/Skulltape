// Values as the user reads them.
import type { Clip } from './bindings/Clip';
import type { SessionStats } from './bindings/SessionStats';
import type { Status } from './bindings/Status';
import type { Track } from './bindings/Track';

/** Same rules as `map_title` in crates/types. */
export function mapTitle(map: string): string {
  const name = map.split('/').at(-1)!.replace(/^(de|cs|ar|dz)_/, '');
  if (name.toLowerCase() === 'dust2') return 'Dust II';
  return name
    .split('_')
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(' ');
}

export const killCount = (clip: Clip) => clip.kills.length + clip.lateKills;

export function killsTitle(count: number): string {
  if (count === 0) return 'Kept';
  return count === 5 ? 'Ace' : `${count}K`;
}

export const roundTitle = (clip: Clip) => `${mapTitle(clip.map)} R${clip.round}`;

/** What the user calls it, else the map and the round. */
export const clipTitle = (clip: Clip) => clip.name ?? roundTitle(clip);

/** Without a name, the kills tell it from other clips. */
export const clipLabel = (clip: Clip) => clip.name ?? `${roundTitle(clip)} ${killsTitle(killCount(clip))}`;

export const headshots = (clip: Clip) => clip.kills.filter((k) => k.headshot).length;

export const plural = (count: number, noun: string) => `${count} ${noun}${count === 1 ? '' : 's'}`;

/** `0:21`, `2:05` */
export function length(ms: number): string {
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** `47 min`, `1 h 32 min` */
export function longTime(ms: number): string {
  const minutes = Math.round(ms / 60_000);
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** `0:21.40` */
export function timecode(ms: number): string {
  const cs = Math.floor(Math.max(0, ms) / 10 + 1e-6);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${Math.floor(cs / 6000)}:${two(Math.floor(cs / 100) % 60)}.${two(cs % 100)}`;
}

/** In the units of Windows Explorer: 1 GB is 1024 MB. */
export function bytes(n: number): string {
  if (n < 1024) return '0 MB';
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = n / 1024;
  let i = 0;
  for (; value >= 1000 && i < units.length - 1; i++) value /= 1024;
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[i]}`;
}

export function when(at: number, now = Date.now()): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  const midnight = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(now) - midnight(at)) / 86_400_000);
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric';
  return `${date.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', year })} ${time}`;
}

export const TRACK_NAMES: Record<Track, string> = { game: 'CS2', voice: 'Voice', mic: 'Mic' };

/** What the recorder is doing. */
export function statusTitle({ state, map, round, kills, keeping }: Status): string {
  if (state === 'waiting') return 'Waiting for CS2';
  if (state === 'starting') return 'Starting to record';
  if (state === 'paused') return 'Paused';
  if (state === 'failed') return 'Not recording';
  if (!map) return 'Recording CS2';
  if (!round) return `Recording ${mapTitle(map)}`;
  return `Recording ${mapTitle(map)} R${round}, ${plural(kills, 'kill')}${keeping ? ', keeping this round' : ''}`;
}

/** `0%`, `<0.1%`, `2.4%` */
export function skipped({ frames, skippedFrames }: SessionStats): string {
  const percent = frames ? (skippedFrames / frames) * 100 : 0;
  if (percent === 0) return '0%';
  return percent < 0.1 ? '<0.1%' : `${percent.toFixed(1)}%`;
}

/** Backend errors are sentences, but not always written like one. */
export function sentence(error: unknown): string {
  const text = String(error instanceof Error ? error.message : error).trim();
  const start = text.charAt(0).toUpperCase() + text.slice(1);
  return /[.!?]$/.test(start) ? start : `${start}.`;
}
