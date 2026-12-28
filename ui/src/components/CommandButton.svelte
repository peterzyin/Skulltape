<script lang="ts">
  import { COMMANDS, isEnabled, type CommandId } from '../lib/commands';
  import Icon, { type IconName } from './Icon.svelte';

  // With a `look`, a button with text; without, only an icon.
  let { id, icon, look, hint, label }: {
    id: CommandId;
    icon?: IconName;
    look?: 'plain' | 'primary';
    /** Said in the tooltip instead of the label. */
    hint?: string;
    label?: string;
  } = $props();

  const command = $derived(COMMANDS[id]);
  const name = $derived(label ?? command.label);
</script>

<button
  type="button"
  class={look ? ['button', { primary: look === 'primary' }] : 'icon-button'}
  title={(hint ?? name) + (command.keys ? ` (${command.keys})` : '')}
  aria-label={name}
  aria-pressed={command.checked?.()}
  disabled={!isEnabled(id)}
  onclick={() => command.run()}
>
  {#if icon}<Icon name={icon} />{/if}{#if look}{name}{/if}
</button>
