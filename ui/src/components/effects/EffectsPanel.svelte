<script lang="ts">
  import { app } from '../../lib/app.svelte';
  import { SECTIONS } from '../../lib/effects/table';
  import EffectSection from './EffectSection.svelte';
  import PresetBar from './PresetBar.svelte';

  const look = app.look;

  const { motion } = app;
  /** The keys have a tab of their own. */
  const sections = SECTIONS.filter((s) => s.key !== 'keys');

  $effect(() => {
    look.presets.read();
    return () => (look.tried = null);
  });

  /** What is being made, and why it may not show yet. */
  const status = $derived.by((): [string, string] | null => {
    const what = look.values.blur.on ? 'Blur' : 'Slow motion';
    switch (motion.state) {
      case 'working':
        return [`${what} ${Math.floor(motion.done * 100)}%`, 'Fills in from the playhead on. You can keep watching and editing'];
      case 'game':
        return [`${what} paused`, 'Goes on when CS2 is closed'];
      case 'failed':
        return [`${what} failed`, 'Change a value to try again. Exports are not affected'];
      default:
        return null;
    }
  });
</script>

<div class="panel">
  <div class="body">
    <PresetBar />
    {#if app.clip}
      <div class="sections">
        {#each sections as section (section.key)}
          <EffectSection {section} />
        {/each}
      </div>
    {/if}
  </div>

  <footer>
    <button type="button" class="button" disabled={!look.changed} onclick={() => look.apply(null)}>Reset all</button>
    {#if status}
      <span class={['status', motion.state]} role="status" title={status[1]}>{status[0]}</span>
    {/if}
  </footer>
</div>

<style>
  .panel {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-height: 0;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }

  .sections {
    /* From the names to the edge of the window. */
    --tip: min(280px, var(--panel-width) - 36px);
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 44px;
    padding: 0 12px;
    background: var(--panel);
  }

  .status {
    color: var(--text-2);
  }

  .status.failed {
    color: var(--red-text);
  }
</style>
