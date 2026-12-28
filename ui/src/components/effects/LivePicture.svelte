<script lang="ts">
  // The clip's video with its effects, drawn by the browser from the formulas in lib/effects. Nothing here
  // costs anything while no effect is on: the values below then never look at the time.
  import { app } from '../../lib/app.svelte';
  import {
    cropWidth, flash, levels, saturation, shake, split, starts, vignetteGradient, zoom,
  } from '../../lib/effects/formulas';
  import { effective } from '../../lib/effects/table';
  import Blurred from './Blurred.svelte';
  import KeyEditor from '../keys/KeyEditor.svelte';
  import KeyOverlay from '../keys/KeyOverlay.svelte';

  let width = $state(0);
  let height = $state(0);

  const size = $derived(app.playerState);
  const look = $derived(app.look.shown && size.width ? effective(app.look.shown) : null);

  /** Where the finished picture stands, and the whole one behind it, in CSS pixels. */
  const picture = $derived.by(() => {
    if (!look) return null;
    const scale = Math.min(width / size.width, height / size.height);
    const kept = cropWidth(look.frame.shape, size.width, size.height) * scale;
    const [full, high] = [size.width * scale, size.height * scale];
    return { left: (width - kept) / 2, top: (height - high) / 2, width: kept, height: high, full };
  });

  const editing = $derived(app.layout.open && app.layout.tab === 'keys' && !app.fullscreen && !app.look.tried && !!app.look.recorded);

  /** In the time of the finished video, which slow motion makes longer. */
  const finished = $derived((ms: number) => app.time?.toOutput(ms) ?? ms);
  const now = $derived(finished(app.timeMs));
  const kills = $derived(
    look && app.clip ? starts(look, app.clip.kills.map((k, i) => ({ time: app.kills[i], headshot: k.headshot })), app.range).map(finished) : [],
  );
  const high = $derived(picture?.height ?? 0);

  // Each looks at the time only if its effect is on.
  const scale = $derived(look?.zoom.on && kills.length ? zoom(look, now, kills) : 1);
  const shaken = $derived(look?.shake.on && kills.length ? shake(look, now, kills, high, now - finished(app.range.startMs)) : null);
  const flashed = $derived(look?.flash.on && kills.length ? flash(look, now, kills) : 0);
  /** Stays in the filter between the kills: to build it at the first one would take longer than a frame. */
  const splits = $derived(!!look?.split.on && look.split.amount > 0 && (look.split.always || kills.length > 0));
  // In steps of a tenth, or the filter is made again for a difference that nobody sees.
  const apart = $derived(look && splits ? Math.round(10 * split(look, look.split.always ? 0 : now, kills, high)) / 10 : 0);

  const moved = $derived.by(() => {
    if (scale === 1 && (!shaken || shaken.scale === 1)) return '';
    const { x, y, scale: more } = shaken ?? { x: 0, y: 0, scale: 1 };
    return `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px) scale(${(scale * more).toFixed(4)})`;
  });
  const moves = $derived(kills.length > 0 && !!(look?.zoom.on || look?.shake.on));

  /** The picture is smaller here than in the file, which hides most of the sharpening there too. */
  const sharp = $derived(look?.sharpen.on ? ((1.5 * look.sharpen.amount) / 100) * Math.min(1, (high * devicePixelRatio) / size.height) : 0);
  const kernel = $derived([0, 1, 2, 3, 4, 5, 6, 7, 8].map((i) => (i === 4 ? 1 + (sharp * 8) / 9 : -sharp / 9).toFixed(4)).join(' '));

  const glow = $derived.by(() => {
    if (!look?.glow.on || !look.glow.amount) return null;
    const threshold = Math.min(0.99, look.glow.threshold / 100);
    const slope = look.glow.amount / 100 / (1 - threshold);
    return { slope, intercept: -threshold * slope, blur: (look.glow.size / 100) * high };
  });

  const colour = $derived.by(() => {
    if (!look?.colour.on) return null;
    const { slope, intercept } = levels(look);
    return { slope, intercept, matrix: [...saturation(look).map((row) => [...row, 0, 0]), [0, 0, 0, 1, 0]].flat().map((n) => n.toFixed(5)).join(' ') };
  });
  const filtered = $derived(splits || sharp > 0 || glow !== null || colour !== null);
  /**
   * A filter that changes nothing while the picture moves: without one, Windows shows the video on a plane of
   * its own, and one frame in eight is lost whenever its size changes.
   */
  const filter = $derived(filtered ? 'url(#look)' : moves ? 'contrast(1.0001)' : null);
</script>

<svg width="0" height="0" aria-hidden="true">
  {#if filtered}
    <filter id="look" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
      {#if splits}
        <feColorMatrix in="SourceGraphic" values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0" result="still" />
        <feOffset dx={apart} />
        <!-- What did not move fills the edge that it left. -->
        <feComposite in2="still" operator="over" result="red" />
        <feColorMatrix in="SourceGraphic" values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0" result="still" />
        <feOffset dx={-apart} />
        <feComposite in2="still" operator="over" result="blue" />
        <feColorMatrix in="SourceGraphic" values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0" />
        <feComposite in2="red" operator="arithmetic" k2="1" k3="1" />
        <feComposite in2="blue" operator="arithmetic" k2="1" k3="1" />
      {/if}
      {#if sharp > 0}
        <feConvolveMatrix order="3" kernelMatrix={kernel} divisor="1" edgeMode="duplicate" preserveAlpha="true" />
      {/if}
      {#if glow}
        <feOffset result="picture" />
        <feComponentTransfer>
          <feFuncR type="linear" slope={glow.slope} intercept={glow.intercept} />
          <feFuncG type="linear" slope={glow.slope} intercept={glow.intercept} />
          <feFuncB type="linear" slope={glow.slope} intercept={glow.intercept} />
        </feComponentTransfer>
        <feGaussianBlur stdDeviation={glow.blur} />
        <feBlend in2="picture" mode="screen" />
      {/if}
      {#if colour}
        <feComponentTransfer>
          <feFuncR type="linear" slope={colour.slope[0]} intercept={colour.intercept} />
          <feFuncG type="linear" slope={colour.slope[1]} intercept={colour.intercept} />
          <feFuncB type="linear" slope={colour.slope[2]} intercept={colour.intercept} />
        </feComponentTransfer>
        <feColorMatrix values={colour.matrix} />
      {/if}
    </filter>
  {/if}
</svg>

<div class="room" bind:clientWidth={width} bind:clientHeight={height}>
  <div
    class="frame"
    style:left={picture && `${picture.left}px`}
    style:top={picture && `${picture.top}px`}
    style:width={picture && `${picture.width}px`}
    style:height={picture && `${picture.height}px`}
  >
    <div class="graded" style:filter={filter}>
      <div
        class={['moved', { moves }]}
        style:left={picture && `${(picture.width - picture.full) / 2}px`}
        style:width={picture && `${picture.full}px`}
        style:transform={moved || null}
        {@attach (node) => app.mount(node)}
      >
        <Blurred />
      </div>
    </div>
    {#if look && picture}
      {#if look.vignette.on}<div class="over" style:background={vignetteGradient(look)}></div>{/if}
      {#if look.flash.on}<div class="over flash" style:background={look.flash.colour} style:opacity={flashed.toFixed(3)}></div>{/if}
      {#if look.frame.bars}
        <div class="bar" style:height="{look.frame.bars / 2}%"></div>
        <div class="bar bottom" style:height="{look.frame.bars / 2}%"></div>
      {/if}
      {#if look.keys.on}<KeyOverlay keys={look.keys} width={picture.width} height={picture.height} />{/if}
    {/if}
  </div>
  <!-- Not inside the frame, which would cut its handles off. -->
  {#if look?.keys.on && picture && editing}<KeyEditor keys={look.keys} left={picture.left} top={picture.top} width={picture.width} height={picture.height} />{/if}
</div>

<style>
  svg {
    position: absolute;
  }

  .room {
    position: absolute;
    inset: 0;
  }

  .frame,
  .graded,
  .moved,
  .over {
    position: absolute;
    inset: 0;
  }

  .frame {
    overflow: hidden;
  }

  /* The two players are above each other, but never above what is drawn over them. */
  .graded {
    isolation: isolate;
  }

  .moves {
    will-change: transform;
  }

  .moved :global(video) {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .flash {
    will-change: opacity;
  }

  .bar {
    position: absolute;
    inset: 0 0 auto;
    background: #000;
  }

  .bar.bottom {
    inset: auto 0 0;
  }
</style>
