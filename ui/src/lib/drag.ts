// Dragging a number to change it. The mouse pointer is hidden, so no edge of the screen stops the drag.
import { dragStep, settle, type Scale } from './numbers';

/** The value while the mouse moves, `null` until it has moved far enough to mean a drag. */
export function follow(value: number, scale: Scale) {
  const { min, max } = scale;
  const inside = (n: number) => Math.max(min, Math.min(max, n));
  // An empty field has no number.
  let raw = inside(Number.isFinite(value) ? value : min);
  let axis: 'x' | 'y' | null = null;
  let x = 0;
  let y = 0;
  return (dx: number, dy: number, fine: boolean): number | null => {
    if (!axis) {
      x += dx;
      y += dy;
      // A hand is not still during a double-click.
      if (Math.max(Math.abs(x), Math.abs(y)) < 3) return null;
      axis = Math.abs(x) >= Math.abs(y) ? 'x' : 'y';
      [dx, dy] = [x, y];
    }
    raw = inside(raw + dragStep(scale, axis === 'x' ? dx : -dy, fine));
    return settle(raw, scale, fine);
  };
}

type Drag = {
  value: number;
  change: (value: number) => void;
  /** Puts back what was there before. */
  cancel: () => void;
  /** The drag is over, cancelled or not. */
  done?: () => void;
};

/** Call it when the mouse is pressed on a number: right or up raises it, left or down lowers it. */
export function dragValue(e: PointerEvent, scale: Scale, { value, change, cancel, done }: Drag) {
  if (e.button !== 0) return;
  const node = e.currentTarget as HTMLElement;
  const move = follow(value, scale);
  const abort = new AbortController();
  // On the window: the mouse leaves the element, which may also go away.
  const options = { signal: abort.signal, capture: true };
  let last = { x: e.clientX, y: e.clientY };
  /** `over` after Escape, while the button is still down. */
  let state = 'pressed' as 'pressed' | 'dragging' | 'over';
  let locked = false;
  let lost = false;
  let firstLocked = true;

  const unlock = () => {
    if (document.pointerLockElement === node) document.exitPointerLock();
  };

  function start() {
    state = 'dragging';
    // Nothing else may go on listening, and the arrow keys belong to the timeline again.
    (document.activeElement as HTMLElement | null)?.blur();
    document.documentElement.classList.add('dragging-value');
    if (e.pointerType !== 'mouse') return;
    // Without the lock, the drag goes on with the hidden pointer.
    node.requestPointerLock().then(
      () => {
        if (state === 'dragging') locked = true;
        else unlock();
      },
      () => {},
    );
  }

  function end(back: boolean) {
    if (state !== 'dragging') return;
    state = 'over';
    document.documentElement.classList.remove('dragging-value');
    unlock();
    ignoreClick();
    // An element that is gone may have belonged to another clip.
    if (back && node.isConnected) cancel();
    done?.();
  }

  function release(back: boolean) {
    abort.abort();
    end(back);
  }

  function onmove(m: PointerEvent) {
    if (m.pointerId !== e.pointerId) return;
    if (!node.isConnected) return release(false);
    if (!(m.buttons & 1)) return release(lost);
    const inLock = document.pointerLockElement === node;
    const [dx, dy] = inLock ? [m.movementX, m.movementY] : [m.clientX - last.x, m.clientY - last.y];
    last = { x: m.clientX, y: m.clientY };
    if (inLock && firstLocked) {
      firstLocked = false;
      // Windows may report how far the lock itself moved the pointer.
      if (Math.hypot(dx, dy) > 100) return;
    }
    if (state === 'over' || lost) return;
    const to = move(dx, dy, m.shiftKey);
    if (to === null) return;
    if (state === 'pressed') start();
    change(to);
  }

  const onup = (u: PointerEvent) => u.pointerId === e.pointerId && release(lost);

  function onkeydown(k: KeyboardEvent) {
    if (k.key !== 'Escape' || state === 'pressed') return;
    // Or it would also close the window.
    k.preventDefault();
    k.stopImmediatePropagation();
    end(true);
  }

  /** The browser takes the lock away on Escape, but also when another window comes to the front. */
  function onlockchange() {
    if (!locked || document.pointerLockElement === node) return;
    locked = false;
    lost = true;
    // The window may learn a moment later that it is no longer in front.
    setTimeout(() => end(document.hasFocus()), 50);
  }

  window.addEventListener('pointermove', onmove, options);
  window.addEventListener('pointerup', onup, options);
  window.addEventListener('pointercancel', onup, options);
  window.addEventListener('keydown', onkeydown, options);
  window.addEventListener('blur', (b) => b.target === window && release(false), options);
  document.addEventListener('pointerlockchange', onlockchange, options);
}

/** Letting go also clicks, and a quick press after that makes a double-click. Neither is meant. */
function ignoreClick() {
  const abort = new AbortController();
  const options = { signal: abort.signal, capture: true };
  const from = performance.now();
  let pressed = false;
  const ignore = (e: MouseEvent) => {
    // The keyboard clicks too, with no count.
    if (e.detail === 0 || (pressed && e.type === 'click')) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  window.addEventListener('click', ignore, options);
  window.addEventListener('dblclick', ignore, options);
  window.addEventListener(
    'pointerdown',
    () => {
      pressed = true;
      if (performance.now() - from > 500) abort.abort();
    },
    options,
  );
}
