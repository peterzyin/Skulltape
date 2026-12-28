<script lang="ts">
  // The tabs beside the player, and what the chosen one shows.
  import type { Component } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { COMMANDS } from '../lib/commands';
  import { isPlain, withoutKeys } from '../lib/effects/table';
  import { PANELS, type PanelId } from '../lib/panels';
  import EffectsPanel from './effects/EffectsPanel.svelte';
  import KeysPanel from './keys/KeysPanel.svelte';
  import Icon from './Icon.svelte';

  const CONTENT: Record<PanelId, Component> = { effects: EffectsPanel, keys: KeysPanel };
  const { layout } = app;
  const Content = $derived(CONTENT[layout.tab]);
  /** The open clip has something from this tab. */
  const used = $derived<Record<PanelId, boolean>>({ effects: !isPlain(withoutKeys(app.look.saved)), keys: !!app.clip?.keys && !!app.look.saved?.keys.on });
</script>

<aside aria-label="Sidebar">
  <div class="tabs" role="tablist">
    {#each PANELS as { id, icon } (id)}
      <button
        type="button"
        role="tab"
        id="tab-{id}"
        class={{ used: used[id] }}
        title="{COMMANDS[id].label} ({COMMANDS[id].keys})"
        aria-selected={layout.tab === id}
        aria-controls="sidebar-content"
        onclick={() => layout.show(id)}
      >
        <Icon name={icon} />{COMMANDS[id].label}
      </button>
    {/each}
  </div>
  <div class="content" id="sidebar-content" role="tabpanel" aria-labelledby="tab-{layout.tab}"><Content /></div>
</aside>

<style>
  aside,
  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .content {
    flex: 1;
  }

  .tabs {
    display: flex;
    flex: none;
    gap: 16px;
    height: 34px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
  }

  .tabs button {
    display: flex;
    align-items: center;
    gap: 6px;
    /* Over the line below. */
    margin-bottom: -1px;
    border-bottom: 2px solid transparent;
    font-size: 13px;
    color: var(--text-2);
  }

  .tabs button:hover {
    color: var(--text-top);
  }

  .tabs button[aria-selected='true'] {
    border-color: var(--text-strong);
    color: var(--text-strong);
  }

  .tabs .used :global(svg) {
    color: var(--value);
  }

  .tabs button:focus-visible {
    outline-offset: -2px;
  }
</style>
