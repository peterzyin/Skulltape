<script lang="ts">
  import { app } from '../lib/app.svelte';
  import type { Track } from '../lib/bindings/Track';
  import { TRACK_NAMES } from '../lib/format';
  import Slider from './Slider.svelte';
  import Toggle from './Toggle.svelte';
  import ValueField from './ValueField.svelte';
  import Wave from './Wave.svelte';

  const PERCENT = { min: 0, max: 200, step: 1, unit: '%' };

  // The head (controls) and the body (waveform) stand in different columns of the timeline.
  let { track, head = false }: { track: Track; head?: boolean } = $props();

  const name = $derived(TRACK_NAMES[track]);
  const key = $derived({ game: 1, voice: 2, mic: 3 }[track]);
  const mix = $derived(app.mixOf(track));
  const audio = $derived(app.playerState.tracks.find((t) => t.track === track));
  const missing = $derived(app.playerState.missing.includes(track));
  const silent = $derived(app.isSilent(track));
  const active = $derived(mix.on && !!app.clip && !silent);

  const setGain = (gain: number) => app.setTrack(track, { gain });
  /** Back to the recorded level. */
  const reset = () => active && setGain(1);
</script>

{#if head}
  <div class={['head', { off: !mix.on, silent }]}>
    <Toggle
      id="toggle-{track}"
      on={mix.on}
      disabled={!app.clip || silent}
      label="{name} sound"
      title={silent ? undefined : `Turn ${name} ${mix.on ? 'off' : 'on'} (${key})`}
      change={(on) => app.setTrack(track, { on })}
    />
    <label for="toggle-{track}">{name}</label>
    <!-- svelte-ignore a11y_no_static_element_interactions (Delete on the value does the same) -->
    <div class="slider" ondblclick={reset}>
      <Slider value={mix.gain} max={2} disabled={!active} label="{name} volume" text="{Math.round(mix.gain * 100)} %" change={setGain} />
    </div>
    <div class="gain">
      <!-- A new one for each clip, so that a drag ends with its clip. -->
      {#key app.reel.openId ?? app.clip?.id}
        <ValueField value={mix.gain * 100} scale={PERCENT} disabled={!active} label="{name} volume" change={(to) => active && setGain(to / 100)} {reset} />
      {/key}
    </div>
  </div>
{:else}
  <div class={['body', track, { off: !mix.on, silent, empty: !audio }]}>
    <Wave {track} peaks={audio && !silent ? audio.peaks : null} on={mix.on} gain={mix.gain} />
    {#if missing}
      <span>The {name} sound could not be loaded</span>
    {:else if silent}
      <span>No {name} sound in this {app.extending ? 'round' : 'clip'}</span>
    {/if}
  </div>
{/if}

<style>
  .head {
    display: grid;
    grid-template-columns: 26px 50px 1fr 40px;
    align-items: center;
    gap: 8px;
    height: var(--lane);
    padding: 0 6px 0 12px;
    border-bottom: 1px solid var(--line);
  }

  @container stage (width < 560px) {
    .head {
      grid-template-columns: 26px 34px 1fr;
      gap: 6px;
    }

    .gain {
      display: none;
    }
  }

  .off label {
    color: var(--text-2);
  }

  .silent label {
    color: var(--dim);
  }

  .slider {
    display: flex;
    min-width: 0;
  }

  .body {
    position: relative;
    height: calc(var(--lane) - 2px);
    margin-bottom: 2px;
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

  .body.off,
  .body.empty {
    background: var(--lane-off);
  }

  /* Darker than one that is switched off: there is nothing to switch on. */
  .body.silent {
    background: var(--lane-none);
  }

  span {
    position: absolute;
    inset: 0;
    padding-left: 14px;
    line-height: calc(var(--lane) - 2px);
    color: var(--text-2);
  }
</style>
