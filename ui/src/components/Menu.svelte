<script lang="ts" module>
  export type Entry = {
    label: string;
    /** Shown at the right, for example a shortcut. */
    keys?: string;
    /** Writes the label in this font. */
    font?: string;
    /** Present for one of several choices. */
    checked?: boolean;
    disabled?: boolean;
    /** The mouse or the keyboard is on it. */
    enter?: () => void;
    run: () => void;
  };
</script>

<script lang="ts">
  // An open menu. The arrow keys move through it, Escape closes it.
  import type { Attachment } from 'svelte/attachments';
  import type { ClassValue } from 'svelte/elements';
  import Icon from './Icon.svelte';

  let { label, entries, note = '', pointer = false, look, style, hide, attach }: {
    label: string;
    /** `-` is a line between groups. */
    entries: (Entry | '-')[];
    note?: string;
    /** Opened with the mouse, so nothing is chosen yet. */
    pointer?: boolean;
    look?: ClassValue;
    style?: string;
    /** With `back`, the keyboard goes on where it was. */
    hide: (back: boolean) => void;
    attach?: Attachment<HTMLElement>;
  } = $props();

  function focusFirst(menu: HTMLElement) {
    const all = pointer ? [] : items(menu);
    (all.find((n) => n.ariaChecked === 'true') ?? all[0] ?? menu).focus();
  }

  const items = (menu: HTMLElement) => [...menu.querySelectorAll<HTMLElement>('.item:not([aria-disabled=true])')];

  function choose(entry: Entry) {
    if (entry.disabled) return;
    hide(false);
    entry.run();
  }

  function onkeydown(e: KeyboardEvent) {
    // The window has other uses for the same keys.
    e.stopPropagation();
    const all = items(e.currentTarget as HTMLElement);
    const at = all.indexOf(document.activeElement as HTMLElement);
    const keys: Record<string, () => void> = {
      ArrowDown: () => all[(at + 1) % all.length]?.focus(),
      ArrowUp: () => all.at(Math.max(at, 0) - 1)?.focus(),
      Home: () => all[0]?.focus(),
      End: () => all.at(-1)?.focus(),
      Escape: () => hide(true),
      Tab: () => hide(true),
    };
    // Enter and Space press the focused button, as always.
    if (!keys[e.key]) return;
    e.preventDefault();
    keys[e.key]();
  }
</script>

<div class={['popup', look]} {style} role="menu" tabindex="-1" aria-label={label} {onkeydown} {@attach attach} {@attach focusFirst}>
  {#each entries as entry, i (i)}
    {#if entry === '-'}
      <div class="line" role="separator"></div>
    {:else}
      <button
        type="button"
        class="item"
        role={entry.checked === undefined ? 'menuitem' : 'menuitemradio'}
        tabindex="-1"
        aria-checked={entry.checked}
        aria-disabled={entry.disabled}
        onpointerenter={(e) => !entry.disabled && e.currentTarget.focus()}
        onfocus={entry.enter}
        onclick={() => choose(entry)}
      >
        <span>{#if entry.checked}<Icon name="check" />{/if}</span>
        <span class="text" style:font-family={entry.font} title={entry.label.length > 32 ? entry.label : undefined}>{entry.label}</span>
        <span class="keys">{entry.keys ?? ''}</span>
      </button>
    {/if}
  {/each}
  {#if note}<p>{note}</p>{/if}
</div>

<style>
  .popup {
    width: max-content;
    overflow-y: auto;
  }

  .popup:focus {
    outline: none;
  }

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  p {
    max-width: 290px;
    padding: 2px 10px 6px 28px;
    color: var(--text-2);
    white-space: normal;
  }
</style>
