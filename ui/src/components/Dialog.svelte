<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, width, close, children }: { title: string; width: number; close: () => void; children: Snippet } = $props();

  function open(node: HTMLDialogElement) {
    node.showModal();
    // Not its first button: the ring around it would look like a choice already made.
    node.focus();
  }
</script>

<dialog aria-label={title} tabindex="-1" style:width="{width}px" onclose={close} {@attach open}>
  <h2>{title}</h2>
  {@render children()}
</dialog>

<style>
  dialog {
    display: flex;
    flex-direction: column;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 32px);
    margin: auto;
    padding: 0;
    border: 1px solid var(--popup-line);
    border-radius: 6px;
    background: var(--panel);
    color: inherit;
  }

  dialog:focus-visible {
    outline: none;
  }

  dialog::backdrop {
    background: #000000a6;
  }

  h2 {
    padding: 12px 16px;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }
</style>
