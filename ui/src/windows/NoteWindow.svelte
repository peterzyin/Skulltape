<script lang="ts">
  // The note over CS2 after the hotkey. The window is see-through and as large as the note, see src-tauri/src/note.rs.
  import { onMount } from 'svelte';
  import Logo from '../components/Logo.svelte';
  import * as api from '../lib/api';
  import type { Kept } from '../lib/bindings/Kept';
  import type { Settings } from '../lib/bindings/Settings';
  import { colors } from '../lib/colors.svelte';
  import { themeOf } from '../lib/theme';

  let note = $state.raw<Kept | null>(null);
  let height = $state(innerHeight);

  const wear = (settings: Settings) => colors.show(themeOf(settings));

  onMount(() => {
    document.body.style.background = 'none';
    void api.onNote((now) => (note = now));
    api.getNote().then((now) => (note ??= now), () => {});
    // The library may never have been open on this PC start.
    void api.onSettingsChanged(wear);
    api.getSettings().then(wear, () => {});
  });
</script>

<svelte:window bind:innerHeight={height} />

{#if note}
  <!-- Drawn for a height of 52, and as large as the screen asks for. -->
  <div class={['note', { nothing: note.round === null }]} style:zoom={height / 52}>
    <Logo size={28} />
    <div>
      {#if note.round !== null}
        <b>Round {note.round} will be saved</b>
        <span>Clip is ready after the round</span>
      {:else}
        <b>Nothing to save</b>
        <span>No round is being recorded</span>
      {/if}
    </div>
  </div>
{/if}

<style>
  /* A popup, as the menus are. */
  .note {
    display: flex;
    align-items: center;
    gap: 10px;
    width: fit-content;
    height: 52px;
    margin-left: auto;
    padding: 0 14px 0 11px;
    border: 1px solid var(--popup-line);
    border-radius: 5px;
    background: var(--popup);
    white-space: nowrap;
  }

  b {
    display: block;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  span {
    color: var(--text-2);
  }

  .nothing :global(img) {
    filter: grayscale(1);
  }
</style>
