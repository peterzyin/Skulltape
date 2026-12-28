import type { Clip } from './bindings/Clip';
import type { ClipPatch } from './bindings/ClipPatch';

/** Collects quick edits, so that dragging a slider saves once. Waits until nothing changed for a moment. */
export class Saver {
  #pending = new Map<string, ClipPatch>();
  /** On their way to the backend, oldest first. */
  #sent = new Set<{ id: string; patch: ClipPatch }>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #save: (id: string, patch: ClipPatch) => Promise<unknown>;

  constructor(save: (id: string, patch: ClipPatch) => Promise<unknown>) {
    this.#save = save;
  }

  add(id: string, patch: ClipPatch) {
    this.#pending.set(id, { ...this.#pending.get(id), ...patch });
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), 400);
  }

  async flush() {
    clearTimeout(this.#timer);
    const edits = [...this.#pending].map(([id, patch]) => ({ id, patch }));
    this.#pending.clear();
    await Promise.all(
      edits.map(async (edit) => {
        this.#sent.add(edit);
        try {
          await this.#save(edit.id, edit.patch);
        } finally {
          this.#sent.delete(edit);
        }
      }),
    );
  }

  forget(id: string) {
    this.#pending.delete(id);
  }

  /** A clip fresh from the backend may not know the edits still waiting here or on their way. */
  apply(clip: Clip): Clip {
    const sent = [...this.#sent].filter((e) => e.id === clip.id).map((e) => e.patch);
    return Object.assign({ ...clip }, ...sent, this.#pending.get(clip.id));
  }
}
