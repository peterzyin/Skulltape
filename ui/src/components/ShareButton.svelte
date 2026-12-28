<script lang="ts">
  // "Copy, under 10 MB", and beside it a menu with the other sizes. Choosing one copies at once.
  import { app } from '../lib/app.svelte';
  import { COMMANDS, isEnabled, shareLimit } from '../lib/commands';
  import { shareSizes } from '../lib/settings';
  import CommandButton from './CommandButton.svelte';
  import Dropdown from './Dropdown.svelte';
  import Icon from './Icon.svelte';

  /** `note` is what to know about the original quality, `size` its size if it is known. */
  let { size, note }: { size: string; note: string } = $props();

  const limit = $derived(shareLimit());
  const entries = $derived([
    ...shareSizes(limit).map((mb) => ({
      label: `Under ${mb} MB`,
      checked: mb === limit,
      keys: mb === limit ? COMMANDS.copy.keys : '',
      run: () => app.shareAt(mb),
    })),
    '-' as const,
    { label: `Original quality${size && `, about ${size}`}`, keys: COMMANDS.copyOriginal.keys, run: COMMANDS.copyOriginal.run },
  ]);
</script>

<div class="split">
  <CommandButton id="copy" look="primary" hint="Copy a file under {limit} MB, ready to paste" />
  <Dropdown label="Copy at another size" look="button primary arrow" {entries} {note} up right disabled={!isEnabled('copy')}>
    <Icon name="down" />
  </Dropdown>
</div>

<style>
  .split {
    display: flex;
    flex: none;
    gap: 1px;
  }

  .split > :global(.button:first-child) {
    border-radius: 13px 0 0 13px;
    padding-right: 11px;
  }

  .split :global(.arrow) {
    border-radius: 0 13px 13px 0;
    padding: 0 7px 0 5px;
  }

  .split :global(.arrow[aria-expanded='true']) {
    background: var(--accent-hover);
  }

  .split :global(.popup) {
    min-width: 260px;
  }
</style>
