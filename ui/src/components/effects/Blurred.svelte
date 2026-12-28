<script lang="ts">
  // The frames with motion blur, over the video and under everything else that the player draws.
  import { fileUrl } from '../../lib/api';
  import { app } from '../../lib/app.svelte';
  import { Strip } from '../../lib/player/strip';

  /** Not while the clip is shown without effects, or with a preset that is only pointed at. */
  const wanted = $derived(app.look.shown !== null && app.look.shown === app.look.saved && !app.extending && app.playerState.phase === 'ready');

  function draw(canvas: HTMLCanvasElement) {
    const strip = new Strip(canvas, fileUrl);
    $effect(() => {
      strip.setParts(app.motion.parts);
      if (wanted) strip.show(app.timeMs, app.playerState.playing, app.motion.ready);
      else strip.hide();
    });
    return () => strip.close();
  }
</script>

<canvas {@attach draw}></canvas>

<style>
  canvas {
    position: absolute;
    inset: 0;
    z-index: 2;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  canvas:global([hidden]) {
    display: none;
  }
</style>
