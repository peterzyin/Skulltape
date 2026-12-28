<script lang="ts">
  // A small keyboard and mouse: a click hides a key or shows it again. While single keys are moved, it picks one.
  import { app } from '../../lib/app.svelte';
  import type { KeyAction } from '../../lib/bindings/KeyAction';
  import { ACTION_NAMES, boxes, COMMON, labelOf, type KeyBox } from '../../lib/effects/keys';
  import { rounded } from '../../lib/effects/keycap';
  import { DEFAULTS } from '../../lib/effects/table';

  const look = app.look;
  const keys = $derived(look.values.keys);
  /** Every key, in the rows that are set, but where nobody moved any. */
  const all = $derived(boxes({ ...DEFAULTS.keys, topOffset: keys.topOffset, bottomOffset: keys.bottomOffset, hidden: [] }));
  const right = $derived(Math.max(...all.map((k) => k.x + k.w)));
  const left = $derived(Math.min(0, ...all.map((k) => k.x)));
  const log = $derived(look.recorded?.log ?? COMMON);

  const shape = ({ x, y, w, h, part }: KeyBox) => {
    const [q, r] = [0.16, 0.8];
    const corners = { key: [q, q, q, q], left: [r, q, q, q], right: [q, r, q, q], body: [q, q, r, r] }[part] as [number, number, number, number];
    return rounded(x + 0.04, y + 0.04, w - 0.08, h - 0.08, corners);
  };

  function press(action: KeyAction) {
    if (look.movingKeys && !keys.hidden.includes(action)) look.movedKey = action === 'altFire' && keys.mouse === 'mouse' ? 'fire' : action;
    else look.hideKey(action, !keys.hidden.includes(action));
  }
</script>

<svg viewBox="{left} 0 {right - left} 3" role="group" aria-label="Keys to show">
  {#each all as k (k.action ?? 'body')}
    {#if k.action}
      {const action = $derived(k.action!)}
      {const shown = $derived(!keys.hidden.includes(action))}
      <!-- svelte-ignore a11y_interactive_supports_focus -->
      <g
        class={['key', { off: !shown, chosen: look.movingKeys && look.movedKey === action }]}
        role="switch"
        tabindex="0"
        aria-checked={shown}
        aria-label={ACTION_NAMES[action]}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => press(action)}
        onkeydown={(e) => {
          if (e.key !== 'Enter' && e.key !== ' ') return;
          e.preventDefault();
          e.stopPropagation();
          press(action);
        }}
      >
        <title>{ACTION_NAMES[action]}: {shown ? 'shown' : 'hidden'}</title>
        <path d={shape(k)} />
        {#if k.part === 'key'}<text x={k.x + k.w / 2} y={k.y + 0.63}>{labelOf(DEFAULTS.keys, log, action)}</text>{/if}
      </g>
    {:else}
      <path class="body" d={shape(k)} />
    {/if}
  {/each}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    max-height: 120px;
    margin: 2px 0 8px;
    overflow: visible;
  }

  .key {
    cursor: pointer;
  }

  path {
    fill: var(--raised);
    stroke: var(--rail);
    stroke-width: 0.03;
  }

  .key:hover path {
    fill: var(--raised-hover);
    stroke: var(--knob);
  }

  .body {
    fill: var(--hover);
  }

  text {
    fill: var(--text-strong);
    font-size: 0.36px;
    font-weight: 500;
    text-anchor: middle;
  }

  .off path {
    fill: none;
    stroke: var(--dim);
    stroke-dasharray: 0.12 0.09;
  }

  .off text {
    fill: var(--dim);
  }

  .chosen path {
    stroke: var(--value);
    stroke-width: 0.07;
  }

  .key:focus-visible {
    outline: none;
  }

  .key:focus-visible path {
    stroke: var(--value);
    stroke-width: 0.09;
  }
</style>
