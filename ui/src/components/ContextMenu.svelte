<script lang="ts">
  // The menu of a right-click, at the pointer. What is in it comes from lib/menus.svelte.ts.
  import { context } from '../lib/menus.svelte';
  import Menu from './Menu.svelte';

  const { at } = $derived(context);
  let node = $state<HTMLElement>();

  /** Where the focus goes back to. */
  let before: HTMLElement | null = null;

  function place(menu: HTMLElement) {
    node = menu;
    before = document.activeElement as HTMLElement | null;
    const { width, height } = menu.getBoundingClientRect();
    menu.style.left = `${Math.max(4, Math.min(at!.x, innerWidth - width - 4))}px`;
    // Upwards from the pointer where there is no room below it, as Windows does it.
    menu.style.top = `${Math.max(4, at!.y + height > innerHeight - 4 ? at!.y - height : at!.y)}px`;
  }

  function hide() {
    context.at = null;
    before?.focus({ preventScroll: true });
  }

  const outside = (e: Event) => at && !node?.contains(e.target as Node) && (context.at = null);
</script>

<svelte:window onpointerdowncapture={outside} onwheelcapture={outside} onblur={() => (context.at = null)} onresize={() => (context.at = null)} />

{#if at}
  {#key at}<Menu label={at.label} entries={at.entries} look="context" pointer {hide} attach={place} />{/key}
{/if}

<style>
  :global(.popup.context) {
    position: fixed;
    z-index: 40;
    min-width: 200px;
    max-height: calc(100vh - 8px);
  }
</style>
