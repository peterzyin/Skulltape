<script lang="ts">
  // First page of the settings: what Skulltape is doing now, and how the last sessions went.
  import { onMount } from 'svelte';
  import * as api from '../lib/api';
  import type { SessionStats } from '../lib/bindings/SessionStats';
  import type { Status } from '../lib/bindings/Status';
  import { bytes, longTime, skipped, statusTitle, when } from '../lib/format';
  import { encoderName } from '../lib/settings';
  import Icon from './Icon.svelte';
  import StateDot from './StateDot.svelte';

  let { status, limitGb, fail }: { status: Status | null; limitGb: number | null; fail: (error: unknown) => void } = $props();

  let sessions = $state.raw<SessionStats[]>();
  let copied = $state(false);
  const paused = $derived(status?.state === 'paused');
  const recording = $derived(status?.state === 'recording');

  const readSessions = () => api.recentSessions().then((s) => (sessions = s), fail);
  onMount(readSessions);

  // A session is written down when its recording ends.
  let before = false;
  $effect(() => {
    if (before && !recording) void readSessions();
    before = recording;
  });

  async function copyDiagnostics() {
    try {
      await api.copyDiagnostics();
      copied = true;
    } catch (e) {
      fail(e);
    }
  }
</script>

{#if status}
  <div class="state">
    <StateDot state={status.state} />
    <strong role="status">{statusTitle(status)}</strong>
    <button type="button" class="button" onclick={() => api.setPaused(!paused).catch(fail)}>{paused ? 'Resume recording' : 'Pause recording'}</button>
  </div>
  {#each status.warnings as { code, message } (code)}
    <p class="warning"><Icon name="warning" />{message}</p>
  {/each}
  <dl>
    {#if recording}
      <dt>Voice app</dt>
      <dd>{status.voiceApp ?? 'None running'}</dd>
      {#if status.encoder}
        <dt>Encoder</dt>
        <dd title={status.encoder}>{encoderName(status.encoder)}</dd>
      {/if}
    {/if}
    <dt>Storage used</dt>
    <dd>{bytes(status.usedBytes)}{limitGb ? ` of ${bytes(limitGb * 2 ** 30)}` : ''}</dd>
    <dt>Free space</dt>
    <dd>{bytes(status.freeBytes)}</dd>
  </dl>
{/if}

<h2>Last sessions</h2>
{#if sessions?.length}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (so that the keyboard can scroll it) -->
  <div class="sessions" role="region" aria-label="Last sessions" tabindex="0">
    <table>
      <thead>
        <tr><th>Started</th><th>Length</th><th>Clips</th><th title="Frames missing from the recording">Skipped frames</th><th>Encoder</th><th><span class="sr">Problem</span></th></tr>
      </thead>
      <tbody>
        {#each sessions as session (session.startedAt)}
          <tr>
            <td>{when(session.startedAt)}</td>
            <td>{longTime(session.durationMs)}</td>
            <td>{session.clips}</td>
            <td>{skipped(session)}</td>
            <td title={session.encoder}>{encoderName(session.encoder)}</td>
            <td class="failed" title={session.failed ? 'The recording stopped by itself' : undefined}>{session.failed ? 'Stopped early' : ''}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{:else if sessions}
  <p class="note">No sessions yet.</p>
{/if}

<div class="help">
  <button type="button" class="button" onclick={() => api.openLogsFolder().catch(fail)}>Open logs folder</button>
  <button type="button" class="button" title="Versions, hardware and recent logs for a bug report. Names are left out." onclick={copyDiagnostics}>Copy diagnostics</button>
  <span class="copied" role="status">{copied ? 'Copied' : ''}</span>
</div>

<style>
  .state {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 38px;
  }

  strong {
    flex: 1;
    min-width: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .warning {
    display: flex;
    gap: 8px;
    margin-bottom: 6px;
    color: var(--amber);
    user-select: text;
  }

  dl {
    display: grid;
    grid-template-columns: 130px 1fr;
    gap: 4px 0;
    margin: 4px 0 14px;
  }

  dt,
  .note {
    color: var(--text-2);
  }

  h2 {
    padding-top: 10px;
    border-top: 1px solid var(--line);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .sessions {
    max-height: 190px;
    margin-top: 4px;
    overflow-y: auto;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    white-space: nowrap;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--panel);
    color: var(--text-2);
    font-weight: 400;
    text-align: left;
  }

  th,
  td {
    padding: 4px 12px 4px 0;
  }

  :is(th, td):is(:nth-child(2), :nth-child(3), :nth-child(4)) {
    text-align: right;
    padding-right: 20px;
  }

  td {
    border-top: 1px solid var(--hover);
  }

  .failed {
    color: var(--red-text);
  }

  .copied {
    color: var(--green-text);
  }

  .help {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 6px;
  }
</style>
