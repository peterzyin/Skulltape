<script lang="ts">
  // Asked before a montage goes, or several clips at once. One clip can go without: it is quick to undo.
  import { app } from '../lib/app.svelte';
  import { plural } from '../lib/format';
  import Dialog from './Dialog.svelte';

  const { clips, montage } = $derived(app.asking!);
  const what = $derived(montage ? 'montage' : plural(clips.length, 'clip'));
  const parts = $derived(montage ? app.reel.blocksOf(montage).length : 0);

  function answer(e: SubmitEvent) {
    e.preventDefault();
    const { clips, montage } = app.asking!;
    app.asking = null;
    void (montage ? app.deleteMontage(montage) : app.delete(clips));
  }
</script>

<Dialog title="Delete {montage?.name ?? what}?" width={360} close={() => (app.asking = null)}>
  <form onsubmit={answer}>
    <p>
      {#if montage}
        {parts === 1 ? 'Its clip stays' : `Its ${parts} clips stay`} in your list.
      {:else}
        They go to the Recycle Bin, if this drive has one.
      {/if}
    </p>
    <div class="answers">
      <button type="button" class="button" onclick={() => (app.asking = null)}>Cancel</button>
      <button type="submit" class="button primary danger">Delete {what}</button>
    </div>
  </form>
</Dialog>

<style>
  form {
    padding: 0 16px 14px;
  }

  .answers {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
