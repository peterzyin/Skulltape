<script lang="ts">
  // Many clips in the timeline, one after another. Their ends can be dragged, and their titles, to another place.
  import { app } from '../lib/app.svelte';
  import { carry } from '../lib/carry.svelte';
  import { clipLabel, clipTitle, killCount, killsTitle, length, TRACK_NAMES } from '../lib/format';
  import { openMenu, partMenu } from '../lib/menus.svelte';
  import { gapAt, type Block } from '../lib/montage';
  import { stretches } from '../lib/player/parts';
  import { CLICK_PX, follow } from '../lib/pointer';
  import Axis from './Axis.svelte';
  import Handle from './Handle.svelte';
  import Wave from './Wave.svelte';

  let { height = $bindable() }: { height: number } = $props();

  const { reel } = app;
  let axis = $state<HTMLElement>();

  /** While an end is dragged, the scale stays, and so does the end that is not dragged. */
  let trimming = $state.raw<{ id: number; end: 'startMs' | 'endMs'; total: number; from: number } | null>(null);
  /** The clip that is being moved, and where it would go. */
  let moving = $state.raw<{ id: number; gap: number } | null>(null);

  const total = $derived(trimming?.total ?? reel.widthMs);
  const percent = (ms: number) => (total ? (ms / total) * 100 : 0);
  /** How far a dragged start is from where it was: from there on, everything stands still on the screen. */
  const shift = $derived.by(() => {
    const block = trimming?.end === 'startMs' && reel.blocks.find((b) => b.part.id === trimming!.id);
    return block ? { from: block.at, ms: block.span.startMs - trimming!.from } : { from: 0, ms: 0 };
  });
  const place = (at: number) => at + (at >= shift.from ? shift.ms : 0);

  const gap = $derived(moving?.gap ?? carry.gap);
  const edge = $derived(gap === null ? null : (reel.blocks[gap]?.at ?? reel.totalMs));

  /** Motion blur of the clip under the playhead, until all of it is there. */
  const blur = $derived.by(() => {
    const { block } = reel;
    if (!block || app.motion.done >= 1) return [];
    return stretches(app.motion.parts, app.motion.ready)
      .map((s) => ({ ...s, startMs: Math.max(s.startMs, block.span.startMs), endMs: Math.min(s.endMs, block.span.endMs) }))
      .filter((s) => s.startMs < s.endMs)
      .map((s) => ({ ...s, at: place(block.at) + s.startMs - block.span.startMs }));
  });

  const at = (e: PointerEvent) => {
    const box = axis!.getBoundingClientRect();
    return ((e.clientX - box.left) / box.width) * total;
  };

  function grab(e: PointerEvent, { part, span }: Block, end: 'startMs' | 'endMs') {
    trimming = { id: part.id, end, total: reel.widthMs, from: span[end] };
    const [from, start] = [at(e), span[end]];
    follow(
      e,
      (m) => app.movePart(part.id, end, start + at(m) - from, true),
      () => {
        trimming = null;
        reel.settle();
      },
    );
  }

  function carryBlock(e: PointerEvent, block: Block) {
    e.stopPropagation();
    if (e.button !== 0) return;
    const { id } = block.part;
    const x = e.clientX;
    follow(
      e,
      (m) => {
        if (moving || Math.abs(m.clientX - x) >= CLICK_PX) moving = { id, gap: gapAt(reel.blocks, at(m)) };
      },
      (released) => {
        const { gap } = moving ?? {};
        moving = null;
        if (gap === undefined) app.seekTo(block.at);
        else if (released) app.arrange(() => reel.move(id, gap));
      },
    );
  }

  function menu(e: MouseEvent, ms: number) {
    const block = reel.blocks.findLast((b) => b.at <= ms);
    // Not in the room for more clips, beside a single one.
    if (block && ms <= block.at + block.ms) openMenu(e, clipTitle(block.clip), partMenu(block, block.span.startMs + ms - block.at));
  }

  const HANDLES = [
    { end: 'startMs', label: 'Start of' },
    { end: 'endMs', label: 'End of' },
  ] as const;
</script>

{#snippet bar()}
  {#each blur as { at, startMs, endMs, ready }, i (i)}
    <div class={['blur-bar', { ready }]} style:left="{percent(at)}%" style:width="{percent(endMs - startMs)}%"></div>
  {/each}
{/snippet}

<Axis duration={total} ready kills={trimming ? [] : reel.kills} {bar} gap={edge} bind:node={axis} {menu}>
  <div class="blocks">
    <!-- Only as high as the lanes, for the splitter above. -->
    <div class="room" style:height="calc(var(--lane) * {app.tracks.length})" bind:clientHeight={height}></div>
    {#each reel.blocks as block, i (block.part.id)}
      {const { part, clip, span, ms } = $derived(block)}
      {const title = $derived(clipLabel(clip))}
      <div
        class={['block', { current: i === reel.index, moving: moving?.id === part.id }]}
        style:left="{percent(place(block.at))}%"
        style:width="{percent(ms)}%"
      >
        <!-- Ctrl and the arrow keys move it too, see commands.ts. -->
        <button type="button" class="title" title="{title}, {length(ms)}" aria-current={i === reel.index} onpointerdown={(e) => carryBlock(e, block)} onclick={(e) => e.detail === 0 && app.seekTo(block.at)}>
          <b>{killsTitle(killCount(clip))}</b>
          {clipTitle(clip)}
        </button>
        {#each app.tracks as track (track)}
          {const sound = $derived(reel.sound(clip))}
          {const wave = $derived(sound?.tracks.find((w) => w.track === track))}
          {const mix = $derived(part.mix.find((m) => m.track === track))}
          <div class={['lane', track, { off: !mix?.on || !wave, silent: wave?.silent }]}>
            <Wave
              {track}
              peaks={wave && !wave.silent ? wave.peaks : null}
              on={mix?.on ?? true}
              gain={mix?.gain ?? 1}
              from={span.startMs / clip.durationMs}
              to={span.endMs / clip.durationMs}
            />
            {#if sound?.missing.includes(track)}<span>The {TRACK_NAMES[track]} sound could not be loaded</span>{/if}
          </div>
        {/each}
        {#each HANDLES as { end, label } (end)}
          <Handle
            {end}
            label="{label} {title}"
            left={end === 'startMs' ? 0 : 100}
            value={span[end]}
            max={clip.durationMs}
            set={i === reel.index}
            grab={(e) => grab(e, block, end)}
            nudge={(ms) => app.movePart(part.id, end, span[end] + ms)}
          />
        {/each}
      </div>
    {/each}
    {#if reel.blocks.length === 1}
      <div class="more" style:left="{percent(place(0) + reel.totalMs)}%">Drag more clips here</div>
    {/if}
  </div>
</Axis>

<style>
  .blocks {
    position: relative;
    padding-top: var(--title);
    /* An end dragged outwards. The handles at both ends may stand out. */
    overflow: clip;
    overflow-clip-margin: 8px;
  }

  .block {
    --handle-top: 0;
    --handle-inset: 0;
    position: absolute;
    top: 0;
    bottom: 0;
    padding: 0 1px;
  }

  .block.current {
    z-index: 1;
  }

  .block.moving {
    opacity: 0.45;
  }

  /* Out of the way where two clips meet: each handle stays inside its own clip. */
  .block > :global(.handle) {
    width: 9px;
    margin-left: 0;
  }

  .block > :global(.handle.endMs) {
    margin-left: -9px;
  }

  .block > :global(.handle)::before {
    left: 0;
    right: 0;
    border-color: transparent;
  }

  .block > :global(.handle.startMs)::before {
    right: 4px;
  }

  .block > :global(.handle.endMs)::before {
    left: 4px;
  }

  .block > :global(.handle:hover)::before,
  .block > :global(.handle:focus-visible)::before,
  .block > :global(.handle.set)::before {
    border-color: var(--text-top);
  }

  .title {
    display: block;
    width: 100%;
    height: var(--title);
    padding: 0 10px;
    overflow: hidden;
    background: var(--raised);
    color: var(--text-2);
    text-align: left;
    white-space: nowrap;
    cursor: grab;
    touch-action: none;
  }

  .title b {
    margin-right: 4px;
    color: var(--text-strong);
    font-weight: 600;
  }

  .title:hover {
    background: var(--raised-hover);
  }

  .title:active {
    cursor: grabbing;
  }

  .current .title {
    background: var(--selected);
    color: var(--selected-text);
  }

  .title:focus-visible {
    outline-offset: -2px;
  }

  .lane {
    position: relative;
    height: calc(var(--lane) - 2px);
    margin-bottom: 2px;
  }

  .lane span {
    position: absolute;
    inset: 0;
    padding: 0 10px;
    overflow: hidden;
    line-height: calc(var(--lane) - 2px);
    color: var(--text-2);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .game {
    background: var(--lane-game);
  }

  .voice {
    background: var(--lane-voice);
  }

  .mic {
    background: var(--lane-mic);
  }

  .lane.off {
    background: var(--lane-off);
  }

  .lane.silent {
    background: var(--lane-none);
  }

  .more {
    position: absolute;
    inset: 0 0 2px;
    display: grid;
    place-items: center;
    margin-left: 6px;
    border: 1px dashed var(--rail);
    border-radius: 4px;
    color: var(--text-2);
    text-align: center;
    pointer-events: none;
  }

  :global(.fullscreen) .blocks {
    display: none;
  }
</style>
