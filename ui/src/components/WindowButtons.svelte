<script lang="ts">
  import { onMount } from 'svelte';
  import { win } from '../lib/api';
  import Icon from './Icon.svelte';

  // Settings and About have a fixed size.
  let { fixed = false, closeHint = 'Close' }: { fixed?: boolean; closeHint?: string } = $props();

  let maximised = $state(false);
  const label = $derived(maximised ? 'Restore' : 'Maximise');
  onMount(() => {
    if (!fixed) win.onMaximised((now) => (maximised = now));
  });
</script>

<div>
  <button type="button" tabindex="-1" title="Minimise" aria-label="Minimise" onclick={() => win.minimise()}><Icon name="minimise" /></button>
  {#if !fixed}
    <button type="button" tabindex="-1" title={label} aria-label={label} onclick={() => win.toggleMaximise()}>
      <Icon name={maximised ? 'restore' : 'maximise'} />
    </button>
  {/if}
  <button type="button" tabindex="-1" class="close" title={closeHint} aria-label="Close" onclick={() => win.close()}><Icon name="close" /></button>
</div>

<style>
  div {
    display: flex;
    align-self: stretch;
    flex: none;
  }

  button {
    display: grid;
    place-items: center;
    width: 42px;
    color: var(--icon);
  }

  button:hover {
    background: var(--raised);
    color: var(--text-top);
  }

  .close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
