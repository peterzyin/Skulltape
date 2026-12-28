<script lang="ts">
  // The waveform of one track, or of the part of it that a montage keeps.
  import type { Track } from '../lib/bindings/Track';
  import { colours } from '../lib/colours.svelte';
  import { columns, waveHeight } from '../lib/player/logic';

  let { track, peaks, on, gain, from = 0, to = 1 }: {
    track: Track;
    /** `null` draws nothing. */
    peaks: Float32Array | null;
    on: boolean;
    gain: number;
    /** Of the file, 0 to 1. */
    from?: number;
    to?: number;
  } = $props();

  // Of the whole file, so that a trim does not change how loud the rest looks.
  const loudest = $derived(peaks ? peaks.reduce((a, b) => Math.max(a, b), 0) : 0);

  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let height = $state(0);

  $effect(() => {
    if (!canvas || !width) return;
    const scale = devicePixelRatio;
    const wide = (canvas.width = Math.round(width * scale));
    const high = (canvas.height = Math.round(height * scale));
    if (!peaks) return;
    // Its colours are read once, so it is drawn again when they change.
    void colours.now;
    const context = canvas.getContext('2d')!;
    context.fillStyle = getComputedStyle(canvas).getPropertyValue(on ? `--wave-${track}` : '--rail');
    const middle = high / 2;
    // So that a pause still looks like sound that is there.
    context.globalAlpha = 0.45;
    context.fillRect(0, Math.round(middle - scale / 2), wide, Math.max(1, Math.round(scale)));
    context.globalAlpha = 1;
    const shown = peaks.subarray(Math.floor(from * peaks.length), Math.max(1, Math.ceil(to * peaks.length)));
    columns(shown, wide).forEach((peak, x) => {
      const h = waveHeight(peak, loudest, gain) * high;
      context.fillRect(x, middle - h / 2, 1, h);
    });
  });
</script>

<div bind:clientWidth={width} bind:clientHeight={height}><canvas bind:this={canvas}></canvas></div>

<style>
  div {
    height: 100%;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
