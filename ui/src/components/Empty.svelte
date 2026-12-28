<script lang="ts">
  import { app } from '../lib/app.svelte';
  import Undo from './Undo.svelte';

  const settings = $derived(app.settings);
  const least = $derived(settings && settings.minKills > 1 ? `at least ${settings.minKills} kills` : 'a kill');
</script>

<main>
  <div>
    <h1>No clips yet</h1>
    {#if settings}
      <p>Play CS2 and every round with {least} shows up here. You can close this window.</p>
      {#if settings.keepHotkey}
        <p>Press <kbd>{settings.keepHotkey}</kbd> to keep a round without a kill.</p>
      {/if}
    {/if}
    <Undo />
  </div>
</main>

<style>
  main {
    flex: 1;
    display: grid;
    place-content: center;
    margin-top: 3px;
    background: var(--panel);
  }

  main > div {
    width: min(520px, 100vw - 48px);
    font-size: 13px;
    line-height: 1.55;
  }

  h1 {
    margin-bottom: 14px;
    font-size: 17px;
    font-weight: 600;
    color: var(--text-strong);
  }

  p {
    margin-top: 6px;
    color: var(--text-2);
  }

  kbd {
    color: var(--text);
    font: 12px var(--mono);
    user-select: text;
  }
</style>
