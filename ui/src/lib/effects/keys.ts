// The key overlay: which keys are lit, where they stand, and what a move does to them. The same as
// crates/effects/src/overlay/layout.rs, which draws exports. See docs/EFFECTS.md, "Key overlay".
import type { KeyAction } from '../bindings/KeyAction';
import type { KeyLog } from '../bindings/KeyLog';
import type { KeyMove } from '../bindings/KeyMove';
import type { Keys } from '../bindings/Keys';
import type { Preset } from '../bindings/Preset';
import { DEFAULTS, KEY_LAYOUT, KEY_MOVES } from './table';

/** Down and up of one key, wall clock, one after another. */
type Presses = { down: number[]; up: number[] };
export type Pressed = Map<KeyAction, Presses>;

const SHORTEST_MS = 90;

/** Sorts the events by key once, so that a moment is found quickly while playing. */
export function presses({ events }: KeyLog): Pressed {
  const all: Pressed = new Map();
  for (const { at, action, down } of events) {
    let key = all.get(action);
    if (!key) all.set(action, (key = { down: [], up: [] }));
    const held = key.down.length > key.up.length;
    if (down && !held) key.down.push(at);
    else if (!down && held) key.up.push(at);
  }
  return all;
}

/** How lit a key is, 0 to 1. */
export function light(pressed: Pressed, action: KeyAction, at: number, fadeMs: number): number {
  const key = pressed.get(action);
  if (!key) return 0;
  let low = 0;
  let high = key.down.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (key.down[middle] <= at) low = middle + 1;
    else high = middle;
  }
  if (!low) return 0;
  const since = at - Math.max(key.up[low - 1] ?? Infinity, key.down[low - 1] + SHORTEST_MS);
  if (since < 0) return 1;
  return since < fadeMs ? 1 - since / fadeMs : 0;
}

/** In the order of the recorder. */
export const ACTIONS: KeyAction[] = ['forward', 'back', 'left', 'right', 'jump', 'duck', 'walk', 'use', 'reload', 'fire', 'altFire'];

export const ACTION_NAMES: Record<KeyAction, string> = {
  forward: 'Forward', back: 'Back', left: 'Left', right: 'Right', jump: 'Jump', duck: 'Duck', walk: 'Walk', use: 'Use', reload: 'Reload', fire: 'Shoot', altFire: 'Second fire',
};

/** One key in units, the height of a key. The body of the mouse has no action. */
export type KeyBox = { action: KeyAction | null; part: 'key' | 'left' | 'right' | 'body'; x: number; y: number; w: number; h: number };

const MOUSE_GAP = 0.45;
const HALF = 0.92;
const SPLIT = 1.5;

/** Without boxes nothing of a mouse would show, so its buttons are letters then. */
export const drawsMouse = (keys: Keys) => keys.mouse === 'mouse' && keys.fillOpacity + keys.lineOpacity >= 8;

export const moveOf = (keys: Keys, action: KeyAction): KeyMove => keys.moved.find((m) => m.action === action) ?? { action, x: 0, y: 0, w: 0 };

/** The keys that are shown, as they stand on a keyboard, and moved by hand. */
export function boxes(keys: Keys): KeyBox[] {
  const [top, bottom] = [keys.topOffset / 100, keys.bottomOffset / 100];
  const shown = (action: KeyAction) => !keys.hidden.includes(action);
  const key = (action: KeyAction, x: number, y: number, w = 1): KeyBox => ({ action, part: 'key', x, y, w, h: 1 });
  let all = [
    key('forward', 2.75 + top, 0),
    key('use', 3.75 + top, 0),
    key('reload', 4.75 + top, 0),
    key('walk', 0, 1, 1.75),
    key('left', 1.75, 1),
    key('back', 2.75, 1),
    key('right', 3.75, 1),
    key('duck', 0, 2, 1.75 + bottom),
    key('jump', 1.75 + bottom, 2, 3 - bottom),
  ].filter((k) => shown(k.action!));
  const far = all.length ? Math.max(...all.map((k) => k.x + k.w)) + MOUSE_GAP : 0;
  const mouse = drawsMouse(keys);
  if (!mouse) all.push(...[key('fire', far, 1), key('altFire', far + 1, 1)].filter((k) => shown(k.action!)));
  all = all.map((k) => {
    const { x, y, w } = moveOf(keys, k.action!);
    return { ...k, x: k.x + x / 100, y: k.y + y / 100, w: Math.max(0.3, k.w + w / 100) };
  });
  if (mouse && (shown('fire') || shown('altFire'))) {
    // It is moved as one.
    const move = moveOf(keys, 'fire');
    const [x, y] = [far + move.x / 100, move.y / 100];
    if (shown('fire')) all.push({ action: 'fire', part: 'left', x, y, w: HALF, h: SPLIT });
    if (shown('altFire')) all.push({ action: 'altFire', part: 'right', x: x + HALF, y, w: HALF, h: SPLIT });
    all.push({ action: null, part: 'body', x, y: y + SPLIT, w: 2 * HALF, h: 3 - SPLIT });
  }
  return all;
}

/** `x` and `y` are the middle in pixels, `middle` the same place in units, `width` and `height` in units. */
export type Block = { x: number; y: number; unit: number; middle: [number, number]; width: number; height: number };

const radians = (degrees: number) => (degrees * Math.PI) / 180;

/** Where all of it stands in a picture of this size, `null` when every key is hidden. It always fits. */
export function block(keys: Keys, all: KeyBox[], width: number, height: number): Block | null {
  if (!all.length) return null;
  const [left, top] = [Math.min(...all.map((k) => k.x)), Math.min(...all.map((k) => k.y))];
  const w = Math.max(...all.map((k) => k.x + k.w)) - left;
  const h = Math.max(...all.map((k) => k.y + k.h)) - top;
  const [sin, cos] = [Math.abs(Math.sin(radians(keys.turn))), Math.abs(Math.cos(radians(keys.turn)))];
  const [wide, high] = [w * cos + h * sin, w * sin + h * cos];
  const unit = Math.min((keys.size / 100) * height, (0.94 * width) / wide, (0.94 * height) / high);
  const place = (at: number, size: number, room: number) => Math.max((size * unit) / 2, Math.min(room - (size * unit) / 2, (at / 100) * room));
  return { x: place(keys.x, wide, width), y: place(keys.y, high, height), unit, middle: [left + w / 2, top + h / 2], width: w, height: h };
}

/** Turns a way by some degrees. */
export function turned(x: number, y: number, degrees: number): [number, number] {
  const [sin, cos] = [Math.sin(radians(degrees)), Math.cos(radians(degrees))];
  return [x * cos - y * sin, x * sin + y * cos];
}

const round = (n: number) => Number(n.toFixed(2)) + 0;
const inside = (n: number, min: number, max: number) => round(Math.max(min, Math.min(max, n)));

/** The place as it is kept: percent of the picture, and nothing out of it. */
export function placeAt(keys: Keys, x: number, y: number, width: number, height: number): { x: number; y: number } {
  const b = block({ ...keys, x: (x / width) * 100, y: (y / height) * 100 }, boxes(keys), width, height);
  return b ? { x: round((b.x / width) * 100), y: round((b.y / height) * 100) } : { x: keys.x, y: keys.y };
}

/** One key moved or widened. The others stay where they are in the picture, although the whole grows. */
export function withMove(keys: Keys, move: KeyMove, width: number, height: number): Partial<Keys> {
  const { most, wider } = KEY_MOVES;
  const tidy = { action: move.action, x: inside(move.x, -most, most), y: inside(move.y, -most, most), w: inside(move.w, ...wider) };
  const others = keys.moved.filter((m) => m.action !== move.action);
  const moved = tidy.x || tidy.y || tidy.w ? [...others, tidy] : others;
  return { moved, ...steady(keys, { ...keys, moved }, width, height) };
}

/** Where the middle has to be so that what did not change stays in its place. */
export function steady(before: Keys, after: Keys, width: number, height: number): { x: number; y: number } | null {
  const from = block(before, boxes(before), width, height);
  const to = block(after, boxes(after), width, height);
  if (!from || !to) return null;
  const [dx, dy] = turned((to.middle[0] - from.middle[0]) * to.unit, (to.middle[1] - from.middle[1]) * to.unit, after.turn);
  return placeAt(after, from.x + dx, from.y + dy, width, height);
}

/** These keys in the look of a preset, and shown. Ours change the look; the user's own also the layout. */
export function dressed(keys: Keys, { builtIn, effects }: Preset): Keys {
  const names = (Object.keys(DEFAULTS.keys) as (keyof Keys)[]).filter((name) => !builtIn || !KEY_LAYOUT.includes(name));
  return { ...keys, ...Object.fromEntries(names.map((name) => [name, effects.keys[name]])), on: true };
}

/** Empty for a space bar and for what has no name. */
export function labelOf(keys: Keys, log: KeyLog | null, action: KeyAction | null): string {
  const name = log?.labels.find((l) => l.action === action)?.label ?? '';
  // The long bar says enough.
  const label = name === 'Space' && action === 'jump' ? '' : name.replace(/^Mouse /, 'M');
  return keys.case === 'upper' ? label.toUpperCase() : label;
}

/** Stands in where no keys were recorded, as in the pictures of the presets. */
export const COMMON: KeyLog = {
  labels: Object.entries({ forward: 'W', back: 'S', left: 'A', right: 'D', jump: 'Space', duck: 'Ctrl', walk: 'Shift', use: 'E', reload: 'R', fire: 'Mouse 1', altFire: 'Mouse 2' }).map(
    ([action, label]) => ({ action: action as KeyAction, label }),
  ),
  events: [],
};
