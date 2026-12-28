// Every effect and value, as crates/types/src/effects.rs describes them.
import type { Effects } from '../bindings/Effects';
import type { KeyMove } from '../bindings/KeyMove';
import type { Keys } from '../bindings/Keys';
import table from '../bindings/effects.json';

type Named = { key: string; name: string; hint: string };
export type NumberParam = Named & {
  kind: 'number';
  min: number;
  max: number;
  step: number;
  unit: string;
  /** The value that changes nothing: `strength` moves the value towards or away from it. */
  neutral: number | null;
};
type ChoiceParam = Named & { kind: 'choice'; options: [string, string][] };
export type Param = NumberParam | ChoiceParam | (Named & { kind: 'switch' | 'colour' | 'keys' | 'moves' });
export type SectionKey = keyof Effects;
export type Section = Omit<Named, 'key'> & {
  key: SectionKey;
  /** Has a switch, `on`. */
  switch: boolean;
  at_kills: boolean;
  values: Param[];
};
export type Value = number | string | boolean | string[] | KeyMove[];

type Table = {
  sections: Section[];
  defaults: Effects;
  /** What our presets leave alone. */
  keyLayout: (keyof Keys)[];
  keyMoves: { most: number; wider: [number, number] };
};

/** The table is written from 32-bit numbers: 0.05 comes as 0.05000000074505806. */
const exact = (_: string, value: unknown) => (typeof value === 'number' ? Number(value.toPrecision(6)) : value);

export const { sections: SECTIONS, defaults: DEFAULTS, keyLayout: KEY_LAYOUT, keyMoves: KEY_MOVES } = JSON.parse(JSON.stringify(table), exact) as Table;

/** One section, with its values by name. */
export const valuesOf = (effects: Effects, section: SectionKey) => effects[section] as Record<string, Value>;

export const isOn = (effects: Effects, section: SectionKey) => valuesOf(effects, section).on === true;

export const withValue = (effects: Effects, section: SectionKey, key: string, value: Value): Effects => ({
  ...effects,
  [section]: { ...effects[section], [key]: value },
});

/** Numbers come back from the backend with 32 bits. */
function equal(a: unknown, b: unknown): boolean {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) < 1e-3;
  if (a === b || typeof a !== 'object' || typeof b !== 'object' || !a || !b) return a === b;
  const [x, y] = [Object.entries(a), Object.entries(b)];
  return x.length === y.length && x.every(([key, value]) => equal(value, (b as Record<string, unknown>)[key]));
}

export function sameSection(a: Effects, b: Effects, section: SectionKey): boolean {
  const [x, y] = [valuesOf(a, section), valuesOf(b, section)];
  return Object.keys(valuesOf(DEFAULTS, section)).every((key) => equal(x[key], y[key]));
}

export const sameEffects = (a: Effects | null, b: Effects | null) =>
  a === b || SECTIONS.every(({ key }) => sameSection(a ?? DEFAULTS, b ?? DEFAULTS, key));

/** The key overlay has a tab and presets of its own. */
export const withoutKeys = (effects: Effects | null): Effects | null => effects && { ...effects, keys: DEFAULTS.keys };

export const sameKeys = (a: Keys, b: Keys) => sameSection({ ...DEFAULTS, keys: a }, { ...DEFAULTS, keys: b }, 'keys');

/** Nothing is switched on, so there is nothing to draw. */
export const isPlain = (effects: Effects | null): boolean =>
  !effects || (!SECTIONS.some((s) => s.switch && isOn(effects, s.key)) && sameSection(effects, DEFAULTS, 'frame'));

const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(max, value));

/** The values to draw: inside their limits, with `strength` worked in. As `Effects::effective` in crates/types. */
export function effective(effects: Effects): Effects {
  const strength = clamp(effects.timing.strength, 0, 200) / 100;
  let result = effects;
  for (const { key: section, values } of SECTIONS) {
    for (const p of values) {
      if (p.kind !== 'number') continue;
      const value = valuesOf(effects, section)[p.key];
      const checked = clamp(typeof value === 'number' && Number.isFinite(value) ? value : (valuesOf(DEFAULTS, section)[p.key] as number), p.min, p.max);
      const scaled = p.neutral === null ? checked : clamp(p.neutral + (checked - p.neutral) * strength, p.min, p.max);
      if (scaled !== value) result = withValue(result, section, p.key, scaled);
    }
  }
  return withValue(result, 'timing', 'strength', 100);
}
