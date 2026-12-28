<script lang="ts">
  let { on, label, title, id, describedby, disabled = false, change }: {
    on: boolean;
    label: string;
    title?: string;
    id?: string;
    /** The id of an explanation. */
    describedby?: string;
    disabled?: boolean;
    change: (on: boolean) => void;
  } = $props();
</script>

<button {id} {disabled} type="button" role="switch" aria-checked={on} aria-label={label} aria-describedby={describedby} {title} onclick={() => change(!on)}>
  <span></span>
</button>

<style>
  button {
    width: 26px;
    height: 14px;
    padding: 2px;
    border-radius: 7px;
    background: var(--rail);
    flex: none;
  }

  button[aria-checked='true'] {
    background: var(--accent);
  }

  span {
    display: block;
    width: 10px;
    height: 10px;
    border-radius: 5px;
    background: #fff;
    transition: transform 80ms;
  }

  button[aria-checked='true'] span {
    background: var(--on-accent);
    transform: translateX(12px);
  }
</style>
