<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { updateButton } from '../lib/update';

  const button = $derived(app.update && updateButton(app.update, app.jobRunning));
  const progress = $derived(app.update?.progress ?? null);
</script>

{#if button}
  <button
    type="button"
    class={['button', { running: progress !== null }]}
    style:--done={progress === null ? null : `${progress * 100}%`}
    title={button.hint}
    disabled={button.disabled}
    onclick={() => app.installUpdate()}
  >
    {button.label}
  </button>
{/if}

<style>
  .button {
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 600;
  }

  .button:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  /* At work, not switched off. */
  .running {
    min-width: 112px;
    /* Two colours that the same text can be read on, in any theme. */
    background: linear-gradient(to right, var(--selected) var(--done), var(--raised) var(--done));
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
    opacity: 1;
  }
</style>
