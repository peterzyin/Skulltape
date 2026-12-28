<script lang="ts">
  import { reveal } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { isPlain } from '../lib/effects/table';
  import { bytes } from '../lib/format';
  import CommandButton from './CommandButton.svelte';
  import Icon from './Icon.svelte';
  import ShareButton from './ShareButton.svelte';

  const clip = $derived(app.clip);
  const { montage } = $derived(app.reel);
  /** Then Del is for those, but this bar stays with the open clip. */
  const picked = $derived(app.pickedClips.length > 0);
  const job = $derived(app.job);
  /** With effects every frame is made again: the size is not known before, and the start is exact. */
  const drawn = $derived(!!montage || !isPlain(clip?.effects ?? null));
  const fullSize = $derived(!clip || drawn ? '' : bytes(clip.bytes * ((app.range.endMs - app.range.startMs) / clip.durationMs || 1)));
  /** Without encoding, a file can only begin at a keyframe, and there is one per second. */
  const early = $derived(!drawn && clip?.trim?.startMs ? 'May start up to 1 second early.' : '');
  const doing = $derived.by(() => {
    if (!job) return '';
    if (job.phase === 'cancelling') return 'Cancelling';
    if (job.drawn) return 'Rendering';
    if (job.limitMb) return `Making a copy under ${job.limitMb} MB`;
    return job.copy ? 'Copying' : 'Exporting';
  });
</script>

{#if !app.fullscreen}
  <section class={['actions', { finished: job?.phase === 'done' }]} aria-label="Actions">
    {#if app.extending}
      <span class="hint">Drag the ends to set the clip.</span>
      <div class="end">
        <button class="button" disabled={app.savingRange} onclick={() => app.cancelExtend()}>Cancel</button>
        <button class="button primary" disabled={app.savingRange || !app.playback} onclick={() => app.saveRange()}>
          {app.savingRange ? 'Saving' : 'Save clip'}
        </button>
      </div>
    {:else if clip || montage}
      <div class="start">
        {#if montage}
          <CommandButton id="deleteMontage" look="plain" />
        {:else if clip}
          <CommandButton id="reveal" icon="folder" />
          <CommandButton id={picked ? 'deleteOpen' : 'delete'} icon="trash" />
        {/if}
      </div>

      {#if job && job.phase !== 'done'}
        <div class="job">
          <span class="what">
            {doing}{job.id === (montage?.id ?? clip?.id) ? '' : `: ${job.title}`}
          </span>
          <progress max="1" value={job.progress} aria-label="Export"></progress>
          <span class="percent">{Math.floor(job.progress * 100)}%</span>
        </div>
        <button class="button" disabled={job.phase === 'cancelling'} onclick={() => app.cancelExport()}>Cancel</button>
      {:else}
        <div class="end">
          {#if job}
            <div class="done" role="status">
              <Icon name="check" />
              <span><b>{job.copy ? 'Copied' : 'Exported'}, {bytes(job.bytes)}.</b></span>
              <button class="link" onclick={() => app.do(reveal(job.file))}>Show file</button>
              <button class="icon-button" title="Dismiss" aria-label="Dismiss" onclick={() => (app.job = null)}><Icon name="close" /></button>
            </div>
          {/if}
          <span class="export"><CommandButton id="export" look="plain" label="Export" hint={montage ? 'Save as one video, in high quality' : drawn ? 'Save with effects, in high quality' : [`Save in original quality, about ${fullSize}.`, early].join(' ').trim()} /></span>
          <ShareButton size={fullSize} note={early} />
        </div>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 44px;
    margin-top: 3px;
    padding: 0 12px;
    background: var(--panel);
    white-space: nowrap;
  }

  .start {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .hint {
    color: var(--text-2);
  }

  .end {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    min-width: 0;
  }

  .job {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    min-width: 0;
    margin-right: 6px;
  }

  .what {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .percent {
    min-width: 30px;
    text-align: right;
    color: var(--value);
  }

  progress {
    appearance: none;
    /* Gives way before the words do. */
    flex: 1 1 0;
    max-width: 200px;
    min-width: 60px;
    height: 6px;
    border: 0;
  }

  progress::-webkit-progress-bar {
    background: var(--input);
  }

  progress::-webkit-progress-value {
    background: var(--accent);
  }

  .done {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-right: 6px;
    min-width: 0;
    color: var(--green-text);
  }

  .done span {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  b {
    font-weight: 600;
    color: var(--text-strong);
  }

  @container stage (width < 620px) {
    .finished .start,
    .finished .export {
      display: none;
    }

    .done {
      gap: 4px;
      margin-right: 0;
    }
  }
</style>
