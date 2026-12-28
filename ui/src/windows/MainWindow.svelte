<script lang="ts">
  import Actions from '../components/Actions.svelte';
  import ClipList from '../components/ClipList.svelte';
  import ConfirmDelete from '../components/ConfirmDelete.svelte';
  import ContextMenu from '../components/ContextMenu.svelte';
  import Empty from '../components/Empty.svelte';
  import Notices from '../components/Notices.svelte';
  import Setup from '../components/Setup.svelte';
  import Sidebar from '../components/Sidebar.svelte';
  import Splitter from '../components/Splitter.svelte';
  import Timeline from '../components/Timeline.svelte';
  import TitleBar from '../components/TitleBar.svelte';
  import TopBar from '../components/TopBar.svelte';
  import Viewer from '../components/Viewer.svelte';
  import { app } from '../lib/app.svelte';
  import { carry } from '../lib/carry.svelte';
  import { runKeys } from '../lib/commands';
  import { clipLabel } from '../lib/format';
  import { keyName } from '../lib/keys';
  import { LIMITS } from '../lib/layout';

  /** Second keys for the same command, as other programs have them. */
  const ALSO: Record<string, string> = { F11: 'F', 'Ctrl+Shift+Z': 'Ctrl+Y' };

  const { layout } = app;

  let listWidth = $state(0);
  let stageWidth = $state(0);
  let panelWidth = $state(0);
  const px = (size: number | null) => (size === null ? null : `${size}px`);
  /** How wide a part can get before the picture is too small. */
  const widest = (part: 'list' | 'panel', width: number) =>
    Math.max(LIMITS[part].min, Math.min(LIMITS[part].max, width + stageWidth - LIMITS.stage.min));

  /** Only the picture gives or takes the space: in a small window, the other side may be narrower than its saved size. */
  function resize(part: 'list' | 'panel', width: number) {
    const [other, now] = part === 'list' ? (['panel', panelWidth] as const) : (['list', listWidth] as const);
    if (layout.open && layout.sizes[other] !== null) layout.resize(other, now);
    layout.resize(part, width);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.altKey || e.metaKey || app.setup || document.querySelector('dialog[open]')) return;
    const target = e.target as HTMLElement;
    // Focused controls keep the keys they use themselves.
    if (target.matches('button') && (e.key === ' ' || e.key === 'Enter')) return;
    if (target.matches('input[type=range]') && e.key.startsWith('Arrow')) return;
    if (target.matches('input:not([type=range]), select')) return;
    // An error text may be selected to copy it.
    if (e.ctrlKey && e.key === 'c' && getSelection()?.toString()) return;
    if (runKeys(ALSO[keyName(e)] ?? keyName(e))) e.preventDefault();
  }

  /** A clicked button does not take the focus, or Space would press it again instead of playing. */
  function onmousedown(e: MouseEvent) {
    if (!app.setup && (e.target as HTMLElement).closest('button')) e.preventDefault();
  }
</script>

<!-- The browser leaves fullscreen by itself on Escape. -->
<svelte:document onfullscreenchange={() => !document.fullscreenElement && (app.fullscreen = false)} />
<svelte:window {onkeydown} {onmousedown} />

{#if carry.clips.length}
  <div class={['carried', { left: carry.x > innerWidth - 200 }]} style:left="{carry.x}px" style:top="{carry.y}px">
    {carry.clips.length === 1 ? clipLabel(carry.clips[0]) : `${carry.clips.length} clips`}
  </div>
{/if}

{#if app.asking}<ConfirmDelete />{/if}
<ContextMenu />

{#if app.setup}
  <div class="window">
    <TitleBar title="Skulltape" />
    <Setup settings={app.settings!} close={() => (app.setupAgain = false)} />
  </div>
{:else}
  <div class="window">
    <TopBar />
    <Notices />
    {#if app.groups?.length === 0 && !app.libraryError}
      <Empty />
    {:else}
      <main class={{ wide: layout.open }} style:--list={px(layout.sizes.list)} style:--side={px(layout.sizes.panel)}>
        <div class="part" bind:clientWidth={listWidth}><ClipList /></div>
        <Splitter
          axis="x"
          label="Width of the clip list"
          size={listWidth}
          min={LIMITS.list.min}
          max={widest('list', listWidth)}
          grows={1}
          change={(px) => resize('list', px)}
          reset={() => layout.resize('list', null)}
        />
        <div class={['stage', { fullscreen: app.fullscreen }]} bind:clientWidth={stageWidth}>
          <Viewer />
          <Timeline />
          <Actions />
        </div>
        {#if layout.open}
          <Splitter
            axis="x"
            label="Width of the sidebar"
            size={panelWidth}
            min={LIMITS.panel.min}
            max={widest('panel', panelWidth)}
            grows={-1}
            change={(px) => resize('panel', px)}
            reset={() => layout.resize('panel', null)}
          />
          <div class="part" style:--panel-width="{panelWidth}px" bind:clientWidth={panelWidth}><Sidebar /></div>
        {/if}
      </main>
    {/if}
  </div>
{/if}

<style>
  main {
    flex: 1;
    display: grid;
    /* The smallest widths are those of LIMITS in lib/layout.ts. In a small window, the sides give way first. */
    --left: minmax(240px, var(--list, clamp(264px, 23vw, 340px)));
    grid-template-columns: var(--left) 3px minmax(400px, 1fr);
    grid-template-rows: minmax(0, 1fr);
    min-height: 0;
    margin-top: 3px;
  }

  main.wide {
    grid-template-columns: var(--left) 3px minmax(400px, 1fr) 3px minmax(260px, var(--side, clamp(280px, 24vw, 330px)));
  }

  .carried {
    position: fixed;
    z-index: 30;
    max-width: 280px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 5px 10px;
    border-radius: 4px;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 600;
    transform: translate(10px, 8px);
    white-space: nowrap;
    pointer-events: none;
  }

  .carried.left {
    transform: translate(calc(-100% - 10px), 8px);
  }

  .part {
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }

  /* In fullscreen the stage leaves the grid, and the sidebar must not move into its place. */
  .stage ~ :global(.splitter) {
    grid-column: 4;
  }

  .stage ~ .part {
    grid-column: 5;
  }

  .stage {
    /* Its bars drop what does not fit, see `@container` in them. */
    container: stage / inline-size;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .stage.fullscreen {
    position: fixed;
    inset: 0;
    z-index: 10;
    background: #000;
  }
</style>
