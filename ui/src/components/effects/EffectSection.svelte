<script lang="ts">
  import { app } from '../../lib/app.svelte';
  import { isOn, valuesOf, type Section } from '../../lib/effects/table';
  import Icon from '../Icon.svelte';
  import Label from '../Label.svelte';
  import Toggle from '../Toggle.svelte';
  import ParamRow from './ParamRow.svelte';

  let { section }: { section: Section } = $props();

  const id = $derived(`fx-${section.key}`);
  const on = $derived(section.switch ? isOn(app.look.values, section.key) : app.look.isChanged(section));
  /** Why it can do nothing in this clip. An effect that can be always on needs no kill. */
  const missing = $derived.by(() => {
    if (section.at_kills && !app.clip?.kills.length && !('always' in valuesOf(app.look.values, section.key))) return 'No kills';
    return '';
  });
  const open = $derived(!missing && app.look.isOpen(section.key));
</script>

<section class={{ on: on && !missing }} aria-label={section.name}>
  <header>
    <button type="button" class="fold" aria-expanded={open} aria-controls="{id}-values" disabled={!!missing} onclick={() => app.look.fold(section.key, !open)}>
      <span class={['arrow', { open }]}><Icon name="right" /></span>
      <Label id="{id}-on" heading text={section.name} hint={section.hint} />
    </button>
    {#if missing}
      <span class="missing">{missing}</span>
    {:else}
      {#if open && app.look.isChanged(section)}
        <button type="button" class="icon-button" title="Reset {section.name}" aria-label="Reset {section.name}" onclick={() => app.look.resetSection(section)}>
          <Icon name="undo" />
        </button>
      {/if}
      {#if section.switch}
        <Toggle id="{id}-on" {on} label={section.name} describedby={section.hint ? `${id}-on-hint` : undefined} change={(on) => app.look.switch(section.key, on)} />
      {/if}
    {/if}
  </header>
  {#if open}
    <div class={['values', { off: section.switch && !on }]} id="{id}-values">
      {#each section.values as param (param.key)}
        <ParamRow {section} {param} />
      {/each}
    </div>
  {/if}
</section>

<style>
  section {
    border-bottom: 1px solid var(--line);
  }

  header {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding-right: 12px;
  }

  .fold {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 2px;
    height: 100%;
    min-width: 0;
    padding-left: 8px;
    color: var(--text-2);
  }

  .fold:disabled {
    opacity: 0.55;
  }

  .fold :global(.label) {
    margin: 0;
  }

  .fold:hover:not(:disabled) {
    color: var(--text-top);
  }

  .on .fold {
    color: var(--text-strong);
    font-weight: 500;
  }

  .fold:focus-visible {
    outline-offset: -2px;
  }

  .arrow {
    color: var(--dim);
    transition: transform 80ms;
  }

  .arrow.open {
    transform: rotate(90deg);
  }

  .missing {
    color: var(--dim);
  }

  .values {
    padding: 0 12px 10px 26px;
  }

  .values.off {
    opacity: 0.55;
  }
</style>
