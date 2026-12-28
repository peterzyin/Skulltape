<script lang="ts">
  // Behaves like the menu bar of a Windows program: Alt or F10 goes to it and back, the arrow keys
  // move through it, and once a menu is open, pointing at another title opens that one.
  import { tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { COMMANDS, isEnabled, MENUS, type Command, type CommandId } from '../lib/commands';
  import Icon from './Icon.svelte';

  let bar = $state<HTMLElement>();
  let open = $state<number | null>(null);
  /** Where the focus goes back to. */
  let before: HTMLElement | null = null;
  let altAlone = false;

  const titles = () => [...bar!.querySelectorAll<HTMLElement>('.title')];
  const items = () => [...bar!.querySelectorAll<HTMLElement>('.item:not([aria-disabled=true])')];
  const inside = () => bar!.contains(document.activeElement);

  function enter() {
    if (!inside()) before = document.activeElement as HTMLElement | null;
  }

  function leave() {
    open = null;
    if (inside()) (document.activeElement as HTMLElement).blur();
    before?.focus();
    before = null;
  }

  async function show(menu: number, first: boolean) {
    enter();
    open = (menu + MENUS.length) % MENUS.length;
    titles()[open].focus();
    await tick();
    if (first) items()[0]?.focus();
  }

  function choose(id: CommandId) {
    if (!isEnabled(id)) return;
    leave();
    COMMANDS[id].run();
  }

  function moveInBar(step: number) {
    const at = titles().indexOf(document.activeElement as HTMLElement);
    const to = (at + step + MENUS.length) % MENUS.length;
    if (open === null) titles()[to].focus();
    else void show(to, true);
  }

  function moveInMenu(to: number) {
    const all = items();
    all[(to + all.length) % all.length]?.focus();
  }

  function onkeydown(e: KeyboardEvent) {
    const title = titles().indexOf(document.activeElement as HTMLElement);
    const item = items().indexOf(document.activeElement as HTMLElement);
    const keys: Record<string, () => void> = {
      ArrowLeft: () => (open === null ? moveInBar(-1) : void show(open - 1, true)),
      ArrowRight: () => (open === null ? moveInBar(1) : void show(open + 1, true)),
      ArrowDown: () => (title >= 0 ? void show(title, true) : moveInMenu(item + 1)),
      ArrowUp: () => (title >= 0 ? void show(title, true).then(() => moveInMenu(-1)) : moveInMenu(item - 1)),
      Home: () => moveInMenu(0),
      End: () => moveInMenu(-1),
      Enter: () => (title >= 0 ? void show(title, true) : (document.activeElement as HTMLElement).click()),
      Escape: () => {
        if (open === null) return leave();
        const from = open;
        open = null;
        titles()[from].focus();
      },
      Tab: leave,
    };
    keys[' '] = keys.Enter;
    const letter = () => {
      // The next entry that starts with this letter, or the menu if only the bar is active.
      const list = open === null ? titles() : items();
      const from = open === null ? title : item;
      const rest = [...list.slice(from + 1), ...list.slice(0, from + 1)];
      const hit = rest.find((n) => n.textContent!.trim().toLowerCase().startsWith(e.key.toLowerCase()));
      if (hit && open === null) void show(titles().indexOf(hit), true);
      else hit?.focus();
    };
    const action = keys[e.key] ?? (/^\w$/.test(e.key) && !e.ctrlKey && !e.altKey ? letter : undefined);
    if (!action) return;
    e.preventDefault();
    e.stopPropagation();
    action();
  }

  function onwindowkeydown(e: KeyboardEvent) {
    // The bar is covered then.
    if (app.fullscreen) return;
    altAlone = e.key === 'Alt' && !e.ctrlKey && !e.shiftKey;
    if (e.key === 'F10' && !e.shiftKey) {
      e.preventDefault();
      toggle();
    } else if (e.altKey && !e.ctrlKey && e.key.length === 1) {
      const menu = MENUS.findIndex((m) => m.label[0].toLowerCase() === e.key.toLowerCase());
      if (menu < 0) return;
      e.preventDefault();
      void show(menu, true);
    }
  }

  function onwindowkeyup(e: KeyboardEvent) {
    if (e.key !== 'Alt' || !altAlone) return;
    altAlone = false;
    e.preventDefault();
    toggle();
  }

  function toggle() {
    if (inside()) return leave();
    enter();
    titles()[0].focus();
  }
</script>

<svelte:window
  onkeydown={onwindowkeydown}
  onkeyup={onwindowkeyup}
  onpointerdown={(e) => {
    altAlone = false;
    if (open !== null && !bar!.contains(e.target as Node)) leave();
  }}
  onblur={() => open !== null && leave()}
/>

{#snippet entry(id: CommandId, { label, keys, checked }: Command, menu: number)}
  <button
    type="button"
    class="item"
    role={checked ? 'menuitemcheckbox' : 'menuitem'}
    tabindex="-1"
    aria-checked={checked?.()}
    aria-disabled={!isEnabled(id)}
    aria-keyshortcuts={keys?.replace('Ctrl', 'Control')}
    onpointerenter={(e) => (isEnabled(id) ? e.currentTarget.focus() : titles()[menu].focus())}
    onclick={() => choose(id)}
  >
    <span>{#if checked?.()}<Icon name="check" />{/if}</span>
    <span>{label}</span>
    <span class="keys">{keys ?? ''}</span>
  </button>
{/snippet}

<!-- svelte-ignore a11y_interactive_supports_focus (the titles take the focus) -->
<div class="bar" role="menubar" aria-label="Menu" bind:this={bar} {onkeydown}>
  {#each MENUS as { label, items }, i (label)}
    <div class="menu">
      <button
        type="button"
        class="title"
        role="menuitem"
        tabindex="-1"
        aria-haspopup="menu"
        aria-expanded={open === i}
        onpointerdown={(e) => {
          if (e.button === 0) open === i ? leave() : void show(i, false);
        }}
        onpointerenter={() => open !== null && open !== i && void show(i, false)}>{label}</button
      >
      {#if open === i}
        <div class="popup" role="menu" aria-label={label}>
          {#each items as id, n (id === '-' ? n : id)}
            {#if id === '-'}
              <div class="line" role="separator"></div>
            {:else}
              {@render entry(id, COMMANDS[id], i)}
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .bar {
    display: flex;
    align-self: center;
  }

  .menu {
    position: relative;
  }

  .title {
    height: 26px;
    padding: 0 9px;
    border-radius: 4px;
    font-size: 13px;
  }

  .title:hover,
  .title:focus,
  .title[aria-expanded='true'] {
    background: var(--raised);
    color: var(--text-top);
    outline: none;
  }

  .popup {
    top: 29px;
    left: 0;
    min-width: 230px;
  }
</style>
