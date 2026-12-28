<script lang="ts">
  // A section of the keys tab that folds away.
  import type { Snippet } from 'svelte';
  import { app } from '../../lib/app.svelte';
  import Icon from '../Icon.svelte';

  let { id, title, first = true, children }: { id: string; title: string; /** Open until the user closes it. */ first?: boolean; children: Snippet } = $props();

  const name = $derived(`keys-${id}`);
  const open = $derived(app.look.isOpen(name, first));
</script>

<section aria-label={title}>
  <button type="button" aria-expanded={open} aria-controls={name} onclick={() => app.look.fold(name, !open)}>
    <span class={['arrow', { open }]}><Icon name="right" /></span>{title}
  </button>
  {#if open}<div id={name}>{@render children()}</div>{/if}
</section>

<style>
  section {
    border-bottom: 1px solid var(--line);
  }

  button {
    display: flex;
    align-items: center;
    gap: 2px;
    width: 100%;
    height: 32px;
    padding: 0 12px 0 8px;
    color: var(--text-strong);
    font-weight: 500;
  }

  button:hover {
    color: var(--text-top);
  }

  button:focus-visible {
    outline-offset: -2px;
  }

  .arrow {
    color: var(--dim);
    transition: transform 80ms;
  }

  .arrow.open {
    transform: rotate(90deg);
  }

  div {
    padding: 0 12px 10px 26px;
  }
</style>
