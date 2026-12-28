<script lang="ts">
  // One clip in the timeline: all of its file, with what the trim leaves out in the dark.
  import { app } from '../lib/app.svelte';
  import { carry } from '../lib/carry.svelte';
  import { clipTitle } from '../lib/format';
  import { openMenu, timelineMenu } from '../lib/menus.svelte';
  import { stretches } from '../lib/player/parts';
  import { follow } from '../lib/pointer';
  import Axis from './Axis.svelte';
  import Handle from './Handle.svelte';
  import Lane from './Lane.svelte';

  let { cut, height = $bindable() }: { cut: boolean; height: number } = $props();

  let axis = $state<HTMLElement>();
  const duration = $derived(app.totalMs);
  const ready = $derived(app.playerState.phase === 'ready');
  const percent = (ms: number) => (duration ? Math.min(100, (ms / duration) * 100) : 0);

  const kills = $derived(
    (ready ? (app.clip?.kills ?? []) : []).map((kill, i) => ({ time: app.kills[i], kill })).filter(({ time }) => time >= 0 && time <= duration),
  );

  /** Motion blur that is there and that is missing, until all of it is there. */
  const blur = $derived(
    ready && app.motion.done < 1
      ? stretches(app.motion.parts, app.motion.ready)
          .map((s) => ({ ...s, startMs: Math.max(s.startMs, app.range.startMs), endMs: Math.min(s.endMs, app.range.endMs) }))
          .filter((s) => s.startMs < s.endMs)
      : [],
  );

  const at = (e: PointerEvent) => {
    const box = axis!.getBoundingClientRect();
    return ((e.clientX - box.left) / box.width) * duration;
  };

  function grab(e: PointerEvent, end: 'startMs' | 'endMs') {
    // The handle is wider than its line: keep the distance to where it was grabbed.
    const off = at(e) - app.range[end];
    const move = (m: PointerEvent) => app.moveRange(end, at(m) - off);
    follow(e, move);
    move(e);
  }

  const HANDLES = [
    { end: 'startMs', label: 'Start of the clip' },
    { end: 'endMs', label: 'End of the clip' },
  ] as const;
</script>

{#snippet bar()}
  {#each blur as { startMs, endMs, ready }, i (i)}
    <div class={['blur-bar', { ready }]} style:left="{percent(startMs)}%" style:width="{percent(endMs) - percent(startMs)}%"></div>
  {/each}
{/snippet}

<Axis {duration} {ready} {kills} {bar} gap={carry.gap && duration} bind:node={axis} menu={(e, ms) => app.clip && openMenu(e, clipTitle(app.clip), timelineMenu(ms))}>
  <div class="lanes" bind:clientHeight={height}>
    {#each app.tracks as track (track)}
      <Lane {track} />
    {/each}
  </div>
  {#if ready}
    <div class="cut" style:left="0" style:width="{percent(app.range.startMs)}%"></div>
    <div class="cut" style:right="0" style:width="{100 - percent(app.range.endMs)}%"></div>
    {#each HANDLES as { end, label } (end)}
      <Handle
        {end}
        {label}
        left={percent(app.range[end])}
        value={app.range[end]}
        max={duration}
        set={cut}
        grab={(e) => grab(e, end)}
        nudge={(ms) => app.moveRange(end, app.range[end] + ms)}
      />
    {/each}
  {/if}
</Axis>

<style>
  .lanes {
    /* Counts the gap below the last lane. */
    display: flow-root;
  }

  .cut {
    position: absolute;
    top: var(--ruler);
    bottom: 0;
    background: color-mix(in srgb, var(--panel) 78%, transparent);
    pointer-events: none;
  }

  :global(.fullscreen) .lanes {
    display: none;
  }
</style>
