<script lang="ts">
  // The gap between two parts of the window. Dragging it changes the size of one of them.
  let { axis, label, size, min, max, grows, change, reset }: {
    /** `x` moves sideways, `y` up and down. */
    axis: 'x' | 'y';
    label: string;
    /** As it is now, in px. */
    size: number;
    min: number;
    max: number;
    /** 1 when moving right or down makes it larger, else -1. */
    grows: 1 | -1;
    change: (px: number) => void;
    reset: () => void;
  } = $props();

  let dragging = $state(false);

  const position = (e: PointerEvent) => (axis === 'x' ? e.clientX : e.clientY);
  const set = (px: number) => change(Math.max(min, Math.min(max, px)));

  function grab(e: PointerEvent) {
    if (e.button !== 0) return;
    const node = e.currentTarget as HTMLElement;
    const from = position(e);
    const before = size;
    const abort = new AbortController();
    const { signal } = abort;
    const stop = () => {
      abort.abort();
      dragging = false;
    };
    node.setPointerCapture(e.pointerId);
    dragging = true;
    // A click alone changes nothing: the size would no longer follow the window.
    node.addEventListener('pointermove', (m) => position(m) !== from && set(before + (position(m) - from) * grows), { signal });
    node.addEventListener('lostpointercapture', stop, { signal });
  }

  function onkeydown(e: KeyboardEvent) {
    const [less, more] = axis === 'x' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
    const direction = e.key === less ? -1 : e.key === more ? 1 : 0;
    if (!direction) return;
    e.preventDefault();
    set(size + direction * grows * 12);
  }
</script>

<!-- The mouse does not give it the focus, or the arrow keys would no longer move through clips and time. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a separator that moves is a control) -->
<div
  class={['splitter', axis, { dragging }]}
  role="separator"
  tabindex="0"
  aria-label={label}
  aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
  aria-valuenow={Math.round(size)}
  aria-valuemin={min}
  aria-valuemax={Math.round(max)}
  onpointerdown={grab}
  onmousedown={(e) => e.preventDefault()}
  ondblclick={reset}
  {onkeydown}
></div>

<style>
  .splitter {
    position: relative;
    z-index: 6;
    flex: none;
    touch-action: none;
  }

  .x {
    cursor: ew-resize;
  }

  .y {
    height: 3px;
    cursor: ns-resize;
  }

  /* Wider than it looks, so that it is easy to hit. */
  .splitter::before {
    content: '';
    position: absolute;
    inset: 0 -3px;
  }

  .y::before {
    inset: -3px 0;
  }

  .splitter:hover,
  .splitter:focus-visible,
  .dragging {
    outline: none;
    background: var(--accent);
    transition: background 80ms 60ms;
  }
</style>
