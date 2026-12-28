// A theme is a background and an accent. The other colours of app.css follow from these two, and are moved
// until they can be read, so that no choice makes the window unusable.
import type { Settings } from './bindings/Settings';
import type { Theme } from './bindings/Theme';
import themes from './bindings/themes.json';

export const THEMES: { name: string; theme: Theme }[] = themes.map(({ name, ...theme }) => ({ name, theme }));
/** Stands for the user's own, as in crates/types/src/theme.rs. */
export const CUSTOM = 'Custom';
/** app.css has its colours, a little finer than they would be worked out here. */
const STANDARD = THEMES[0].theme;

export const themeOf = ({ theme, customTheme }: Pick<Settings, 'theme' | 'customTheme'>): Theme =>
  theme === CUSTOM ? customTheme : (THEMES.find((t) => t.name === theme)?.theme ?? STANDARD);

type Rgb = [number, number, number];
const read = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb;
const write = (c: Rgb) => `#${c.map((n) => Math.round(n).toString(16).padStart(2, '0')).join('')}`;
const mix = (a: Rgb, b: Rgb, t: number) => a.map((n, i) => n + (b[i] - n) * t) as Rgb;

/** As WCAG defines it. */
function luminance(c: Rgb): number {
  const [r, g, b] = c.map((n) => (n / 255 <= 0.04045 ? n / 255 / 12.92 : ((n / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrastOf(a: Rgb, b: Rgb): number {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

/** 1 for the same colour, 21 for black on white. Text needs about 4.5. */
export const contrast = (a: string, b: string) => contrastOf(read(a), read(b));

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
const TRACKS = { game: '#3fa3e6', voice: '#7dba45', mic: '#a574dc' };

export function themeVars(theme: Theme): Record<string, string> {
  const base = read(theme.background);
  const chosen = read(theme.accent);
  const dark = contrastOf(WHITE, base) >= contrastOf(BLACK, base);
  const ink = dark ? WHITE : BLACK;

  /** `colour`, moved towards the ink until it stands out this much from the background. */
  const readable = (colour: Rgb, least: number): Rgb => {
    let t = 0;
    while (t < 1 && contrastOf(mix(colour, ink, t), base) < least) t += 0.04;
    return mix(colour, ink, Math.min(t, 1));
  };
  const up = (t: number) => mix(base, ink, t);

  // A button in the colour of its panel would not be seen.
  const accent = readable(chosen, 1.7);
  const strong = readable(up(0.92), 7);
  const amber = readable(read(dark ? '#e0a63a' : '#8f5d00'), 4.5);
  /** The accent over the background, but never so much of it that the row cannot be read. */
  const row = (share: number): Rgb => {
    let t = share;
    /** On a grey in the middle, text is hard to read already without it. */
    const lost = () => {
      const under = mix(base, accent, t);
      return contrastOf(strong, under) < Math.min(5, contrastOf(strong, base) * 0.8) || contrastOf(amber, under) < 3;
    };
    while (t > 0.08 && lost()) t -= 0.02;
    return mix(base, accent, t);
  };

  const colours: Record<string, Rgb> = {
    gap: mix(base, BLACK, dark ? 0.75 : 0.16),
    panel: base,
    raised: up(0.1),
    'raised-hover': up(0.155),
    hover: up(0.058),
    input: dark ? mix(base, BLACK, 0.5) : mix(base, WHITE, 0.8),
    line: up(0.1),
    'field-line': up(0.14),
    popup: up(0.04),
    'popup-line': up(0.177),

    text: readable(up(0.82), 6),
    'text-strong': strong,
    'text-top': ink,
    'text-2': readable(up(0.56), 4.5),
    dim: readable(up(0.4), 2.6),
    icon: readable(up(0.69), 4.5),
    knob: up(dark ? 0.757 : 0.6),
    rail: up(0.34),

    accent,
    'accent-hover': mix(accent, BLACK, 0.16),
    'on-accent': contrastOf(accent, WHITE) >= 3 ? WHITE : BLACK,
    value: readable(chosen, 5),
    playhead: readable(chosen, 4),
    selected: row(dark ? 0.42 : 0.24),
    picked: row(0.2),
    'selected-text': readable(up(0.72), 4.5),

    amber,
    red: readable(read(dark ? '#d2473f' : '#c93b33'), 3),
    'red-text': readable(read(dark ? '#ec7b74' : '#b9302a'), 4.5),
    'green-text': readable(read(dark ? '#74c069' : '#1c7430'), 4.5),

    'lane-off': up(0.062),
    'lane-none': up(0.02),
  };
  for (const [track, hex] of Object.entries(TRACKS)) {
    colours[`lane-${track}`] = mix(base, read(hex), dark ? 0.32 : 0.28);
    colours[`wave-${track}`] = mix(read(hex), ink, dark ? 0.3 : 0.4);
  }
  return { ...Object.fromEntries(Object.entries(colours).map(([name, c]) => [`--${name}`, write(c)])), 'color-scheme': dark ? 'dark' : 'light' };
}

/** For the root of a page, or a part of it that shows another theme. */
export function dress(style: CSSStyleDeclaration, theme: Theme) {
  const standard = theme.background === STANDARD.background && theme.accent === STANDARD.accent;
  for (const [name, value] of Object.entries(themeVars(theme))) {
    if (standard) style.removeProperty(name);
    else style.setProperty(name, value);
  }
}
