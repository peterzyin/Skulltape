/** Undo and redo for one clip. A drag, or quick changes of the same value, are one step. */
const MERGE_MS = 600;
const MOST = 100;

export class History<T> {
  #undo: T[] = [];
  #redo: T[] = [];
  #last: { what: string; at: number; open: boolean } | null = null;

  get canUndo() {
    return this.#undo.length > 0;
  }

  get canRedo() {
    return this.#redo.length > 0;
  }

  /** Before `what` changes. With `open`, more of the same change follows, however late, until `close`. */
  add(before: T, what: string, open = false, now = performance.now()) {
    const last = this.#last;
    const same = last?.what === what && (last.open || now - last.at < MERGE_MS);
    if (!same) this.#undo = [...this.#undo.slice(1 - MOST), before];
    this.#redo = [];
    this.#last = { what, at: now, open };
  }

  /** The drag is over. */
  close(now = performance.now()) {
    if (this.#last) this.#last = { ...this.#last, at: now, open: false };
  }

  /** Forgets the last step if it ended where it began, as a cancelled drag does. */
  dropIf(unchanged: (before: T) => boolean) {
    if (!this.canUndo || !unchanged(this.#undo.at(-1)!)) return;
    this.#undo.pop();
    this.#last = null;
  }

  /** What to go back to. */
  undo(now: T): T {
    this.#last = null;
    this.#redo.push(now);
    return this.#undo.pop()!;
  }

  redo(now: T): T {
    this.#last = null;
    this.#undo.push(now);
    return this.#redo.pop()!;
  }

  clear() {
    this.#undo = [];
    this.#redo = [];
    this.#last = null;
  }
}
