<script lang="ts">
  // One key, in units. What it is made of comes from lib/effects/keycap.ts.
  import type { Keys } from '../../lib/bindings/Keys';
  import type { KeyBox } from '../../lib/effects/keys';
  import { css, paints, placed } from '../../lib/effects/keycap';
  import { familyOf, penOf, WEIGHTS } from '../../lib/effects/pen.svelte';

  let { keys, box, label, level = 0 }: { keys: Keys; box: KeyBox; label: string; level?: number } = $props();

  const all = $derived(paints(keys, box, label, level, penOf(keys.font, keys.weight)));
</script>

<g transform="matrix({placed(keys, box, level).map((v) => v.toFixed(5)).join(' ')})">
  {#each all as paint (paint.id)}
    {#if 'd' in paint}
      <path d={paint.d} fill={css(paint.colour)} fill-rule="evenodd" fill-opacity={paint.opacity} style:filter={paint.blur ? `blur(${paint.blur}px)` : null} />
    {:else}
      {const { text, size, x, y, spacing } = $derived(paint.writing)}
      <text
        {x}
        {y}
        font-family={familyOf(keys.font)}
        font-weight={WEIGHTS[keys.weight]}
        font-size={size}
        letter-spacing={spacing}
        fill={css(paint.colour)}
        fill-opacity={paint.opacity}
        style:filter={paint.blur ? `blur(${paint.blur}px)` : null}>{text}</text
      >
    {/if}
  {/each}
</g>

<style>
  text {
    font-kerning: none;
    font-variant-numeric: normal;
    text-rendering: geometricPrecision;
    white-space: pre;
  }
</style>
