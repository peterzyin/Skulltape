// The sizes the user gave the parts of the window, without a browser.
import type { PanelId } from './panels';

/** In px. `null` follows the window. */
export type Sizes = {
  /** Width of the clip list. */
  list: number | null;
  /** Width of the sidebar. */
  panel: number | null;
  /** Height of one track in the timeline. */
  lane: number | null;
};
export type Saved = Sizes & {
  /** The sidebar is shown. */
  open: boolean;
  /** Its tab, also while it is closed. */
  tab: PanelId;
};

export const NO_SIZES: Sizes = { list: null, panel: null, lane: null };

/** Smaller cuts off what is inside. The window also keeps room for the picture, see MainWindow.svelte. */
export const LIMITS = {
  list: { min: 240, max: 560 },
  panel: { min: 260, max: 560 },
  lane: { min: 28, max: 120 },
  /** Width of the picture and what is below it. */
  stage: { min: 400 },
} as const;

export const fit = (value: number, { min, max }: { min: number; max: number }) => Math.round(Math.max(min, Math.min(max, value)));

/** What was saved, without anything that is not valid. */
export function readLayout(json: string | null, panels: readonly PanelId[]): Saved {
  let saved: Partial<Record<keyof Saved, unknown>> = {};
  try {
    saved = { ...JSON.parse(json ?? '{}') };
  } catch {
    // Starts anew.
  }
  const size = (key: keyof Sizes) => {
    const value = saved[key];
    return typeof value === 'number' && Number.isFinite(value) ? fit(value, LIMITS[key]) : null;
  };
  return { list: size('list'), panel: size('panel'), lane: size('lane'), open: saved.open === true, tab: panels.find((id) => id === saved.tab) ?? panels[0] };
}
