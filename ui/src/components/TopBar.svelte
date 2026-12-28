<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { statusTitle } from '../lib/format';
  import CommandButton from './CommandButton.svelte';
  import Logo from './Logo.svelte';
  import MenuBar from './MenuBar.svelte';
  import StateDot from './StateDot.svelte';
  import UpdateButton from './UpdateButton.svelte';
  import WindowButtons from './WindowButtons.svelte';

  // Only what keeps clips from being made. The settings and the tray tell the rest.
  const status = $derived(app.status?.state === 'paused' || app.status?.state === 'failed' ? app.status : null);
</script>

<!-- Empty space and texts drag the window, as a title bar does. -->
<header data-tauri-drag-region>
  <div class="logo" data-tauri-drag-region><Logo /></div>
  <MenuBar />
  <div class="state" role="status" data-tauri-drag-region>
    {#if status}
      <StateDot state={status.state} />
      <span class="what" title={statusTitle(status)} data-tauri-drag-region>{statusTitle(status)}</span>
    {/if}
  </div>
  {#if status?.state === 'paused'}<CommandButton id="pause" look="plain" label="Resume" />{/if}
  <div class="end">
    <UpdateButton offer={app.update} exporting={app.jobRunning} install={() => app.installUpdate()} />
    <CommandButton id="sidebar" icon="sidebar" />
    <CommandButton id="settings" icon="gear" />
    <WindowButtons closeHint="Close to tray" />
  </div>
</header>

<style>
  header {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    height: 36px;
    padding-left: 6px;
    background: var(--panel);
    white-space: nowrap;
  }

  .end :global([aria-pressed='true']) {
    background: var(--raised-hover);
    color: var(--text-top);
  }

  .logo {
    display: flex;
    margin-right: -8px;
    padding-left: 8px;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    margin-left: 10px;
    font-size: 13px;
    font-weight: 500;
  }

  .what {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .end {
    display: flex;
    align-self: stretch;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }
</style>
