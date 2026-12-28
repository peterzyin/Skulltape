<script lang="ts">
  // Lies over the key overlay while its tab is open: drag it to move it, a corner to resize it, the round
  // handle to turn it. While single keys are moved, each of them can be dragged instead.
  import { app } from '../../lib/app.svelte';
  import type { KeyAction } from '../../lib/bindings/KeyAction';
  import type { Keys } from '../../lib/bindings/Keys';
  import { ACTION_NAMES, block, boxes, drawsMouse, moveOf, placeAt, steady, turned, withMove, type KeyBox } from '../../lib/effects/keys';
  import { edges } from '../../lib/effects/places';
  import { openMenu } from '../../lib/menus.svelte';
  import { follow } from '../../lib/pointer';

  /** The picture as it stands in the player, in pixels. */
  let { keys, left, top, width, height }: { keys: Keys; left: number; top: number; width: number; height: number } = $props();

  const look = app.look;
  const all = $derived(boxes(keys));
  const place = $derived(block(keys, all, width, height));
  /** What can be grabbed on its own: the parts of a mouse only together. */
  const single = $derived.by<(KeyBox & { action: KeyAction })[]>(() => {
    const plain = all.filter((k): k is KeyBox & { action: KeyAction } => k.part === 'key');
    const body = all.find((k) => k.part === 'body');
    return body ? [...plain, { ...body, action: 'fire', y: body.y - 1.5, h: 3 }] : plain;
  });

  let guides = $state<{ x: number | null; y: number | null }>({ x: null, y: null });
  let tip = $state<{ text: string; x: number; y: number } | null>(null);
  let root = $state<HTMLElement>();

  const round = (n: number, step = 0.01) => Number((Math.round(n / step) * step).toFixed(2));
  const at = (e: PointerEvent) => {
    const { x, y } = root!.getBoundingClientRect();
    return [e.clientX - x, e.clientY - y] as const;
  };
  const say = (text: string, e: PointerEvent) => {
    const [x, y] = at(e);
    tip = { text, x: x + 14, y: y + 18 };
  };

  type Change = (dx: number, dy: number, e: PointerEvent) => Partial<Keys> | null;

  /** All of one drag is a single step to undo. */
  function drag(e: PointerEvent, what: string, change: Change) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const from = at(e);
    const node = e.currentTarget as HTMLElement;
    node.focus({ preventScroll: true });
    follow(
      e,
      (m) => {
        const [x, y] = at(m);
        const next = change(x - from[0], y - from[1], m);
        if (next) look.patch('keys', next, what, true);
      },
      () => {
        guides = { x: null, y: null };
        tip = null;
        look.settle();
      },
    );
  }

  function move(e: PointerEvent) {
    const start = keys;
    const b = place!;
    drag(e, 'keys.move', (dx, dy, m) => {
      // Straight with Shift.
      if (m.shiftKey) [dx, dy] = Math.abs(dx) > Math.abs(dy) ? [dx, 0] : [0, dy];
      let [x, y] = [b.x + dx, b.y + dy];
      guides = { x: null, y: null };
      if (!m.altKey) {
        const near = edges(start, width, height);
        const [i, j] = [near.x.findIndex((p) => Math.abs(p.at - x) < 7), near.y.findIndex((p) => Math.abs(p.at - y) < 7)];
        if (i >= 0) [x, guides.x] = [near.x[i].at, near.x[i].line];
        if (j >= 0) [y, guides.y] = [near.y[j].at, near.y[j].line];
      }
      const to = placeAt(start, x, y, width, height);
      say(`${to.x.toFixed(1)}  ${to.y.toFixed(1)}`, m);
      return to;
    });
  }

  function resize(e: PointerEvent, sx: 1 | -1, sy: 1 | -1) {
    const start = keys;
    const b = place!;
    const [w, h] = [b.width * b.unit, b.height * b.unit];
    // The corner across stays.
    const [ox, oy] = turned((-sx * w) / 2, (-sy * h) / 2, start.turn);
    const [vx, vy] = turned(sx * w, sy * h, start.turn);
    drag(e, 'keys.resize', (dx, dy, m) => {
      const longer = 1 + (dx * vx + dy * vy) / (w * w + h * h);
      const size = round(Math.max(1.5, Math.min(20, ((100 * b.unit) / height) * longer)), m.altKey ? 0.01 : 0.1);
      const scale = ((size / 100) * height) / b.unit;
      say(`${size}%`, m);
      const next = { ...start, size };
      return { size, ...placeAt(next, b.x + ox + (vx * scale) / 2, b.y + oy + (vy * scale) / 2, width, height) };
    });
  }

  function turn(e: PointerEvent) {
    const start = keys;
    const b = place!;
    const [x0, y0] = at(e);
    const angle = (x: number, y: number) => (Math.atan2(y - b.y, x - b.x) * 180) / Math.PI;
    drag(e, 'keys.turn', (dx, dy, m) => {
      let to = ((start.turn + angle(x0 + dx, y0 + dy) - angle(x0, y0) + 540) % 360) - 180;
      if (m.shiftKey) to = Math.round(to / 15) * 15;
      else if (!m.altKey) to = Math.abs(to) < 3 ? 0 : Math.round(to);
      to = round(to, 0.1);
      say(`${to}°`, m);
      return { turn: to, ...placeAt({ ...start, turn: to }, b.x, b.y, width, height) };
    });
  }

  function moveOne(e: PointerEvent, action: KeyAction) {
    if (e.button === 0) look.movedKey = action;
    const start = keys;
    const from = moveOf(start, action);
    const { unit } = place!;
    drag(e, `keys.moved ${action}`, (dx, dy, m) => {
      const [x, y] = turned(dx / unit, dy / unit, -start.turn);
      // An eighth of a key at a time, or as fine as the mouse goes.
      const step = m.altKey ? 0.1 : 12.5;
      const to = { ...from, x: round(from.x + x * 100, step), y: round(from.y + y * 100, step) };
      say(`${to.x}  ${to.y}`, m);
      return withMove(start, to, width, height);
    });
  }

  function widen(e: PointerEvent, action: KeyAction) {
    const start = keys;
    const from = moveOf(start, action);
    const { unit } = place!;
    drag(e, `keys.wider ${action}`, (dx, dy, m) => {
      const to = { ...from, w: round(from.w + turned(dx / unit, dy / unit, -start.turn)[0] * 100, m.altKey ? 0.1 : 12.5) };
      say(`${to.w > 0 ? '+' : ''}${to.w}%`, m);
      return withMove(start, to, width, height);
    });
  }

  const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

  function onkeydown(e: KeyboardEvent, action: KeyAction | null) {
    if (e.ctrlKey || e.altKey) return;
    const step = ARROWS[e.key];
    if (step) {
      const by = e.shiftKey ? 10 : 1;
      if (action) {
        const from = moveOf(keys, action);
        look.patch('keys', withMove(keys, { ...from, x: from.x + step[0] * by, y: from.y + step[1] * by }, width, height), `keys.moved ${action}`);
      } else {
        const [x, y] = [place!.x + (step[0] * by * width) / 1000, place!.y + (step[1] * by * height) / 1000];
        look.patch('keys', placeAt(keys, x, y, width, height), 'keys.move');
      }
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      // Never the clip: the keys are what is selected.
      if (action) look.hideKey(action, true);
      else look.showKeys(false);
    } else if (e.key === 'Escape' && look.movingKeys) look.movingKeys = false;
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  const menu = (action: KeyAction | null) => (e: MouseEvent) =>
    openMenu(e, 'Key overlay', [
      ...(action
        ? ([
            { label: `Hide ${ACTION_NAMES[action]}`, run: () => look.hideKey(action, true) },
            { label: 'Put this key back', disabled: !keys.moved.some((m) => m.action === action), run: () => look.patch('keys', withMove(keys, { action, x: 0, y: 0, w: 0 }, width, height), 'keys.back') },
            '-',
          ] as const)
        : []),
      { label: 'Move single keys', checked: look.movingKeys, run: () => (look.movingKeys = !look.movingKeys) },
      { label: 'Put all keys back', disabled: !keys.moved.length, run: () => look.patch('keys', { moved: [], ...steady(keys, { ...keys, moved: [] }, width, height) }, 'keys.back') },
      '-',
      { label: 'Center', run: () => look.patch('keys', { x: 50 }, 'keys.move') },
      { label: 'Straighten', disabled: !keys.turn, run: () => look.patch('keys', { turn: 0 }, 'keys.turn') },
      '-',
      { label: 'Hide the key overlay', run: () => look.showKeys(false) },
    ]);

  const CORNERS = [
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
  ] as const;
  /** The arrows of the pointer follow the turn. */
  const cursor = (sx: number, sy: number) => ['ew-resize', 'nwse-resize', 'ns-resize', 'nesw-resize'][Math.round((((Math.atan2(sy, sx) * 180) / Math.PI + keys.turn + 720) % 180) / 45) % 4];
</script>

<div class="editor" bind:this={root} style:left="{left}px" style:top="{top}px" style:width="{width}px" style:height="{height}px">
  {#if guides.x !== null}<div class="guide" style:left="{guides.x}px" style:top="0" style:bottom="0"></div>{/if}
  {#if guides.y !== null}<div class="guide" style:top="{guides.y}px" style:left="0" style:right="0"></div>{/if}
  {#if place}
    {const { x, y, unit, middle } = $derived(place)}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events (a group that moves is a control) -->
    <div
      class={['block', { single: look.movingKeys }]}
      role="group"
      aria-label="Key overlay. The arrow keys move it"
      tabindex="0"
      style:left="{x - (place.width * unit) / 2}px"
      style:top="{y - (place.height * unit) / 2}px"
      style:width="{place.width * unit}px"
      style:height="{place.height * unit}px"
      style:transform="rotate({keys.turn}deg)"
      onpointerdown={(e) => (look.movingKeys ? e.stopPropagation() : move(e))}
      onclick={(e) => e.stopPropagation()}
      ondblclick={(e) => {
        e.stopPropagation();
        look.movingKeys = true;
      }}
      oncontextmenu={menu(null)}
      onkeydown={(e) => onkeydown(e, null)}
    >
      {#if look.movingKeys}
        {#each single as k (k.action)}
          {const chosen = $derived(look.movedKey === k.action)}
          <div
            class={['key', { chosen }]}
            role="button"
            tabindex="0"
            aria-pressed={chosen}
            aria-label="{k.action === 'fire' && drawsMouse(keys) ? 'Mouse' : ACTION_NAMES[k.action]}. The arrow keys move it"
            style:left="{(k.x - middle[0] + place.width / 2) * unit}px"
            style:top="{(k.y - middle[1] + place.height / 2) * unit}px"
            style:width="{k.w * unit}px"
            style:height="{k.h * unit}px"
            onpointerdown={(e) => moveOne(e, k.action)}
            onfocus={() => (look.movedKey = k.action)}
            oncontextmenu={menu(k.action)}
            onkeydown={(e) => onkeydown(e, k.action)}
          >
            {#if chosen && k.part === 'key'}<i class="wide" role="presentation" onpointerdown={(e) => widen(e, k.action)}></i>{/if}
          </div>
        {/each}
      {:else}
        {#each CORNERS as [sx, sy] (`${sx} ${sy}`)}
          <i
            role="presentation"
            style:left={sx < 0 ? '-9px' : 'calc(100% + 9px)'}
            style:top={sy < 0 ? '-9px' : 'calc(100% + 9px)'}
            style:cursor={cursor(sx, sy)}
            onpointerdown={(e) => resize(e, sx, sy)}
          ></i>
        {/each}
        <i class="turn" role="presentation" title="Turn. Shift: in steps" onpointerdown={turn}></i>
      {/if}
    </div>
  {/if}
  {#if tip}<div class="tip" style:left="{tip.x}px" style:top="{tip.y}px">{tip.text}</div>{/if}
</div>

<style>
  .editor {
    position: absolute;
    pointer-events: none;
  }

  /* These lie on the video, which no theme changes. */
  .guide {
    position: absolute;
    border-left: 1px solid #6ba4f5;
    border-top: 1px solid #6ba4f5;
  }

  .block {
    position: absolute;
    cursor: move;
    pointer-events: auto;
    touch-action: none;
  }

  .block:focus,
  .key:focus {
    outline: none;
  }

  .block::before {
    content: '';
    position: absolute;
    inset: -9px;
    border: 1px solid #6ba4f5;
    border-radius: 3px;
    box-shadow: 0 0 0 1px #0006;
  }

  .single {
    cursor: default;
  }

  .single::before {
    border-style: dashed;
    pointer-events: none;
  }

  i {
    position: absolute;
    z-index: 1;
    width: 11px;
    height: 11px;
    border: 1.5px solid #2f6bdf;
    border-radius: 2px;
    background: #fff;
    transform: translate(-50%, -50%);
    touch-action: none;
  }

  /* Easier to hit than it looks. */
  i::after {
    content: '';
    position: absolute;
    inset: -7px;
  }

  .turn {
    left: 50%;
    top: -28px;
    border-radius: 50%;
    cursor: grab;
  }

  .turn::before {
    content: '';
    position: absolute;
    top: 9px;
    left: 3.5px;
    height: 13px;
    border-left: 1px solid #6ba4f5;
  }

  .turn:active {
    cursor: grabbing;
  }

  .key {
    position: absolute;
    border-radius: 4px;
    cursor: move;
    touch-action: none;
  }

  .key:hover {
    box-shadow: inset 0 0 0 1px #6ba4f5;
  }

  .key.chosen {
    box-shadow:
      inset 0 0 0 2px #6ba4f5,
      0 0 0 1px #0008;
  }

  .wide {
    left: 100%;
    top: 50%;
    width: 9px;
    height: 15px;
    cursor: ew-resize;
  }

  .tip {
    position: absolute;
    padding: 2px 6px;
    border-radius: 3px;
    background: #000c;
    color: #fff;
    font: 11px var(--mono);
    white-space: pre;
  }
</style>
