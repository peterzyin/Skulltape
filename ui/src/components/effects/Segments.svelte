<script lang="ts">
  let { options, value, label, change }: {
    options: [string, string][];
    value: string;
    label: string;
    change: (value: string) => void;
  } = $props();
</script>

<div role="group" aria-label={label}>
  {#each options as [option, name] (option)}
    <button type="button" aria-pressed={option === value} onclick={() => change(option)}>{name}</button>
  {/each}
</div>

<style>
  div {
    display: flex;
    width: 100%;
    padding: 2px;
    border-radius: 5px;
    background: var(--input);
  }

  button {
    flex: 1 1 auto;
    height: 18px;
    padding: 0 5px;
    border-radius: 3px;
    color: var(--text-2);
    white-space: nowrap;
  }

  button:hover {
    color: var(--text-top);
  }

  button[aria-pressed='true'] {
    background: var(--field-line);
    color: var(--text-top);
  }
</style>
