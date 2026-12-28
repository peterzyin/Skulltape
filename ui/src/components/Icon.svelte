<script lang="ts" module>
  // Drawn on a 16 px grid. `line` is stroked, `fill` is filled.
  const ICONS = {
    play: { fill: 'M4.5 2.5v11l9-5.5z' },
    pause: { fill: 'M4 3h3v10H4zM9 3h3v10H9z' },
    previous: { fill: 'M12.5 3v10L5.5 8zM3 3h1.6v10H3z' },
    next: { fill: 'M3.5 3v10l7-5zM11.4 3H13v10h-1.6z' },
    back5: { line: 'M8 3a5.6 5.6 0 1 1-5.6 5.6M10 .9L7.8 3 10 5.1M9.5 6.7H7.2L7 8.6c1.5-.5 2.8.1 2.8 1.2 0 1.4-1.9 1.8-3.1.9' },
    forward5: { line: 'M8 3a5.6 5.6 0 1 0 5.6 5.6M6 .9L8.2 3 6 5.1M9.5 6.7H7.2L7 8.6c1.5-.5 2.8.1 2.8 1.2 0 1.4-1.9 1.8-3.1.9' },
    volume: { fill: 'M2 6v4h2.5L8 13V3L4.5 6z', line: 'M10.3 5.8a3 3 0 0 1 0 4.4M12.2 3.9a5.7 5.7 0 0 1 0 8.2' },
    muted: { fill: 'M2 6v4h2.5L8 13V3L4.5 6z', line: 'M10.5 6l4 4M14.5 6l-4 4' },
    fullscreen: { line: 'M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10' },
    window: { line: 'M6 2.5V6H2.5M13.5 6H10V2.5M10 13.5V10h3.5M2.5 10H6v3.5' },
    star: { line: 'M8 2l1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z' },
    starred: { fill: 'M8 1.6l2 4 4.4.6-3.2 3 .8 4.4L8 11.5l-4 2.1.8-4.4-3.2-3L6 5.6z' },
    folder: { line: 'M2 12.5v-9h4l1.5 2H14v7z' },
    trash: { line: 'M2.5 4.5h11M6 4.5v-2h4v2M4 4.5l.6 9h6.8l.6-9M6.7 7v4M9.3 7v4' },
    gear: {
      line: 'M8 5.6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 0 0 0-4.8zM6.9 1.8h2.2l.4 1.8 1.2.7 1.8-.6 1.1 1.9-1.4 1.2v1.4l1.4 1.2-1.1 1.9-1.8-.6-1.2.7-.4 1.8H6.9l-.4-1.8-1.2-.7-1.8.6-1.1-1.9 1.4-1.2V7l-1.4-1.4 1.1-1.9 1.8.6 1.2-.7z',
    },
    close: { line: 'M3.5 3.5l9 9M12.5 3.5l-9 9' },
    warning: { line: 'M8 2.2L14.4 13.5H1.6zM8 6.5v3.4M8 11.2v1' },
    in: { line: 'M10 3H6.5v10H10' },
    out: { line: 'M6 3h3.5v10H6' },
    extend: { line: 'M6 3v10M10 3v10M4 8H.8M2.8 5.8L.6 8l2.2 2.2M12 8h3.2M13.2 5.8L15.4 8l-2.2 2.2' },
    minimise: { line: 'M3.5 8.5h9' },
    maximise: { line: 'M3.5 3.5h9v9h-9z' },
    restore: { line: 'M3.5 5.5h7v7h-7zM5.5 5.5v-2h7v7h-2' },
    undo: { line: 'M6 3.5L3 6.5l3 3M3.5 6.5H10a3 3 0 0 1 0 6H6.5' },
    down: { line: 'M4.5 6.5L8 10l3.5-3.5' },
    right: { line: 'M6.5 4.5L10 8l-3.5 3.5' },
    more: { fill: 'M3.5 6.8a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4zM8 6.8a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4zM12.5 6.8a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4z' },
    effects: { line: 'M2 4.5h6.2M12 4.5h2M2 11.5h2M7.8 11.5H14M10.1 2.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8zM5.9 9.6a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8z' },
    keys: { line: 'M5 2.5h4.4v4.4H5zM1.2 9h4v4.4h-4zM6.2 9h4v4.4h-4zM11.2 9h3.6v4.4h-3.6z' },
    compare: { line: 'M2.5 3.5h11v9h-11zM8 1.8v12.4', fill: 'M8 3.5h5.5v9H8z' },
    sidebar: { line: 'M2 3h12v10H2zM10 3v10' },
    split: { line: 'M8 1.5v13M5.5 4.5H2v7h3.5M10.5 4.5H14v7h-3.5' },
    plus: { line: 'M8 3v10M3 8h10' },
    montage: { line: 'M1.8 4.5h5v7h-5zM9.2 4.5h5v7h-5z' },
    export: { line: 'M8 2.5v7.5M5 7l3 3 3-3M2.5 11.5v2h11v-2' },
    check: { line: 'M3 8.5l3.2 3.2L13 4.8' },
  } satisfies Record<string, { line?: string; fill?: string }>;

  export type IconName = keyof typeof ICONS;
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props();
  const icon: { line?: string; fill?: string } = $derived(ICONS[name]);
</script>

<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
  {#if icon.fill}<path d={icon.fill} fill="currentColor" fill-rule="evenodd" />{/if}
  {#if icon.line}
    <path d={icon.line} fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" stroke-linecap="round" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    flex: none;
  }
</style>
