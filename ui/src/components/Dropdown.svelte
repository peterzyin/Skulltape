<script lang="ts">
  // A button that opens a menu.
  import type { Snippet } from 'svelte';
  import Menu, { type Entry } from './Menu.svelte';

  let { label, look, entries, note = '', up = false, right = false, disabled = false, onopen, onclose, children }: {
    label: string;
    /** Classes of the button. */
    look: string;
    entries: (Entry | '-')[];
    note?: string;
    /** Opens upwards, or to the left from its right edge. */
    up?: boolean;
    right?: boolean;
    disabled?: boolean;
    onopen?: () => void;
    onclose?: () => void;
    children: Snippet;
  } = $props();

  let root = $state<HTMLElement>();
  let button = $state<HTMLElement>();
  let open = $state(false);

  function show() {
    open = true;
    onopen?.();
  }

  function hide(back: boolean) {
    if (!open) return;
    open = false;
    onclose?.();
    if (back) button!.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    e.stopPropagation();
    show();
  }
</script>

<svelte:window onpointerdown={(e) => !root!.contains(e.target as Node) && hide(false)} onblur={() => hide(false)} />

<div class="dropdown" bind:this={root}>
  <button
    type="button"
    class={look}
    title={label}
    aria-label={label}
    aria-haspopup="menu"
    aria-expanded={open}
    {disabled}
    bind:this={button}
    {onkeydown}
    onclick={() => (open ? hide(true) : show())}
  >
    {@render children()}
  </button>
  {#if open}<Menu {label} {entries} {note} look={['below', { up, right }]} {hide} />{/if}
</div>

<style>
  .dropdown {
    position: relative;
    display: flex;
    min-width: 0;
  }

  .dropdown > :global(.below) {
    top: calc(100% + 4px);
    left: 0;
    max-height: min(420px, 70vh);
  }

  .dropdown > :global(.below.right) {
    right: 0;
    left: auto;
  }

  .dropdown > :global(.below.up) {
    top: auto;
    bottom: calc(100% + 5px);
  }
</style>
