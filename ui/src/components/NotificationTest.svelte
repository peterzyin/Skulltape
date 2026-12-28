<script lang="ts">
  import { onMount } from 'svelte';
  import * as api from '../lib/api';
  import Icon from './Icon.svelte';

  let { fail }: { fail: (error: unknown) => void } = $props();
  let allowed = $state(true);

  const check = () => api.notificationsAllowed().then((yes) => (allowed = yes), fail);
  onMount(() => void check());
</script>

<!-- The user comes back from the Windows settings. -->
<svelte:window onfocus={check} />

{#if !allowed}
  <div class="blocked" role="alert">
    <Icon name="warning" />
    <span>Notifications are off in Windows.</span>
    <button type="button" class="button" onclick={() => api.openNotificationSettings().catch(fail)}>Windows settings</button>
  </div>
{/if}
<div class="row">
  <span>Test notification</span>
  <button type="button" class="button" disabled={!allowed} onclick={() => api.testNotification().catch(fail)}>Send</button>
</div>

<style>
  div {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 34px;
  }

  .blocked {
    color: var(--amber);
  }

  .blocked span {
    flex: 1;
  }

  .blocked .button {
    color: var(--text);
  }

  .row {
    justify-content: space-between;
  }
</style>
