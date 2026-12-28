<script lang="ts">
  // A number that is dragged to change it, or typed after a click.
  import { dragValue } from '../lib/drag';
  import type { Limits } from '../lib/settings';

  let { id, value = $bindable(), unit, limits, step = 1, perPixel = step / 5, problem, hint = false }: {
    id: string;
    /** Never null here: the row is hidden then. */
    value: number | null;
    unit: string;
    limits: Limits;
    step?: number;
    /** How much a drag of one pixel changes. */
    perPixel?: number;
    problem?: string;
    /** Its label explains it. */
    hint?: boolean;
  } = $props();

  const scale = $derived(limits.scale ?? 1);
  const shown = $derived((value ?? 0) / scale);

  const focused = (node: HTMLElement) => document.activeElement === node;

  function drag(e: PointerEvent & { currentTarget: HTMLInputElement }) {
    // The mouse selects text then.
    if (focused(e.currentTarget)) return;
    const before = value;
    dragValue(e, { min: limits.min, max: limits.max, step, perPixel, unit }, {
      value: shown,
      // Always whole steps, which is what the field accepts. With Shift they only come slower.
      change: (to) => (value = Math.round(Math.round(to / step) * step * scale)),
      cancel: () => (value = before),
    });
  }
</script>

<span>
  <!-- An empty field gives NaN, which the validation reports. -->
  <input
    {id}
    class="field"
    type="number"
    min={limits.min}
    max={limits.max}
    {step}
    value={shown}
    aria-invalid={!!problem}
    aria-describedby={[problem && `problem-${id}`, hint && `${id}-hint`].filter(Boolean).join(' ') || undefined}
    oninput={(e) => (value = Math.round(e.currentTarget.valueAsNumber * scale))}
    onpointerdown={drag}
    onmousedown={(e) => {
      // Only a click without a drag starts typing.
      if (e.button === 0 && !focused(e.currentTarget)) e.preventDefault();
    }}
    onclick={(e) => {
      if (focused(e.currentTarget)) return;
      e.currentTarget.focus();
      e.currentTarget.select();
    }}
  />
  <span class="unit">{unit}</span>
</span>

<style>
  span {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  input {
    width: 72px;
    text-align: right;
    color: var(--value);
    touch-action: none;
  }

  input:not(:focus) {
    cursor: ew-resize;
  }

  input::-webkit-inner-spin-button {
    display: none;
  }

  .unit {
    width: 32px;
    color: var(--text-2);
  }
</style>
