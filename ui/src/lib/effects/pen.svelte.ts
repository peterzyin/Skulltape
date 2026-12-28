// Measures the fonts of the key overlay. They load when they are first used, and then everything is measured again.
import './keyfonts.css';
import type { KeyFont } from '../bindings/KeyFont';
import type { KeyWeight } from '../bindings/KeyWeight';
import type { Pen } from './keycap';

/** Inter has the letters that another font lacks. */
export const familyOf = (font: KeyFont) => `'Keys ${font}', 'Keys inter'`;
export const WEIGHTS: Record<KeyWeight, number> = { medium: 500, bold: 700 };

const SIZE = 200;
const canvas = document.createElement('canvas').getContext('2d')!;
canvas.fontKerning = 'none';
const loaded = $state<Record<string, boolean>>({});
const asked = new Set<string>();

export function penOf(font: KeyFont, weight: KeyWeight): Pen {
  const name = `${WEIGHTS[weight]} ${SIZE}px ${familyOf(font)}`;
  if (!loaded[name] && !asked.has(name)) {
    asked.add(name);
    document.fonts.load(name, 'Hф').then(() => (loaded[name] = true));
  }
  const measure = (text: string) => {
    canvas.font = name;
    return canvas.measureText(text);
  };
  return { capital: measure('H').actualBoundingBoxAscent / SIZE, width: (text) => measure(text).width / SIZE };
}
