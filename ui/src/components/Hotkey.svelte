<script lang="ts">
  import { accelerator, hotkeyProblem } from '../lib/settings';

  let { id, value = $bindable() }: { id: string; value: string } = $props();
  let listening = $state(false);
  let problem = $state('');

  function onkeydown(e: KeyboardEvent) {
    if (!listening || e.key === 'Tab') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      listening = false;
      return;
    }
    const pressed = accelerator(e);
    if (!pressed) return;
    problem = hotkeyProblem(pressed) ?? '';
    if (problem) return;
    value = pressed;
    listening = false;
  }

  function stop() {
    listening = false;
    problem = '';
  }
</script>

<span>
  {#if value && !listening}
    <button type="button" class="link" onclick={() => (value = '')}>Clear</button>
  {/if}
  <button
    {id}
    type="button"
    class={['field', { listening }]}
    onclick={() => (listening = true)}
    {onkeydown}
    onblur={stop}
    aria-describedby="{id}-problem {id}-hint"
  >
    {listening ? 'Press the keys' : value || 'None'}
  </button>
</span>
{#if problem}<p id="{id}-problem" role="alert">{problem}</p>{/if}

<style>
  span {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .field {
    min-width: 110px;
    font: 12px var(--mono);
    color: var(--value);
  }

  .listening {
    border-color: var(--accent);
    color: var(--text-2);
  }

  p {
    position: absolute;
    margin-top: 58px;
    padding: 6px 8px;
    border: 1px solid var(--red);
    border-radius: 4px;
    background: var(--input);
    color: var(--red-text);
  }
</style>
