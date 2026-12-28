<script lang="ts">
  // Moving single keys: the switch for it, and the exact place and width of the one that is chosen.
  import { app } from '../../lib/app.svelte';
  import type { KeyMove } from '../../lib/bindings/KeyMove';
  import { ACTION_NAMES, drawsMouse, moveOf, steady, withMove } from '../../lib/effects/keys';
  import { KEY_MOVES } from '../../lib/effects/table';
  import { formatValue } from '../../lib/numbers';
  import Slider from '../Slider.svelte';
  import ValueField from '../ValueField.svelte';

  const look = app.look;
  const keys = $derived(look.values.keys);
  const action = $derived(look.movingKeys && look.movedKey && !keys.hidden.includes(look.movedKey) ? look.movedKey : null);
  const move = $derived(action ? moveOf(keys, action) : null);
  const mouse = $derived(action === 'fire' && drawsMouse(keys));

  /** The slider goes as far as makes sense, the number as far as it can. */
  const ROWS = [
    { key: 'x', text: 'Across', near: 200, scale: { min: -KEY_MOVES.most, max: KEY_MOVES.most, step: 1, unit: '%', perPixel: 1 } },
    { key: 'y', text: 'Down', near: 200, scale: { min: -KEY_MOVES.most, max: KEY_MOVES.most, step: 1, unit: '%', perPixel: 1 } },
    { key: 'w', text: 'Wider', near: 200, scale: { min: KEY_MOVES.wider[0], max: KEY_MOVES.wider[1], step: 1, unit: '%', perPixel: 1 } },
  ] as const;

  function set(change: Partial<KeyMove>, more = false) {
    const { width, height } = look.picture;
    look.patch('keys', withMove(keys, { ...move!, ...change }, width, height), `keys.moved ${action} ${Object.keys(change)}`, more);
  }

  function putBack() {
    const { width, height } = look.picture;
    look.patch('keys', { moved: [], ...steady(keys, { ...keys, moved: [] }, width, height) }, 'keys.back');
  }
</script>

<div class="sub">
  <button type="button" class={['button', { on: look.movingKeys }]} aria-pressed={look.movingKeys} onclick={() => (look.movingKeys = !look.movingKeys)}>
    {look.movingKeys ? 'Done' : 'Move single keys'}
  </button>
  {#if keys.moved.length}<button type="button" class="link" onclick={putBack}>Put keys back</button>{/if}
</div>
{#if look.movingKeys}
  {#if action && move}
    <p class="name">{mouse ? 'Mouse' : ACTION_NAMES[action]}</p>
    {#each ROWS.filter((r) => r.key !== 'w' || !mouse) as { key, text, near, scale } (key)}
      <div class="row">
        <span>{text}</span>
        <Slider
          value={move[key]}
          min={Math.max(-near, scale.min)}
          max={Math.min(near, scale.max)}
          step={1}
          label={text}
          text={formatValue(move[key], scale)}
          change={(v) => set({ [key]: v }, true)}
          done={() => look.settle()}
        />
        {#key `${app.clip?.id} ${action}`}
          <ValueField value={move[key]} {scale} label={text} change={(v, more) => set({ [key]: v }, more)} done={() => look.settle()} reset={() => set({ [key]: 0 })} />
        {/key}
      </div>
    {/each}
  {:else}
    <p>Drag a key in the picture.</p>
  {/if}
{/if}

<style>
  .sub {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 6px;
  }

  .on {
    background: var(--selected);
    color: var(--text-top);
  }

  p {
    margin: 8px 0 2px;
    color: var(--text-2);
  }

  .name {
    color: var(--text-strong);
    font-weight: 500;
  }

  .row {
    display: grid;
    grid-template-columns: 78px minmax(0, 1fr) 54px;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    color: var(--icon);
  }
</style>
