<script lang="ts">
  // The time axis: ruler, kills and playhead over whatever stands in the timeline.
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import type { Kill } from '../lib/bindings/Kill';
  import { length, timecode } from '../lib/format';
  import { ICONS } from '../lib/icons';
  import { beforeKill, spread } from '../lib/player/logic';
  import { follow } from '../lib/pointer';
  import { killTitle } from '../lib/weapons';
  import GameIcon from './GameIcon.svelte';

  let { duration, ready, kills, gap = null, node = $bindable(), menu, bar, children }: {
    /** What the whole width stands for, in ms. */
    duration: number;
    ready: boolean;
    kills: { time: number; kill: Kill }[];
    /** Where something that is dragged would go, in ms. */
    gap?: number | null;
    node?: HTMLElement;
    /** On a right-click at this time, in ms. */
    menu: (e: MouseEvent, ms: number) => void;
    /** At the lower edge of the ruler. */
    bar?: Snippet;
    children: Snippet;
  } = $props();

  let width = $state(0);
  const percent = (ms: number) => (duration ? Math.min(100, (ms / duration) * 100) : 0);

  const marks = $derived(kills.map(({ time, kill }) => ({ time, name: killTitle(kill), headshot: kill.headshot })));
  /** Where the skulls stand, in px. Each has a line at the exact time below it. */
  const spots = $derived(spread(marks.map((k) => (k.time / duration) * width), 18, width));

  /** Labels at least 70 px apart, on round times. */
  const step = $derived([1, 2, 5, 10, 15, 30, 60, 120].find((s) => (s * 1000 * width) / duration >= 70) ?? 300);
  const labels = $derived(ready && width ? Array.from({ length: Math.floor(duration / step / 1000) + 1 }, (_, i) => i * step) : []);
  const ticks = $derived(labels.flatMap((s) => Array.from({ length: 5 }, (_, i) => (s + (i * step) / 5) * 1000)).filter((t) => t <= duration));

  function at(e: MouseEvent) {
    const box = node!.getBoundingClientRect();
    return ((e.clientX - box.left) / box.width) * duration;
  }

  function scrub(e: PointerEvent) {
    if (e.button !== 0 || !ready) return;
    const to = (m: PointerEvent) => app.seekTo(at(m));
    app.startScrub();
    follow(e, to, () => app.endScrub());
    to(e);
  }
</script>

<!-- Arrow keys seek, see MainWindow.svelte. -->
<div class="strip" role="presentation" onpointerdown={scrub} oncontextmenu={(e) => !app.fullscreen && menu(e, Math.max(0, Math.min(duration, at(e))))}>
  <div class="axis" bind:this={node} bind:clientWidth={width}>
    <div class="ruler">
      {@render bar?.()}
      {#each ticks as t (t)}
        <i class={{ long: t % (step * 1000) === 0 }} style:left="{percent(t)}%"></i>
      {/each}
      {#each labels as s (s)}
        <span class={{ last: percent(s * 1000) > 97 }} style:left="{percent(s * 1000)}%">{length(s * 1000)}</span>
      {/each}
      <!-- By position: one grenade can make two kills at the same time. -->
      {#each marks as { time, name, headshot }, i (i)}
        <i class="moment" style:left="{percent(time)}%"></i>
        <button
          type="button"
          class="kill"
          style:left="{spots[i]}px"
          title="{name}, {timecode(time)}"
          aria-label="Kill: {name}, {timecode(time)}"
          onpointerdown={(e) => e.stopPropagation()}
          onclick={() => app.seekTo(beforeKill(time))}
        >
          <GameIcon url={ICONS[headshot ? 'kill_headshot' : 'kill']} height={16} />
        </button>
      {/each}
    </div>
    {@render children()}
    {#if gap !== null}<div class="gap" style:left="{percent(gap)}%"></div>{/if}
    {#if ready}
      <div class="playhead" style:left="{percent(app.now)}%">
        <svg width="11" height="17" viewBox="0 0 11 17" aria-hidden="true"><path d="M0 1q0-1 1-1h9q1 0 1 1v11l-5.5 5L0 12z" /></svg>
      </div>
    {/if}
  </div>
</div>

<style>
  .strip {
    grid-area: 1 / 2 / 3 / 3;
    padding: 0 12px 8px 8px;
    touch-action: none;
  }

  .axis {
    position: relative;
    height: 100%;
  }

  .ruler {
    position: relative;
    height: var(--ruler);
    border-bottom: 1px solid var(--line);
  }

  .ruler i {
    position: absolute;
    bottom: 0;
    width: 1px;
    height: 4px;
    background: var(--rail);
  }

  .ruler i.long {
    height: 8px;
    background: var(--dim);
  }

  .ruler span {
    position: absolute;
    bottom: 7px;
    /* Over the lines of the kills, and beside the playhead when that is on the same moment. */
    z-index: 1;
    margin-left: 6px;
    padding: 0 2px;
    background: var(--panel);
    color: var(--text-2);
    font-size: 11px;
    line-height: 14px;
  }

  .ruler span.last {
    transform: translateX(-100%);
    margin-left: -6px;
  }

  .kill {
    position: absolute;
    top: 0;
    z-index: 3;
    display: grid;
    place-items: center;
    width: 24px;
    height: 20px;
    margin-left: -12px;
    border-radius: 3px;
    color: #e2574f;
  }

  .kill:hover,
  .kill:focus-visible {
    z-index: 5;
    background: #000000a6;
    color: #ff9189;
  }

  .ruler .moment {
    top: 20px;
    height: auto;
    background: #e2574f;
  }

  .gap {
    position: absolute;
    top: var(--ruler);
    bottom: 0;
    z-index: 5;
    width: 3px;
    margin-left: -1.5px;
    background: var(--amber);
    pointer-events: none;
  }

  .playhead {
    position: absolute;
    top: 25px;
    bottom: 0;
    z-index: 4;
    width: 1px;
    background: var(--playhead);
    pointer-events: none;
  }

  .playhead svg {
    position: absolute;
    left: -5px;
    fill: var(--playhead);
  }

  :global(.fullscreen) > .strip {
    padding: 0 12px 6px;
  }
</style>
