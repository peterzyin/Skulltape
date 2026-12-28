<script lang="ts">
  // One value of an effect: its name, its control and what it is set to. A double-click sets it back.
  import { app } from '../../lib/app.svelte';
  import type { Effects } from '../../lib/bindings/Effects';
  import { formatValue } from '../../lib/numbers';
  import { DEFAULTS, valuesOf, type Param, type Section, type Value } from '../../lib/effects/table';
  import Label from '../Label.svelte';
  import Slider from '../Slider.svelte';
  import Toggle from '../Toggle.svelte';
  import ValueField from '../ValueField.svelte';
  import Segments from './Segments.svelte';

  let { section, param, text = param.name, resting = DEFAULTS }: {
    section: Section;
    param: Param;
    /** Another name, where the place says the rest. */
    text?: string;
    /** What a double-click goes back to. */
    resting?: Effects;
  } = $props();

  const id = $derived(`fx-${section.key}-${param.key}`);
  const value = $derived(valuesOf(app.look.values, section.key)[param.key]);
  /** Names such as "Amount" say too little without the effect. */
  const name = $derived(`${section.name}: ${param.name}`);
  const describedby = $derived(param.hint ? `${id}-hint` : undefined);

  const set = (value: Value, more = false) => app.look.set(section.key, param.key, value, more);
  const done = () => app.look.settle();
  const reset = () => set(valuesOf(resting, section.key)[param.key]);

  /** Beside each other only where they fit. */
  const short = (options: [string, string][]) => options.length <= 4 && options.map(([, name]) => name).join('').length <= 18;
</script>

<div class="row">
  <!-- A click on the name of a switch turns it, but must not put a ring around a slider. -->
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events (Delete on the value does the same) -->
  <span class="name" onclick={(e) => param.kind === 'number' && e.preventDefault()} ondblclick={reset}><Label {id} {text} hint={param.hint} /></span>
  {#if param.kind === 'number'}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <span class="slider" ondblclick={reset}>
      <Slider
        {id}
        value={value as number}
        min={param.min}
        max={param.max}
        step={param.step}
        label={name}
        text={formatValue(value as number, param)}
        {describedby}
        change={(v) => set(v, true)}
        {done}
      />
    </span>
    <!-- A new one for each clip, so that a drag ends with its clip. -->
    {#key app.clip?.id}
      <ValueField value={value as number} scale={param} label={name} change={set} {done} {reset} />
    {/key}
  {:else if param.kind === 'switch'}
    <span class="end"><Toggle {id} on={value as boolean} label={name} {describedby} change={(on) => set(on)} /></span>
  {:else if param.kind === 'colour'}
    <span class="colour">
      <input
        {id}
        type="color"
        value={value as string}
        aria-label={name}
        aria-describedby={describedby}
        oninput={(e) => set(e.currentTarget.value, true)}
        onchange={done}
      />
    </span>
  {:else if param.kind !== 'choice'}
    <!-- The keys tab has more than a row for these. -->
  {:else if short(param.options)}
    <span class="wide"><Segments options={param.options} value={value as string} label={name} change={(v) => set(v)} /></span>
  {:else}
    <select {id} class="field wide" aria-label={name} aria-describedby={describedby} value={value as string} onchange={(e) => set(e.currentTarget.value)}>
      {#each param.options as [option, text] (option)}<option value={option}>{text}</option>{/each}
    </select>
  {/if}
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: 78px minmax(0, 1fr) 54px;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }

  .name {
    color: var(--icon);
    white-space: nowrap;
  }

  .slider {
    display: flex;
  }

  .wide,
  .end,
  .colour {
    grid-column: 2 / 4;
  }

  .wide {
    margin: 2px 0;
  }

  .end,
  .colour {
    display: flex;
    justify-content: flex-end;
  }

  select {
    height: 22px;
    padding: 0 4px;
  }

  input[type='color'] {
    appearance: none;
    width: 34px;
    height: 18px;
    padding: 0;
    border: 1px solid var(--rail);
    border-radius: 3px;
    background: none;
  }

  input[type='color']:hover {
    border-color: var(--knob);
  }

  input[type='color']::-webkit-color-swatch-wrapper {
    padding: 0;
  }

  input[type='color']::-webkit-color-swatch {
    border: 0;
    border-radius: 2px;
  }
</style>
