<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { clipTitle, headshots, killCount, killsTitle, plural, roundTitle, timecode, when } from '../lib/format';
  import { reveal } from '../lib/api';
  import { weaponsUsed } from '../lib/weapons';
  import CommandButton from './CommandButton.svelte';
  import Icon from './Icon.svelte';
  import Slider from './Slider.svelte';
  import Name from './Name.svelte';
  import LivePicture from './effects/LivePicture.svelte';

  const clip = $derived(app.clip);
  const { montage, heading } = $derived(app.reel);
  const phase = $derived(app.playerState.phase);
  const loading = $derived(clip !== null && !app.openError && (phase !== 'ready' || heading !== null));
  const facts = $derived.by(() => {
    if (!clip) return '';
    const heads = headshots(clip);
    const used = weaponsUsed(clip.kills).map((w) => w.title);
    return [used.join(', '), heads && plural(heads, 'headshot'), when(clip.startedAt)].filter(Boolean).join(' · ');
  });

  const { playing } = $derived(app.playerState);

  // In fullscreen the controls leave when the mouse rests.
  let idle = $state(false);
  let timer: ReturnType<typeof setTimeout>;
  function wake() {
    idle = false;
    clearTimeout(timer);
    timer = setTimeout(() => (idle = true), 2500);
  }
  const hidden = $derived(app.fullscreen && idle);
  $effect(() => {
    if (app.fullscreen) wake();
  });
  $effect(() => {
    document.documentElement.classList.toggle('controls-hidden', hidden);
  });
</script>

<svelte:window onpointermove={() => app.fullscreen && wake()} onkeydown={() => app.fullscreen && wake()} />

<section class={['viewer', { fullscreen: app.fullscreen }]} aria-label="Player">
  {#if clip || montage}
    <header>
      {#if montage}
        <Name name={montage.name} named label="Name of the montage" />
      {:else if clip && !app.extending}
        <Name name={clipTitle(clip)} named={clip.name !== null} label="Name of the clip" placeholder={roundTitle(clip)} />
      {/if}
      {#if clip}
      <h1>
        {#if montage || app.extending}<span class="title">{app.extending ? 'Full round: ' : ''}{clipTitle(clip)}</span>{:else if clip.name}{roundTitle(clip)}{/if}
        <span class="kills">{killsTitle(killCount(clip))}</span>
      </h1>
      <span class="facts">{facts}</span>
      {#if clip.lateKills}<span class="late" title="Not marked on the timeline">{plural(clip.lateKills, 'kill')} after your death</span>{/if}
      {/if}
    </header>
  {/if}

  <div class="screen">
    <!-- Space does the same, see MainWindow.svelte. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class={['picture', { off: !clip || app.openError }]}
      onclick={() => app.togglePlay()}
      ondblclick={() => app.setFullscreen(!app.fullscreen)}
    >
      <LivePicture />
    </div>
    {#if app.look.compare}
      <button type="button" class="badge" title="Show the effects (C)" onclick={() => (app.look.compare = false)}>Without effects<Icon name="close" /></button>
    {/if}
    {#if app.openError}
      <div class="message">
        <p>{app.openError}</p>
        <button class="button" onclick={() => app.retry()}>Try again</button>
        {#if clip}<button class="button" onclick={() => app.do(reveal(clip.file))}>Show in folder</button>{/if}
      </div>
    {:else if loading || app.playerState.stalled}
      <div class="loading" role="status">{app.extending && loading ? 'Loading the full round' : 'Loading'}</div>
    {/if}
  </div>

  <div class="controls overlay">
    <span class="time">{timecode(app.now)}</span>
    <div class="buttons">
      <CommandButton id="previousKill" icon="previous" />
      <CommandButton id="back5" icon="back5" />
      <CommandButton id="play" icon={playing ? 'pause' : 'play'} label={playing ? 'Pause' : 'Play'} />
      <CommandButton id="forward5" icon="forward5" />
      <CommandButton id="nextKill" icon="next" />
    </div>
    <div class="right">
      <CommandButton id="mute" icon={app.muted || app.volume === 0 ? 'muted' : 'volume'} />
      <div class="volume">
        <Slider value={app.muted ? 0 : app.volume} max={1} label="Volume" text="{Math.round(app.volume * 100)} %" change={(v) => app.setVolume(v)} />
      </div>
      <CommandButton id="fullscreen" icon={app.fullscreen ? 'window' : 'fullscreen'} />
      <span class="duration">{timecode(app.totalMs)}</span>
    </div>
  </div>
</section>

<style>
  .viewer {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }

  header {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 8px 12px 7px;
    white-space: nowrap;
  }

  h1 {
    display: flex;
    gap: 4px;
    font-size: 13px;
    font-weight: 500;
  }

  .title {
    overflow: hidden;
    max-width: 240px;
    text-overflow: ellipsis;
  }

  .kills {
    font-weight: 600;
    color: var(--text-top);
  }

  .facts {
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .late {
    margin-left: auto;
    color: var(--amber);
  }

  .screen {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .picture {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: #000;
  }

  .picture.off :global(video) {
    visibility: hidden;
  }

  .badge {
    position: absolute;
    top: 10px;
    left: 10px;
    display: flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 5px 0 9px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--raised) 90%, transparent);
    color: var(--text-strong);
  }

  .badge:hover {
    background: var(--raised-hover);
  }

  .message,
  .loading {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
  }

  .message {
    width: min(440px, 80%);
    text-align: center;
  }

  .message p {
    color: #d6d6d6;
    margin-bottom: 12px;
    font-size: 13px;
    user-select: text;
    overflow-wrap: anywhere;
  }

  .loading {
    padding: 5px 12px;
    border-radius: 4px;
    background: #000000b3;
    color: #d6d6d6;
    pointer-events: none;
    /* Most clips open at once: say nothing about those. */
    animation: appear 0s 250ms backwards;
  }

  @keyframes appear {
    from {
      visibility: hidden;
    }
  }

  .controls {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    height: 36px;
    padding: 0 12px;
  }

  .buttons,
  .right {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .right {
    justify-content: flex-end;
  }

  .volume {
    display: flex;
    width: 72px;
    margin-right: 4px;
  }

  @container stage (width < 560px) {
    .volume {
      width: 40px;
    }
  }

  .time,
  .duration {
    font: 500 14px var(--mono);
    letter-spacing: -0.02em;
  }

  .time {
    color: var(--value);
  }

  .duration {
    margin-left: 6px;
    color: var(--text-2);
  }

  .fullscreen header {
    display: none;
  }

  /* The scrub bar (Timeline.svelte) lies below, also over the picture. */
  .fullscreen .controls {
    position: absolute;
    inset: auto 0 48px;
    background: var(--panel);
  }

  :global(.controls-hidden) .overlay {
    display: none;
  }

  :global(.controls-hidden) .viewer {
    cursor: none;
  }
</style>
