<script lang="ts">
  // A name and whatever belongs beside it, in the columns of ParamRow.
  import type { Snippet } from 'svelte';
  import Label from '../Label.svelte';

  let { id, text, hint, children }: { id: string; text: string; hint?: string; children: Snippet } = $props();
</script>

<div class="row">
  <Label {id} {text} {hint} />
  <span class="wide">{@render children()}</span>
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: 78px minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    min-height: 26px;
    color: var(--icon);
    white-space: nowrap;
  }

  .wide {
    display: flex;
    margin: 2px 0;
    color: var(--text);
  }
</style>
