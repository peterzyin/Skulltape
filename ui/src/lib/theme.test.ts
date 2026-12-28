import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { contrast, CUSTOM, THEMES, themeOf, themeVars } from './theme';

const css = readFileSync(new URL('../app.css', import.meta.url), 'utf8');
const root = css.slice(0, css.indexOf('\n}'));

/** A spread over all colours, and the greys in the middle, where neither black nor white is easy to read. */
const steps = ['00', '40', '80', 'c0', 'ff'];
const colours = [...steps.flatMap((r) => steps.flatMap((g) => steps.map((b) => `#${r}${g}${b}`))), '#707070', '#757575', '#777777', '#7a7a7a'];

const channels = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const distance = (a: string, b: string) => channels(a).reduce((sum, n, i) => sum + Math.abs(n - channels(b)[i]), 0);

describe('themes', () => {
  it('finds the colours of a setting', () => {
    const customTheme = { background: '#010203', accent: '#040506' };
    expect(themeOf({ theme: 'Paper', customTheme })).toEqual(THEMES.find((t) => t.name === 'Paper')!.theme);
    expect(themeOf({ theme: CUSTOM, customTheme })).toEqual(customTheme);
    expect(themeOf({ theme: 'of a newer version', customTheme })).toEqual(THEMES[0].theme);
  });

  it('sets every colour that the window uses, and no other', () => {
    const used = [...root.matchAll(/^\s+(--[\w-]+): #/gm)].map((m) => m[1]);
    expect(Object.keys(themeVars(THEMES[1].theme)).filter((name) => name !== 'color-scheme').sort()).toEqual(used.sort());
  });

  it('works out nearly the colours that the standard theme has', () => {
    const vars = themeVars(THEMES[0].theme);
    for (const [, name, value] of root.matchAll(/^\s+(--[\w-]+): (#[0-9a-f]{6});/gm)) expect(contrast(vars[name], value), name).toBeLessThan(1.4);
  });

  it('can be read, whatever is chosen', () => {
    for (const background of colours) {
      for (const accent of colours) {
        const v = themeVars({ background, accent });
        const about = `${background} ${accent}`;
        const least = (text: string, on: string, ratio: number) => expect(contrast(v[text], v[on]), `${about} ${text} on ${on}`).toBeGreaterThanOrEqual(ratio);
        least('--text', '--panel', 4.4);
        least('--text-2', '--panel', 4.4);
        least('--value', '--panel', 4.4);
        least('--red-text', '--panel', 4.4);
        least('--on-accent', '--accent', 2.95);
        least('--accent', '--panel', 1.6);
        least('--text-strong', '--selected', 3.6);
        // Another hue is enough here.
        expect(distance(v['--selected'], v['--panel']), about).toBeGreaterThan(12);
      }
    }
    // Thousands of pairs, which takes a busy PC more than the usual 5 seconds.
  }, 60_000);
});
