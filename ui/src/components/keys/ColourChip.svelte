<script lang="ts">
  // One colour of the keys with its opacity. A click opens what changes them.
  import { app } from '../../lib/app.svelte';
  import type { Effects } from '../../lib/bindings/Effects';
  import type { Param, Section, Value } from '../../lib/effects/table';
  import ParamRow from '../effects/ParamRow.svelte';

  let { section, colour, opacity, auto, label, resting }: {
    section: Section;
    colour: Param;
    opacity: Param;
    /** Chooses black or white by itself. */
    auto?: Param;
    label: string;
    resting: Effects;
  } = $props();

  const SWATCHES = [
    '#ffffff', '#c9ced6', '#7d8ba0', '#2a2f3a', '#0b0d10', '#efeae0', '#8d6e4c', '#ff4d4d',
    '#ff6a3d', '#ffd12e', '#6be36b', '#2ed3c6', '#4da3ff', '#2f6bdf', '#b768ff', '#ff7ac2',
  ];

  const look = app.look;
  const values = $derived(look.values.keys as unknown as Record<string, Value>);
  const now = $derived(values[colour.key] as string);
  const seen = $derived(values[opacity.key] as number);
  const own = $derived(!auto || values[auto.key] === false);

  let root = $state<HTMLElement>();
  let button = $state<HTMLElement>();
  let open = $state(false);

  /** A colour that nobody would see is meant to be seen. */
  function set(to: string, more = false) {
    look.patch('keys', { [colour.key]: to, ...(seen < 1 && { [opacity.key]: 100 }), ...(auto && { [auto.key]: false }) }, `keys.${colour.key}`, more);
  }

  /** `#6be36b`, `6be36b` or `#6e6`. */
  function type(input: HTMLInputElement) {
    const hex = /^\s*#?([0-9a-f]{3}|[0-9a-f]{6})\s*$/i.exec(input.value)?.[1].toLowerCase();
    if (hex) set(`#${hex.length === 3 ? [...hex].map((c) => c + c).join('') : hex}`);
    input.value = now;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || !open) return;
    e.preventDefault();
    e.stopPropagation();
    open = false;
    button!.focus();
  }
</script>

<svelte:window onpointerdowncapture={(e) => open && !root!.contains(e.target as Node) && (open = false)} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="chip" bind:this={root} {onkeydown}>
  <button type="button" bind:this={button} aria-expanded={open} aria-label={label} onclick={() => (open = !open)}>
    <i style:--c={own ? now : 'transparent'} style:--o="{seen}%"></i>{seen < 0.5 ? 'None' : own ? `${Number(seen.toFixed(1))}%` : 'Auto'}
  </button>
  {#if open}
    <div class="popup" role="group" aria-label={label}>
      <div class="swatches">
        {#each SWATCHES as swatch (swatch)}
          <button type="button" aria-label={swatch} title={swatch} aria-pressed={own && swatch === now} style:background={swatch} onclick={() => set(swatch)}></button>
        {/each}
      </div>
      <div class="custom">
        <input type="color" value={now} aria-label="{label}: any colour" oninput={(e) => set(e.currentTarget.value, true)} onchange={() => look.settle()} />
        <input
          class="field"
          type="text"
          value={now}
          maxlength="9"
          spellcheck="false"
          aria-label="{label}: colour code"
          onchange={(e) => type(e.currentTarget)}
          onkeydown={(e) => e.key === 'Enter' && type(e.currentTarget)}
        />
      </div>
      <ParamRow {section} param={opacity} text="Opacity" {resting} />
      {#if auto}<ParamRow {section} param={auto} {resting} />{/if}
    </div>
  {/if}
</div>

<style>
  .chip {
    anchor-name: --chip;
    anchor-scope: --chip;
  }

  .chip > button {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    height: 24px;
    padding: 0 7px 0 4px;
    border: 1px solid var(--field-line);
    border-radius: 4px;
    background: var(--input);
    color: var(--icon);
    font: 11px var(--mono);
  }

  .chip > button:hover,
  .chip > button[aria-expanded='true'] {
    border-color: var(--value);
  }

  /* The checks show how much is seen through. */
  i {
    width: 16px;
    height: 16px;
    border: 1px solid #8886;
    border-radius: 3px;
    background:
      linear-gradient(color-mix(in srgb, var(--c) var(--o), transparent) 0 100%),
      repeating-conic-gradient(#777 0 25%, #bbb 0 50%) 0 / 8px 8px;
  }

  .popup {
    /* Fixed, so that the scrolling panel does not cut it off. */
    position: fixed;
    position-anchor: --chip;
    position-try-fallbacks: flip-block;
    top: anchor(bottom);
    right: 12px;
    width: 250px;
    margin: 4px 0;
    padding: 10px;
    box-shadow: 0 8px 24px #0008;
  }

  .swatches {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 5px;
  }

  .swatches button {
    height: 21px;
    border: 1px solid #8886;
    border-radius: 4px;
  }

  .swatches button[aria-pressed='true'] {
    outline: 2px solid var(--value);
    outline-offset: 1px;
  }

  .custom {
    display: flex;
    gap: 8px;
    margin: 10px 0 6px;
  }

  input {
    height: 22px;
  }

  input[type='text'] {
    width: 86px;
    padding: 0 6px;
    font: 12px var(--mono);
  }

  input[type='color'] {
    flex: 1;
    appearance: none;
    padding: 0;
    border: 1px solid var(--rail);
    border-radius: 4px;
    background: none;
  }

  input[type='color']::-webkit-color-swatch-wrapper {
    padding: 0;
  }

  input[type='color']::-webkit-color-swatch {
    border: 0;
    border-radius: 3px;
  }
</style>
