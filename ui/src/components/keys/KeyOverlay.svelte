<script lang="ts">
  // The recorded keys over the picture. See docs/EFFECTS.md, "Key overlay".
  import { app } from '../../lib/app.svelte';
  import type { Keys } from '../../lib/bindings/Keys';
  import { block, boxes, labelOf, light } from '../../lib/effects/keys';
  import Keycap from './Keycap.svelte';

  /** The size of the finished picture. */
  let { keys, width, height }: { keys: Keys; width: number; height: number } = $props();

  $effect(() => {
    if (app.clip?.keys) app.look.readKeys(app.clip.id);
  });

  const recorded = $derived(app.look.recorded);
  const all = $derived(boxes(keys));
  const place = $derived(block(keys, all, width, height));
  const at = $derived((app.playback?.startedAt ?? 0) + app.timeMs - keys.offsetMs);
  /** As one text, so that nothing is drawn again while nobody presses a key. */
  const lit = $derived(all.map((k) => (recorded && k.action ? light(recorded.pressed, k.action, at, keys.fadeMs).toFixed(2) : '0')).join(' '));
  const levels = $derived(lit.split(' ').map(Number));
  // Pressed keys glow over the others.
  const order = $derived(all.map((box, i) => ({ box, level: levels[i] ?? 0 })).sort((a, b) => a.level - b.level));
</script>

{#if recorded && place}
  {const { x, y, unit, middle } = $derived(place)}
  <svg
    aria-hidden="true"
    width="1"
    height="1"
    style:left="{x}px"
    style:top="{y}px"
    style:opacity={keys.opacity / 100}
    style:filter={keys.shadow ? `drop-shadow(0 ${(keys.shadowDrop / 100) * unit}px ${(keys.shadowSize / 100) * unit}px rgb(0 0 0 / ${keys.shadow}%))` : null}
  >
    <g transform="rotate({keys.turn}) scale({unit}) translate({-middle[0]} {-middle[1]})">
      {#each order as { box, level } (box.action ?? box.part)}
        <Keycap {keys} {box} {level} label={labelOf(keys, recorded.log, box.action)} />
      {/each}
    </g>
  </svg>
{/if}

<style>
  svg {
    position: absolute;
    overflow: visible;
    pointer-events: none;
  }
</style>
