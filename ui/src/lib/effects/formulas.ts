// How the live picture is drawn: the formulas of docs/EFFECTS.md, without a browser. Values are always
// `effective`. Times are ms, colours run from 0 to 1.
import type { Effects } from '../bindings/Effects';
import type { Shape } from '../bindings/Shape';
import type { Span } from '../bindings/Span';

type Moment = { time: number; headshot: boolean };
type Rgb = [number, number, number];

const clamp = (x: number) => Math.max(0, Math.min(1, x));

export function smooth(x: number): number {
  const c = clamp(x);
  return c * c * (3 - 2 * c);
}

/** Rises quickly, stays, and falls softly. */
export function hold(d: number, rise: number, stay: number, out: number): number {
  if (d < 0) return 0;
  if (d < rise) return 1 - (1 - d / rise) ** 3;
  if (d < rise + stay) return 1;
  if (d < rise + stay + out) return 1 - smooth((d - rise - stay) / out);
  return 0;
}

export const fall = (d: number, length: number) => (d >= 0 && d < length ? (1 - d / length) ** 2 : 0);

/** When the effects of the kills inside `span` start, in ascending order. */
export function starts({ timing }: Effects, kills: Moment[], { startMs, endMs }: Span): number[] {
  const inside = kills.filter((k) => k.time >= startMs && k.time <= endMs).sort((a, b) => a.time - b.time);
  const picked = timing.onKills === 'headshots' ? inside.filter((k) => k.headshot) : timing.onKills === 'last' ? inside.slice(-1) : inside;
  return picked.map((k) => k.time + timing.offsetMs);
}

const strongest = (t: number, kills: number[], shape: (d: number) => number) => kills.reduce((most, k) => Math.max(most, shape(t - k)), 0);

export const zoom = ({ zoom: z }: Effects, t: number, kills: number[]) =>
  z.on ? 1 + (z.amount / 100) * strongest(t, kills, (d) => hold(d, z.inMs, z.holdMs, z.outMs)) : 1;

/** In pixels of a picture `height` high. `clock` runs from the start of the finished video. */
export function shake({ shake: k }: Effects, t: number, kills: number[], height: number, clock = t) {
  const s = k.on ? ((k.amount * height) / 1080) * strongest(t, kills, (d) => fall(d, k.lengthMs)) : 0;
  if (!s) return { x: 0, y: 0, scale: 1 };
  const p = (2 * Math.PI * k.speed * clock) / 1000;
  return {
    x: s * (0.6 * Math.sin(p) + 0.4 * Math.sin(1.7 * p + 1.3)),
    y: s * (0.6 * Math.sin(1.2 * p + 2.1) + 0.4 * Math.sin(2.1 * p + 0.7)),
    scale: 1 + (2 * s) / height,
  };
}

/** Red moves right by this many pixels, blue left. */
export const split = ({ split: s }: Effects, t: number, kills: number[], height: number) =>
  s.on ? ((s.amount * height) / 1080) * (s.always ? 1 : strongest(t, kills, (d) => fall(d, s.lengthMs))) : 0;

/** How much of the flash colour is mixed in. */
export const flash = ({ flash: f }: Effects, t: number, kills: number[]) =>
  f.on ? (f.amount / 100) * strongest(t, kills, (d) => fall(d, f.lengthMs)) : 0;

/** Exposure, white balance, contrast and fade in one step, as nothing is cut off between them: `c * slope + intercept`. */
export function levels({ colour: c }: Effects): { slope: Rgb; intercept: number } {
  const gain = 2 ** (c.exposure / 2.2);
  const white = [1 + (0.2 * c.temperature) / 100, 1 - (0.1 * c.tint) / 100, 1 - (0.2 * c.temperature) / 100];
  const contrast = 1 + c.contrast / 100;
  const lift = (0.25 * c.fade) / 100;
  return {
    slope: white.map((w) => gain * w * contrast * (1 - lift)) as Rgb,
    intercept: lift + 0.5 * (1 - contrast) * (1 - lift),
  };
}

const LUMA: Rgb = [0.2126, 0.7152, 0.0722];

/** The rows of the matrix that keeps the luma and scales the colour. */
export function saturation({ colour: c }: Effects): Rgb[] {
  const s = c.saturation / 100;
  return [0, 1, 2].map((row) => LUMA.map((l, column) => l * (1 - s) + (row === column ? s : 0)) as Rgb);
}

/** One pixel through all of the colour effect. The browser does the same with filters. */
export function colour(effects: Effects, pixel: Rgb): Rgb {
  if (!effects.colour.on) return pixel;
  const { slope, intercept } = levels(effects);
  const c = pixel.map((v, i) => clamp(v * slope[i] + intercept));
  return saturation(effects).map((row) => clamp(row[0] * c[0] + row[1] * c[1] + row[2] * c[2])) as Rgb;
}

/** What the picture is multiplied by, `r` from the centre; 1 is in the corners. */
export function vignette({ vignette: v }: Effects, r: number): number {
  if (!v.on) return 1;
  const inner = 0.95 * (1 - v.size / 100);
  return 1 - (v.amount / 100) * smooth((r - inner) / (1 - inner));
}

/** A CSS gradient cannot do `smooth`, but straight lines between this many points look the same. */
const STOPS = 16;

export function vignetteGradient(effects: Effects): string {
  const inner = 0.95 * (1 - effects.vignette.size / 100);
  const stops = Array.from({ length: STOPS + 1 }, (_, i) => {
    const r = inner + ((1 - inner) * i) / STOPS;
    return `rgb(0 0 0 / ${(1 - vignette(effects, r)).toFixed(4)}) ${(r * 100).toFixed(2)}%`;
  });
  return `radial-gradient(ellipse farthest-corner, ${stops.join(', ')})`;
}

const SHAPES: Record<Shape, number | null> = { original: null, vertical: 9 / 16, portrait: 4 / 5, square: 1 };

/** The width that stays of a video, in its own pixels. */
export function cropWidth(shape: Shape, width: number, height: number): number {
  const ratio = SHAPES[shape];
  return ratio === null ? width : 2 * Math.floor(Math.min(width, 2 * Math.round((height * ratio) / 2)) / 2);
}
