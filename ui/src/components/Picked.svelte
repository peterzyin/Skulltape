<script lang="ts">
  // What can be done with the clips that were chosen in the list.
  import { app } from '../lib/app.svelte';
  import { plural } from '../lib/format';
  import CommandButton from './CommandButton.svelte';
  import Icon from './Icon.svelte';

  const clips = $derived(app.pickedClips);
</script>

{#if clips.length && !app.extending}
  <div class="picked" role="group" aria-label="Selected clips">
    <b>{plural(clips.length, 'clip')}</b>
    <CommandButton id="newMontage" look="primary" label="Montage" hint="Put them into one timeline" />
    <button type="button" class="button" title="Export each into a file of its own, in original quality" aria-label="Export each" disabled={app.jobRunning} onclick={() => void app.exportEach(clips)}>
      <span class="short"><Icon name="export" /></span><span class="long">Export each</span>
    </button>
    <CommandButton id="favourite" icon="star" />
    <CommandButton id="delete" icon="trash" />
  </div>
{/if}

<style>
  .picked {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    /* As high as the bar under the video. */
    height: 44px;
    padding: 0 8px 0 12px;
    border-top: 1px solid var(--line);
    white-space: nowrap;
  }

  b {
    overflow: hidden;
    margin-right: auto;
    text-overflow: ellipsis;
    color: var(--text-strong);
    font-weight: 600;
  }

  .picked :global(.button) {
    flex: none;
    padding: 0 8px;
  }

  .picked :global(.button.primary) {
    padding: 0 12px;
  }

  .short {
    display: none;
  }

  @container list (width < 290px) {
    .short {
      display: block;
    }

    .long {
      display: none;
    }
  }
</style>
