// What one key is made of. The same as crates/effects/src/overlay/keycap.rs, which draws exports.
import type { KeyAction } from '../bindings/KeyAction';
import type { Keys } from '../bindings/Keys';
import type { KeyBox } from './keys';

type Colour = [number, number, number];
/** Letters of `size` that begin at `x`, on a line at `y`. */
export type Writing = { text: string; size: number; x: number; y: number; spacing: number };
/** A shape or some letters in one colour. With `blur`, in units, it is a glow. */
export type Paint = { id: string; colour: Colour; opacity: number; blur: number } & ({ d: string } | { writing: Writing });

/** Measures the chosen font, for letters of size 1. */
export type Pen = { capital: number; width: (text: string) => number };

const SIDES = 0.2;
/** Below this a fill does not count as one: the letters glow instead of the key. */
const FAINT = 40;

const n = (v: number) => Number(v.toFixed(4));
const part = (v: number) => v / 100;

export const rgb = (colour: string): Colour => [1, 3, 5].map((i) => (parseInt(colour.slice(i, i + 2), 16) || 0) / 255) as Colour;
export const css = (c: Colour) => `rgb(${c.map((v) => n(v * 255)).join(' ')})`;

/** Dark writing on a light colour. */
export const isLight = ([r, g, b]: Colour) => 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.45;

type Corners = [number, number, number, number];

/** A box. The corners are upper left, upper right, lower right and lower left. */
export function rounded(x: number, y: number, w: number, h: number, corners: Corners): string {
  const [a, b, c, d] = corners.map((r) => Math.max(0, Math.min(r, w / 2, h / 2)));
  const [right, bottom] = [x + w, y + h];
  const arc = (r: number, toX: number, toY: number) => `A${n(r)} ${n(r)} 0 0 1 ${n(toX)} ${n(toY)}`;
  return (
    `M${n(x + a)} ${n(y)}H${n(right - b)}${arc(b, right, y + b)}V${n(bottom - c)}${arc(c, right - c, bottom)}` +
    `H${n(x + d)}${arc(d, x, bottom - d)}V${n(y + a)}${arc(a, x + a, y)}Z`
  );
}

const WAYS: Partial<Record<KeyAction, [number, number]>> = { forward: [0, -1], back: [0, 1], left: [-1, 0], right: [1, 0] };

/** An arrow around `mx`, `my` that points along the way, with the height of a capital of this size. */
function arrow([mx, my]: [number, number], [wx, wy]: [number, number], size: number, bold: boolean): string {
  const [half, wing, t] = [0.36 * size, 0.34 * size, (bold ? 0.13 : 0.095) * size];
  const slope = t * Math.SQRT2;
  const side = [
    [wing, wing - half],
    [wing - slope / 2, wing - half + slope / 2],
    [t / 2, slope - half + t / 2],
    [t / 2, half],
  ];
  const all = [[0, -half], ...side, ...side.toReversed().map(([x, y]) => [-x, y])];
  return `M${all.map(([x, y]) => `${n(mx - x * wy - y * wx)} ${n(my + x * wx - y * wy)}`).join('L')}Z`;
}

/** Where a key is drawn, before the overlay is turned, as an SVG matrix. */
export function placed(keys: Keys, k: KeyBox, level: number): [number, number, number, number, number, number] {
  const [mx, my] = [k.x + k.w / 2, k.y + k.h / 2];
  // The parts of the mouse lean as one.
  const lean = k.part === 'key' ? my : k.part === 'body' ? k.y : k.y + k.h;
  const skew = -Math.tan((keys.slant * Math.PI) / 180);
  const grow = 1 + part(keys.grow) * (k.action ? level : 0);
  return [grow, 0, grow * skew, grow, mx - grow * mx - grow * skew * lean, my - grow * my];
}

/** From the lowest to the highest. */
export function paints(keys: Keys, k: KeyBox, label: string, level: number, pen: Pen): Paint[] {
  const on = k.action ? level : 0;
  const off = 1 - on;
  const [gap, rowGap, depth] = [part(keys.gap), part(keys.rowGap), part(keys.depth)];
  const [mx, my] = [k.x + k.w / 2, k.y + k.h / 2];
  const [x, y, w, h] = [k.x + gap / 2, k.y + rowGap / 2, k.w - gap, k.h - rowGap - depth];
  const down = depth * 0.8 * Math.min(1, on * 2);

  const r = part(keys.corners) * Math.min(1 - gap, 1 - rowGap);
  const [large, small] = [0.2 + 0.62 * Math.min(1, keys.corners / 22), Math.min(r, 0.22)];
  const corners = ({ key: [r, r, r, r], left: [large, small, small, small], right: [small, large, small, small], body: [small, small, large, large] } as const)[k.part].map((c) =>
    Math.min(c, w / 2, h / 2),
  );
  const smaller = (by: number) => corners.map((c) => (c > 0 ? Math.max(0, c - by) : 0)) as Corners;
  /** The face of the key, smaller by this on each side. */
  const face = (by: number) => rounded(x + by, y + by + down, w - 2 * by, h - 2 * by, smaller(by));

  const [fill, pressed, text] = [rgb(keys.fill), rgb(keys.pressedFill), rgb(keys.text)];
  const pressedText: Colour = !keys.autoText ? rgb(keys.pressedText) : keys.pressedFillOpacity >= FAINT && isLight(pressed) ? rgb('#0b0d10') : [1, 1, 1];

  const middle: [number, number] = [mx, my - depth / 2 + down];
  const way = keys.labels === 'arrows' && k.action ? WAYS[k.action] : undefined;
  const letters = ((): { d: string } | { writing: Writing } | null => {
    if (k.part !== 'key') return null;
    if (way) return { d: arrow(middle, way, part(keys.textSize), keys.weight === 'bold') };
    if (label) return { writing: write(keys, label, middle, k.w - gap - SIDES, pen) };
    // A space bar without a box still needs a mark.
    if (keys.fillOpacity + keys.lineOpacity < 8) return { d: rounded(k.x + 0.14, my - 0.045, Math.max(0.1, k.w - 0.28), 0.09, [0.045, 0.045, 0.045, 0.045]) };
    return null;
  })();

  const all: Paint[] = [];
  const add = (id: string, shape: { d: string } | { writing: Writing }, colour: Colour, percent: number, share: number, blur = 0) => {
    const opacity = part(percent) * share;
    if (opacity > 0.002) all.push({ id, ...shape, colour, opacity, blur });
  };
  const filled = keys.pressedFillOpacity >= FAINT;
  if (filled) add('glow', { d: face(-0.05) }, pressed, keys.glow, on, part(keys.glowSize));
  else if (letters) add('glow', letters, pressedText, keys.glow, on, part(keys.glowSize));
  if (depth > 0) {
    const lift = depth * 0.4;
    const side = { d: rounded(x, y + lift, w, h + depth - lift, corners as Corners) };
    const darker = (c: Colour, by: number) => c.map((v) => v * by) as Colour;
    add('side', side, darker(fill, 0.5), keys.fillOpacity, off);
    add('pressed side', side, darker(pressed, 0.55), keys.pressedFillOpacity, on);
  }
  add('fill', { d: face(0) }, fill, keys.fillOpacity, off);
  add('pressed fill', { d: face(0) }, pressed, keys.pressedFillOpacity, on);
  // Inside the edge. Where it is thicker than the key, there is no hole.
  const line = part(keys.lineWidth);
  const ring = { d: face(0) + (2 * line < Math.min(w, h) ? face(line) : '') };
  add('line', ring, rgb(keys.line), keys.lineOpacity, off);
  add('pressed line', ring, rgb(keys.pressedLine), keys.pressedLineOpacity, on);
  if (letters) {
    add('text', letters, text, keys.textOpacity, off);
    add('pressed text', letters, pressedText, keys.pressedTextOpacity, on);
  }
  return all;
}

/** What the fonts have: Latin, Greek and Cyrillic. */
const KNOWN = /[ -\u024f\u0370-\u052f]/;

/** Text around a place, made smaller to fit in `room`. */
function write(keys: Keys, text: string, [mx, my]: [number, number], room: number, pen: Pen): Writing {
  const letters = [...text].filter((c) => KNOWN.test(c));
  const word = letters.length > 1;
  const space = word ? part(keys.spacing) : 0;
  const wide = pen.width(letters.join('')) + space * Math.max(0, letters.length - 1);
  const size = Math.min(part(word ? keys.wordSize : keys.textSize), Math.max(0.05, room) / Math.max(0.01, wide));
  return { text: letters.join(''), size, x: mx - (wide * size) / 2, y: my + (pen.capital * size) / 2, spacing: space * size };
}
