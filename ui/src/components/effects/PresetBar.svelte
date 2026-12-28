<script lang="ts">
  // The list of looks, and beside it the clip without its look and what can be done with one.
  import { app } from '../../lib/app.svelte';
  import type { Preset } from '../../lib/bindings/Preset';
  import CommandButton from '../CommandButton.svelte';
  import Dropdown from '../Dropdown.svelte';
  import type { Entry } from '../Menu.svelte';
  import Icon from '../Icon.svelte';
  import PresetMenu from './PresetMenu.svelte';

  const look = app.look;
  const shelf = look.presets;

  const current = $derived(look.changed ? (shelf.used?.name ?? 'Custom') : 'Presets');

  const entry = (preset: Preset): Entry => ({
    label: preset.name,
    checked: shelf.used === preset,
    enter: () => look.try(preset.effects),
    run: () => shelf.use(preset),
  });
  const list = $derived.by<(Entry | '-')[]>(() => {
    const own = shelf.all.filter((p) => !p.builtIn);
    return [
      { label: 'None', checked: !look.changed, enter: () => look.try(null), run: () => look.apply(null) },
      '-',
      ...shelf.all.filter((p) => p.builtIn).map(entry),
      ...(own.length ? ['-' as const, ...own.map(entry)] : []),
    ];
  });
</script>

<div class="bar">
  <Dropdown
    label="Presets"
    look="field presets"
    entries={list}
    disabled={!app.clip}
    onopen={() => {
      shelf.read();
      // So that pointing at a preset shows it.
      look.compare = false;
    }}
    onclose={() => (look.tried = null)}
  >
    <span class={{ none: !look.changed }}>{current}</span>
    <Icon name="down" />
  </Dropdown>
  <CommandButton id="compare" icon="compare" />
  <PresetMenu {shelf} changed={look.changed} kept="Clips that use it keep their effects." />
</div>

<style>
  .bar {
    display: flex;
    gap: 4px;
    padding: 8px 8px 8px 12px;
    border-bottom: 1px solid var(--line);
  }

  .bar > :global(.dropdown:first-child) {
    flex: 1;
  }

  .bar > :global([aria-pressed='true']) {
    background: var(--raised);
    color: var(--value);
  }

  .bar :global(.presets) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    width: 100%;
    padding: 0 6px 0 9px;
    text-align: left;
  }

  .bar > :global(.dropdown:first-child .popup) {
    width: 100%;
  }

  .bar span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .none {
    color: var(--text-2);
  }
</style>
