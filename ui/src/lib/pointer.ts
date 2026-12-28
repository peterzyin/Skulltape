/** Follows the pointer from press to release, wherever it goes. `done` gets false when it was interrupted. */
export function follow(e: PointerEvent, move: (e: PointerEvent) => void, done: (released: boolean) => void = () => {}) {
  const node = e.currentTarget as HTMLElement;
  const abort = new AbortController();
  const { signal } = abort;
  const stop = (released: boolean) => () => (abort.abort(), done(released));
  node.setPointerCapture(e.pointerId);
  node.addEventListener('pointermove', move, { signal });
  node.addEventListener('pointerup', stop(true), { signal });
  node.addEventListener('pointercancel', stop(false), { signal });
}

/** A press that moves less than this is a click. */
export const CLICK_PX = 5;
