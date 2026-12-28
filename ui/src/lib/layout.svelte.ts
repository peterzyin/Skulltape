// How the main window is divided, and what the sidebar shows. Kept on this PC.
import { fit, LIMITS, NO_SIZES, readLayout, type Saved, type Sizes } from './layout';
import { PANEL_IDS, type PanelId } from './panels';

export class Layout {
  #saved = $state.raw<Saved>(readLayout(localStorage.getItem('layout'), PANEL_IDS));

  /** True once the user has moved something. */
  changed = $derived(this.#saved.list !== null || this.#saved.panel !== null || this.#saved.lane !== null);

  get sizes(): Sizes {
    return this.#saved;
  }

  get open(): boolean {
    return this.#saved.open;
  }

  get tab(): PanelId {
    return this.#saved.tab;
  }

  resize(part: keyof Sizes, px: number | null) {
    this.#save({ [part]: px === null ? null : fit(px, LIMITS[part]) });
  }

  /** The sizes only: a sidebar in use stays open. */
  reset() {
    this.#save(NO_SIZES);
  }

  toggle() {
    this.#save({ open: !this.open });
  }

  show(tab: PanelId) {
    this.#save({ open: true, tab });
  }

  #save(change: Partial<Saved>) {
    this.#saved = { ...this.#saved, ...change };
    localStorage.setItem('layout', JSON.stringify(this.#saved));
  }
}
