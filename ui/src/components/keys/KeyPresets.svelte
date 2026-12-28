<script lang="ts">
  // The looks as small pictures, and what can be done with them.
  import { app } from '../../lib/app.svelte';
  import type { Preset } from '../../lib/bindings/Preset';
  import type { KeyBox } from '../../lib/effects/keys';
  import PresetMenu from '../effects/PresetMenu.svelte';
  import Keycap from './Keycap.svelte';

  const look = app.look;
  const shelf = look.keyPresets;

  $effect(() => shelf.read());

  /** The same four keys in every picture, so that they can be compared. */
  const KEYS: { box: KeyBox; label: string; level: number }[] = [
    { box: { action: 'left', part: 'key', x: 0.25, y: 1, w: 1, h: 1 }, label: 'A', level: 0 },
    { box: { action: 'back', part: 'key', x: 1.25, y: 1, w: 1, h: 1 }, label: 'S', level: 0 },
    { box: { action: 'right', part: 'key', x: 2.25, y: 1, w: 1, h: 1 }, label: 'D', level: 1 },
    { box: { action: 'forward', part: 'key', x: 1, y: 0, w: 1, h: 1 }, label: 'W', level: 1 },
  ];
  const cased = ({ effects }: Preset, label: string) => (effects.keys.case === 'upper' ? label.toUpperCase() : label);
  const now = $derived(shelf.used?.name ?? (shelf.chosen ? `${shelf.chosen}, changed` : 'Custom'));
</script>

<div class="presets" role="group" aria-label="Presets">
  {#each shelf.all as preset (`${preset.builtIn} ${preset.name}`)}
    {const { keys } = $derived(preset.effects)}
    <button type="button" aria-pressed={shelf.used === preset} title={preset.name} onclick={() => shelf.use(preset)}>
      <svg viewBox="-0.35 -0.35 4.2 2.7" aria-hidden="true">
        <g style:filter={keys.shadow ? `drop-shadow(0 ${keys.shadowDrop / 100}px ${keys.shadowSize / 100}px rgb(0 0 0 / ${keys.shadow}%))` : null}>
          {#each KEYS as { box, label, level } (label)}<Keycap {keys} {box} {level} label={cased(preset, label)} />{/each}
        </g>
      </svg>
      <span>{preset.name}</span>
    </button>
  {/each}
</div>
<div class="bar">
  <span class="now">{now}</span>
  <PresetMenu
    {shelf}
    changed
    kept="Clips that use it keep their keys."
    more={['-', { label: 'New clips start without keys', disabled: !app.settings?.newClipKeys, run: () => look.useForNewClips(null) }]}
  />
</div>

<style>
  .presets {
    display: grid;
    flex: none;
    grid-template-columns: repeat(auto-fill, minmax(66px, 1fr));
    gap: 6px;
    /* Three rows and a half: that there are more must show. */
    max-height: 262px;
    padding: 10px 12px 4px;
    overflow: hidden auto;
  }

  button {
    overflow: hidden;
    border: 1px solid var(--field-line);
    border-radius: 5px;
    background: var(--hover);
    color: var(--text-2);
    font-size: 11px;
  }

  button:hover {
    border-color: var(--dim);
    color: var(--text-top);
  }

  button[aria-pressed='true'] {
    border-color: var(--value);
    color: var(--text-top);
  }

  /* The ground is that of a map, not of the theme: it is what the keys will lie on. */
  svg {
    display: block;
    width: 100%;
    height: 46px;
    background: linear-gradient(160deg, #a8967a, #77694f 55%, #4e4638);
  }

  button span {
    display: block;
    overflow: hidden;
    height: 19px;
    padding: 0 4px;
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    padding: 0 8px 4px 12px;
    border-bottom: 1px solid var(--line);
  }

  .now {
    overflow: hidden;
    color: var(--text-2);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
