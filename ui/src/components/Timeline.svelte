<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { carry } from '../lib/carry.svelte';
  import { timecode } from '../lib/format';
  import { LIMITS } from '../lib/layout';
  import ClipMenu from './ClipMenu.svelte';
  import ClipStrip from './ClipStrip.svelte';
  import CommandButton from './CommandButton.svelte';
  import Icon from './Icon.svelte';
  import Lane from './Lane.svelte';
  import MontageStrip from './MontageStrip.svelte';
  import Splitter from './Splitter.svelte';

  /** Of all lanes together, in px. */
  let height = $state(0);
  let windowHeight = $state(0);

  const { reel } = app;
  const count = $derived(app.tracks.length);
  /** Lanes there is room for. Those that are shown share it, so that the picture does not jump from clip to clip. */
  const places = $derived(Math.max(count, app.recorded.length));
  /** Everything else in the window, with a picture that is still worth looking at. */
  const REST = 400;
  const tallest = $derived(Math.max(LIMITS.lane.min, Math.min(LIMITS.lane.max, (windowHeight - REST) / places)));
  const lane = $derived(app.layout.sizes.lane);
  const cut = $derived(app.extending !== null || (app.clip?.trim ?? null) !== null);
</script>

<svelte:window bind:innerHeight={windowHeight} />

{#if !app.fullscreen}
  <Splitter
    axis="y"
    label="Height of the timeline"
    size={height}
    min={LIMITS.lane.min * places}
    max={tallest * places}
    grows={-1}
    change={(px) => app.layout.resize('lane', px / places)}
    reset={() => app.layout.resize('lane', null)}
  />
{/if}
<section
  class={['timeline', { fullscreen: app.fullscreen, target: carry.gap !== null }]}
  style:--place={lane === null ? null : `${Math.floor(Math.min(lane, tallest))}px`}
  style:--share={places / count}
  aria-label="Timeline"
>
  <div class="corner">
    <CommandButton id="setStart" icon="in" />
    <CommandButton id="setEnd" icon="out" />
    {#if reel.montage}
      <CommandButton id="split" icon="split" />
      <ClipMenu />
    {:else if app.clip && !app.extending}
      <span class="extend">
        <CommandButton id="extend" icon="extend" look="plain" hint={app.clip.roundFile ? 'Make this clip longer' : 'The full round is no longer on disk'} />
      </span>
    {/if}
    {#if cut}
      <span class={['kept', { part: reel.montage }]} title="Length of the {app.extending ? 'new clip' : 'trimmed clip'}">{timecode(app.range.endMs - app.range.startMs)}</span>
      {#if !app.extending && !reel.montage}
        <button class="icon-button clear" title="Clear trim" aria-label="Clear trim" onclick={() => app.resetTrim()}><Icon name="close" /></button>
      {/if}
    {/if}
  </div>

  {#if reel.montage}
    <MontageStrip bind:height />
  {:else}
    <ClipStrip {cut} bind:height />
  {/if}

  <div class="heads">
    {#if reel.montage}
      <div class="which">
        Clip {reel.index + 1} of {reel.blocks.length}
        <CommandButton
          id="removePart"
          icon="trash"
          hint={reel.blocks.length > 1 ? `Remove this clip from the montage${app.picked.size ? '' : ' (Del)'}` : 'The only clip. Use Delete montage instead'}
        />
      </div>
    {/if}
    {#each app.tracks as track (track)}
      <Lane {track} head />
    {/each}
  </div>
</section>

<style>
  .timeline {
    --head: 236px;
    --ruler: 42px;
    --place: 34px;
    --lane: calc(var(--place) * var(--share));
    /* Of a clip in a montage. */
    --title: 20px;
    display: grid;
    grid-template: var(--ruler) auto / var(--head) minmax(0, 1fr);
    background: var(--panel);
  }

  .corner {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 6px 8px 0;
  }

  .kept {
    margin: 0 2px 0 4px;
    color: var(--value);
    font: 500 12px var(--mono);
  }

  .which {
    display: flex;
    align-items: center;
    gap: 4px;
    height: var(--title);
    padding-left: 12px;
    color: var(--text-2);
    line-height: var(--title);
  }

  .which :global(.icon-button) {
    height: 20px;
  }

  .target {
    outline: 2px solid var(--amber);
    outline-offset: -2px;
  }

  .heads {
    grid-area: 2 / 1;
    padding-bottom: 8px;
  }

  /* Drawn by both strips. */
  .timeline :global(.blur-bar) {
    position: absolute;
    bottom: -1px;
    height: 3px;
    background: #7a6428;
  }

  .timeline :global(.blur-bar.ready) {
    background: #57b36a;
  }

  @container stage (width < 560px) {
    .timeline {
      --head: 142px;
    }

    .corner {
      gap: 0;
      padding-inline: 4px;
    }

    /* Clear trim is also in the Edit menu. */
    .clear,
    .kept.part {
      display: none;
    }

    /* The icon says it; the text stays for screen readers. */
    .extend :global(.button) {
      width: 26px;
      padding: 0;
      font-size: 0;
    }
  }

  @media (height >= 740px) {
    .timeline {
      --place: 42px;
    }
  }

  .fullscreen {
    position: absolute;
    inset: auto 0 0;
    display: block;
  }

  .fullscreen .corner,
  .fullscreen .heads {
    display: none;
  }

  :global(.controls-hidden) .timeline {
    display: none;
  }
</style>
