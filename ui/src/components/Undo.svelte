<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { clipLabel, plural } from '../lib/format';
  import Icon from './Icon.svelte';

  const what = $derived.by(() => {
    const { clips = [], montage } = app.deleted ?? {};
    if (montage) return montage.name;
    return clips.length === 1 ? clipLabel(clips[0]) : plural(clips.length, 'clip');
  });
</script>

<div role="status">
  {#if app.deleted}
    <p>
      <span>Deleted {what}</span>
      <button type="button" class="button" title="Undo delete (Ctrl+Z)" onclick={() => app.undoDelete()}><Icon name="undo" />Undo</button>
    </p>
  {/if}
</div>

<style>
  p {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 44px;
    padding: 0 12px;
    border-top: 1px solid var(--line);
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
