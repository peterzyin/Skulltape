<script lang="ts">
  import { openSettings } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { settingsLink } from '../lib/settings';
  import Icon from './Icon.svelte';
</script>

<div aria-live="polite">
  {#each app.status?.warnings ?? [] as warning (warning.code)}
    {const link = $derived(settingsLink(warning))}
    <p>
      <Icon name="warning" />
      {#if link}
        <span>{link.before}<button type="button" class="link" onclick={() => app.do(openSettings(link.section))}>Settings</button>{link.after}</span>
      {:else}
        {warning.message}
      {/if}
    </p>
  {/each}
  {#if app.error}
    <p class="error">
      <Icon name="warning" />{app.error}
      <button class="icon-button" title="Dismiss" aria-label="Dismiss" onclick={() => (app.error = '')}>
        <Icon name="close" />
      </button>
    </p>
  {/if}
</div>

<style>
  p {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    margin-top: 2px;
    padding: 4px 8px 4px 9px;
    background: var(--panel);
    color: var(--amber);
    user-select: text;
  }

  .error {
    color: var(--red-text);
  }

  .icon-button {
    margin: -4px 0 -4px auto;
  }
</style>
