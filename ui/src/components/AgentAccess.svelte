<script lang="ts">
  import { onMount } from 'svelte';
  import * as api from '../lib/api';
  import { agentCommand, agentConfig } from '../lib/settings';

  let { fail }: { fail: (error: unknown) => void } = $props();
  let cli = $state('');
  let copied = $state(false);

  onMount(() => void api.agentInfo().then((info) => (cli = info.cli), fail));

  /** The older way, for when the page may not use the clipboard directly. */
  function copySelected(text: string): boolean {
    const field = document.createElement('textarea');
    field.value = text;
    document.body.append(field);
    field.select();
    const done = document.execCommand('copy');
    field.remove();
    return done;
  }

  async function copy(text: string) {
    copied = false;
    const done = await navigator.clipboard.writeText(text).then(() => true, () => copySelected(text));
    copied = done;
    if (!done) fail('the text could not be copied');
  }
</script>

{#if cli}
  <div>
    <button type="button" class="button" onclick={() => copy(agentCommand(cli))}>Copy Claude Code command</button>
    <button type="button" class="button" onclick={() => copy(agentConfig(cli))}>Copy MCP config</button>
    <span role="status">{copied ? 'Copied' : ''}</span>
  </div>
{/if}

<style>
  div {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 4px 0 8px;
  }

  span {
    color: var(--green-text);
  }
</style>
