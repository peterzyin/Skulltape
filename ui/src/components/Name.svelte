<script lang="ts">
  // The name of the open clip or montage. A click changes it.
  import { app } from '../lib/app.svelte';

  let { name, named, label, placeholder }: {
    name: string;
    /** Given by the user. */
    named: boolean;
    label: string;
    /** What stands there without a name. */
    placeholder?: string;
  } = $props();

  function onkeydown(e: KeyboardEvent) {
    // Enter may also belong to a Japanese or Chinese word that is not finished.
    if (e.key === 'Enter' && !e.isComposing) app.endNaming();
    else if (e.key === 'Escape') app.endNaming(false);
    e.stopPropagation();
  }

  /** Leaving the field may come after another name was begun. */
  const leave = (id: string) => app.naming?.id === id && app.endNaming();
</script>

{#if app.naming}
  {#key app.naming.id}
    {const { id } = app.naming}
    <input
      class="field"
      aria-label={label}
      {placeholder}
      maxlength="80"
      autocomplete="off"
      spellcheck="false"
      bind:value={app.naming.text}
      {onkeydown}
      onblur={() => leave(id)}
      {@attach (node) => (node.focus(), node.select())}
    />
  {/key}
{:else}
  <button type="button" class={{ named }} title="Rename (F2)" onclick={() => app.startNaming()}>{name}</button>
{/if}

<style>
  button {
    overflow: hidden;
    max-width: 45%;
    padding: 0 4px;
    /* The kills that follow belong to it. */
    margin: 0 -12px 0 -4px;
    border-radius: 3px;
    font-size: 13px;
    font-weight: 500;
    text-overflow: ellipsis;
  }

  .named {
    margin-right: -4px;
    color: var(--text-top);
    font-weight: 600;
  }

  button:hover {
    background: var(--raised);
  }

  .field {
    width: 220px;
    height: 20px;
    margin: -1px 0 -1px -5px;
    padding: 0 4px;
    user-select: text;
  }
</style>
