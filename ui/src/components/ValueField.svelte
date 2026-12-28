<script lang="ts">
  // A number that is dragged to change it, or typed after a double-click or Enter.
  import { tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { dragValue } from '../lib/drag';
  import { fineStep, formatNumber, formatValue, parseValue, tidy, type Scale } from '../lib/numbers';

  let { value, scale, label, disabled = false, change, done, reset }: {
    value: number;
    scale: Scale;
    label: string;
    disabled?: boolean;
    /** `more` while a drag goes on. */
    change: (value: number, more: boolean) => void;
    done?: () => void;
    reset: () => void;
  } = $props();

  let field = $state<HTMLElement>();
  let typing = $state(false);
  let clipId: string | undefined;
  let byKey = false;

  function type(withKey: boolean) {
    typing = true;
    byKey = withKey;
    clipId = app.clip?.id;
  }

  async function finish(text: string | null, back: boolean) {
    if (!typing) return;
    typing = false;
    // Another clip was opened meanwhile, for example by an agent.
    if (app.clip?.id !== clipId) return;
    const typed = text === null ? null : parseValue(text, scale);
    if (typed !== null) change(typed, false);
    await tick();
    if (back) field?.focus();
  }

  function drag(e: PointerEvent) {
    const before = value;
    dragValue(e, scale, { value, change: (to) => change(to, true), cancel: () => change(before, true), done });
  }

  function onkeydown(e: KeyboardEvent) {
    if (disabled || e.ctrlKey || e.altKey) return;
    const step = e.shiftKey ? fineStep(scale.step) : scale.step;
    const go = (to: number) => () => change(tidy(to, scale), false);
    const keys: Record<string, () => void> = {
      ArrowUp: go(value + step),
      ArrowRight: go(value + step),
      ArrowDown: go(value - step),
      ArrowLeft: go(value - step),
      Home: go(scale.min),
      End: go(scale.max),
      Delete: reset,
      Backspace: reset,
      Enter: () => type(true),
    };
    if (!keys[e.key]) return;
    e.preventDefault();
    keys[e.key]();
  }

  function select(node: HTMLInputElement) {
    node.focus();
    node.select();
    // Buttons do not take the focus. A click on another clip must not carry the text over to it.
    const away = (e: PointerEvent) => e.target !== node && node.blur();
    window.addEventListener('pointerdown', away, true);
    return () => window.removeEventListener('pointerdown', away, true);
  }
</script>

{#if typing}
  <input
    class="field"
    type="text"
    value={formatNumber(value, scale.step)}
    aria-label={label}
    {@attach select}
    onblur={(e) => finish(e.currentTarget.value, false)}
    onkeydown={(e) => {
      if (e.key !== 'Enter' && e.key !== 'Escape') return;
      e.preventDefault();
      void finish(e.key === 'Enter' ? e.currentTarget.value : null, byKey);
    }}
  />
{:else}
  <!-- A click does not take the focus: the arrow keys and Delete belong to the clips. -->
  <div
    bind:this={field}
    class="value"
    role="spinbutton"
    tabindex={disabled ? -1 : 0}
    title={disabled ? undefined : 'Drag to change, double-click to type'}
    aria-label={label}
    aria-disabled={disabled}
    aria-valuemin={scale.min}
    aria-valuemax={scale.max}
    aria-valuenow={value}
    aria-valuetext={formatValue(value, scale)}
    onpointerdown={(e) => !disabled && drag(e)}
    onmousedown={(e) => e.preventDefault()}
    ondblclick={() => !disabled && type(false)}
    {onkeydown}
  >
    {formatValue(value, scale)}
  </div>
{/if}

<style>
  .value {
    padding: 1px 0;
    border-radius: 3px;
    color: var(--value);
    text-align: right;
    white-space: nowrap;
    cursor: ew-resize;
    touch-action: none;
  }

  .value[aria-disabled='true'] {
    opacity: 0.4;
    cursor: default;
  }

  .value:hover:not([aria-disabled='true']) {
    color: color-mix(in srgb, var(--value) 60%, var(--text-top));
  }

  input {
    width: 100%;
    height: 20px;
    padding: 0 4px;
    border-radius: 3px;
    color: var(--value);
    text-align: right;
  }
</style>
