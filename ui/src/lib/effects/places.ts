// The places in the picture where the key overlay catches: near the edges, and the middle.
import type { Keys } from '../bindings/Keys';
import { block, boxes, placeAt } from './keys';

/** Free at the left and right, at the top, and at the bottom, where the game shows health and ammunition. In %. */
const SIDE = 3;
const TOP = 5;
const BOTTOM = 11;

/** `at` is for the middle of the overlay, `line` is what it catches on. Both in pixels. */
type Edge = { at: number; line: number };

export function edges(keys: Keys, width: number, height: number): { x: Edge[]; y: Edge[] } {
  const all = boxes(keys);
  // Its outline once it is turned, however far from the edges it is.
  const b = block({ ...keys, x: 50, y: 50 }, all, width, height);
  if (!b) return { x: [], y: [] };
  const turn = (keys.turn * Math.PI) / 180;
  const [sin, cos] = [Math.abs(Math.sin(turn)), Math.abs(Math.cos(turn))];
  const w = ((b.width * cos + b.height * sin) * b.unit) / 2;
  const h = ((b.width * sin + b.height * cos) * b.unit) / 2;
  const three = (first: number, last: number, half: number, size: number): Edge[] => [
    { at: first + half, line: first },
    { at: size / 2, line: size / 2 },
    { at: last - half, line: last },
  ];
  return {
    x: three((SIDE / 100) * width, (1 - SIDE / 100) * width, w, width),
    y: three((TOP / 100) * height, (1 - BOTTOM / 100) * height, h, height),
  };
}

const NAMES = [
  ['topLeft', 'top', 'topRight'],
  ['left', 'middle', 'right'],
  ['bottomLeft', 'bottom', 'bottomRight'],
];

export const PLACES: [string, string][] = [
  ['topLeft', 'Top left'], ['top', 'Top'], ['topRight', 'Top right'], ['left', 'Left'], ['right', 'Right'],
  ['bottomLeft', 'Bottom left'], ['bottom', 'Bottom'], ['bottomRight', 'Bottom right'],
];

export function goTo(name: string, keys: Keys, width: number, height: number): { x: number; y: number } {
  const row = NAMES.findIndex((r) => r.includes(name));
  const { x, y } = edges(keys, width, height);
  return x.length ? placeAt(keys, x[NAMES[row].indexOf(name)].at, y[row].at, width, height) : { x: keys.x, y: keys.y };
}

/** Which of them it is at, or nothing. */
export function nameOf(keys: Keys, width: number, height: number): string {
  const b = block(keys, boxes(keys), width, height);
  if (!b) return '';
  const { x, y } = edges(keys, width, height);
  const near = (all: Edge[], to: number, size: number) => all.findIndex((e) => Math.abs(e.at - to) < size / 500);
  return NAMES[near(y, b.y, height)]?.[near(x, b.x, width)] ?? '';
}
