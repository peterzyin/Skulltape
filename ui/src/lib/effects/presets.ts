import type { Effects } from '../bindings/Effects';
import type { Preset } from '../bindings/Preset';
import { sameEffects } from './table';

/** The preset with these values. Of several, `chosen` counts first. */
export function matching(presets: Preset[], effects: Effects | null, chosen: string | null): Preset | null {
  if (sameEffects(effects, null)) return null;
  const same = presets.filter((p) => sameEffects(p.effects, effects));
  return same.find((p) => p.name === chosen) ?? same[0] ?? null;
}

/** Windows does not tell upper from lower case in file names. */
export const sameName = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

export const named = (presets: Preset[], name: string) => presets.find((p) => sameName(p.name, name)) ?? null;

/** `My look 2` for a copy of `My look`. */
export function freeName(presets: Preset[], base: string): string {
  if (!named(presets, base)) return base;
  const stem = base.replace(/ \d+$/, '');
  for (let n = 2; ; n++) if (!named(presets, `${stem} ${n}`)) return `${stem} ${n}`;
}
