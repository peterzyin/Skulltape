<script lang="ts">
  import { app } from '../lib/app.svelte';
  import type { MatchResult } from '../lib/bindings/MatchResult';
  import { isEnabled } from '../lib/commands';
  import { mapTitle, when } from '../lib/format';
  import { ALL } from '../lib/library';
  import ClipRow from './ClipRow.svelte';
  import CommandButton from './CommandButton.svelte';
  import MontageRow from './MontageRow.svelte';
  import Picked from './Picked.svelte';
  import StateDot from './StateDot.svelte';
  import Undo from './Undo.svelte';

  const RESULTS: Record<MatchResult, string> = { win: 'Win', loss: 'Loss', tie: 'Tie', unfinished: '' };
  const LEVELS = [
    { minKills: 0, label: 'All' },
    { minKills: 2, label: '2K+' },
    { minKills: 3, label: '3K+' },
    { minKills: 4, label: '4K+' },
    { minKills: 5, label: 'Ace' },
  ];

  const total = $derived(app.groups?.reduce((n, g) => n + g.clips.length, 0) ?? 0);
  const count = $derived(app.shown.reduce((n, g) => n + g.clips.length, 0));

  let list = $state<HTMLElement>();

  /** The menu key: the focus is on the list, the menu is that of what is open. */
  function onmenukey(e: MouseEvent) {
    const row = e.target === list && list.querySelector('[aria-selected=true]');
    if (!row) return;
    const { left, bottom } = row.getBoundingClientRect();
    row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: left + 40, clientY: bottom - 8 }));
  }

  $effect(() => {
    if (app.selectedId ?? app.reel.openId) list?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' });
  });
</script>

<section class="panel" aria-label="Clips">
  <div class="head">
    <h2>Clips</h2>
    {#if app.groups}<span class="count">{count === total ? total : `${count} of ${total}`}</span>{/if}
  </div>
  <div class="filter">
    <div class="levels" role="group" aria-label="Kills">
      {#each LEVELS as { minKills, label } (minKills)}
        <button aria-pressed={app.filter.minKills === minKills} onclick={() => (app.filter = { ...app.filter, minKills })}>
          {label}
        </button>
      {/each}
    </div>
    <span class={{ on: app.filter.favorites }}><CommandButton id="showFavorites" icon={app.filter.favorites ? 'starred' : 'star'} /></span>
  </div>

  {#if app.libraryError}
    <p class="message">{app.libraryError} <button class="link" onclick={() => app.loadLibrary()}>Try again</button></p>
  {:else if !app.groups}
    <p class="message">Reading your clips</p>
  {:else}
    <!-- Up and down are handled for the whole window, see commands.ts. -->
    <div
      class="list"
      role="listbox"
      tabindex="0"
      aria-label="Clips"
      aria-activedescendant={app.reel.openId ? `montage-${app.reel.openId}` : app.selectedId && `clip-${app.selectedId}`}
      aria-multiselectable="true"
      oncontextmenu={onmenukey}
      bind:this={list}
    >
      <!-- Also without any, so that people see that they can make one. -->
      <div role="group" aria-labelledby="montages">
        <h3 class="montages" role="presentation">
          <span class="line"><span class="map" id="montages">Montages</span></span>
          <CommandButton id="newMontage" icon="plus" hint={isEnabled('newMontage') ? undefined : 'Select clips first'} />
        </h3>
        {#each app.reel.all as montage (montage.id)}
          <MontageRow {montage} />
        {/each}
      </div>
      {#each app.shown as { match, clips } (match.id)}
        <div role="group" aria-labelledby="match-{match.id}">
          <h3 id="match-{match.id}" role="presentation">
            <span class="line">
              <span class="map">{mapTitle(match.map)}</span>
              {#if match.score}<span>{match.score[0]}:{match.score[1]}</span>{/if}
              {#if match.result === 'unfinished' && match.id === app.status?.matchId}
                <span class="live"><StateDot state="recording" />Live</span>
              {:else}
                <span class={match.result}>{RESULTS[match.result]}</span>
              {/if}
              <span class="when">{when(match.startedAt)}</span>
            </span>
            {#if match.stats}
              <span class="line stats">
                <span title="Kills / deaths / assists">K/D/A <b>{match.stats.kills}/{match.stats.deaths}/{match.stats.assists}</b></span>
                <span title="Rounds in which you were the most valuable player"><b>{match.stats.mvps}</b> {match.stats.mvps === 1 ? 'MVP' : 'MVPs'}</span>
              </span>
            {/if}
          </h3>
          {#each clips as clip (clip.id)}
            <ClipRow {clip} selected={clip.id === app.selectedId} />
          {/each}
        </div>
      {:else}
        <p class="message">
          No clip matches this filter.
          <button class="link" onclick={() => (app.filter = ALL)}>Show all</button>
        </p>
      {/each}
    </div>
  {/if}
  <Undo />
  <Picked />
</section>

<style>
  .panel {
    container: list / inline-size;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }

  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 8px 12px 6px;
  }

  h2 {
    font-size: 13px;
    font-weight: 500;
  }

  .count,
  .when {
    color: var(--text-2);
  }

  .filter {
    display: flex;
    gap: 6px;
    padding: 0 8px 8px 12px;
    border-bottom: 1px solid var(--line);
  }

  .levels {
    display: flex;
    flex: 1;
    padding: 2px;
    border-radius: 5px;
    background: var(--input);
  }

  .levels button {
    flex: 1;
    height: 22px;
    border-radius: 3px;
    color: var(--text-2);
  }

  .levels button:hover {
    color: var(--text-top);
  }

  .levels button[aria-pressed='true'] {
    background: var(--field-line);
    color: var(--text-top);
  }

  .on :global(button) {
    color: var(--amber);
  }

  .message {
    flex: 1;
    padding: 12px;
    color: var(--text-2);
  }

  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* So that the match header does not cover the clip that the arrow keys go to. */
    scroll-padding-top: 46px;
  }

  .list:focus-visible {
    outline-offset: -2px;
  }

  /* Where one match ends and the next begins. */
  [role='group'] + [role='group'] {
    margin-top: 6px;
    border-top: 1px solid var(--line);
  }

  h3 {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 5px 12px;
    background: var(--panel);
    font: inherit;
    white-space: nowrap;
  }

  .line {
    display: flex;
    gap: 6px;
    align-items: baseline;
    line-height: 18px;
  }

  .montages {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 1px 5px 1px 12px;
  }

  .stats {
    gap: 12px;
    color: var(--text-2);
  }

  .stats b {
    font-weight: 500;
    color: var(--text);
  }

  .map {
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .when {
    margin-left: auto;
  }

  @container list (width < 264px) {
    /* The end of the date goes before the map does. */
    .map {
      flex-shrink: 0;
      max-width: 50%;
    }

    .montages .map {
      max-width: none;
    }

    .when {
      overflow: hidden;
      text-overflow: ellipsis;
    }
  }

  .live {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-strong);
  }

  .win {
    color: var(--green-text);
  }

  .loss {
    color: var(--red-text);
  }
</style>
