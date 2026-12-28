<script lang="ts">
  import type { RecordingState } from '../lib/bindings/RecordingState';

  let { state }: { state: RecordingState } = $props();
</script>

<span class={state}></span>

<style>
  span {
    width: 8px;
    height: 8px;
    border-radius: 4px;
    background: var(--dim);
    flex: none;
  }

  .recording {
    background: var(--red);
  }

  .starting,
  .paused {
    background: var(--amber);
  }

  .failed {
    background: none;
    border: 2px solid var(--red-text);
  }
</style>
