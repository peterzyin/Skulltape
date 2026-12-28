<script lang="ts">
  import { onMount } from 'svelte';
  import * as api from '../lib/api';
  import { app } from '../lib/app.svelte';
  import type { Settings } from '../lib/bindings/Settings';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';
  import { sentence } from '../lib/format';
  import { firstChoices } from '../lib/settings';
  import Cs2Folder from './Cs2Folder.svelte';
  import FolderChoice from './FolderChoice.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';
  import MicSelect from './MicSelect.svelte';
  import Toggle from './Toggle.svelte';
  import VoiceSelect from './VoiceSelect.svelte';

  let { settings, close }: { settings: Settings; close: () => void } = $props();

  let draft = $state<Settings>()!;
  let system = $state<SystemCheck>();
  let error = $state('');
  let saving = $state(false);

  const fail = (e: unknown) => (error = sentence(e));

  async function check() {
    error = '';
    try {
      const found = await api.checkSystem();
      draft = firstChoices(settings, found);
      system = found;
    } catch (e) {
      fail(e);
    }
  }

  onMount(check);

  async function finish() {
    if (saving) return;
    saving = true;
    error = '';
    try {
      app.settings = await api.setSettings({ ...$state.snapshot(draft), onboarded: true });
      close();
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }
</script>

<main>
  <form
    aria-labelledby="setup-title"
    onsubmit={(e) => {
      e.preventDefault();
      void finish();
    }}
  >
    <div class="brand">
      <Logo size={64} />
      <h1 id="setup-title">Set up Skulltape</h1>
    </div>
    <p class="intro">
      Every round you get a kill in becomes a clip. Everything stays on this PC.
    </p>

    {#if system}
      <section>
        <h2>CS2</h2>
        <div>
          <Cs2Folder {draft} {system} {fail} />
          {#if !(draft.cs2Folder ?? system.cs2Folder)}
            <p>Choose game\csgo in the Counter-Strike Global Offensive folder.</p>
          {/if}
          <p>Adds one config file here so CS2 reports your kills. No game hooks, no memory reading.</p>
          <p>Set CS2 to Fullscreen Windowed. Exclusive fullscreen may not record.</p>
          {#if system.cs2Running}
            <p class="warning">CS2 is running. Restart it after setup.</p>
          {/if}
        </div>
      </section>

      <section>
        <h2>Clips</h2>
        <div>
          <FolderChoice {draft} {system} {fail} />
          {#if draft.limitGb}
            <p>Limited to {draft.limitGb} GB. When full, the oldest clips are deleted. Favourites are kept.</p>
          {/if}
        </div>
      </section>

      <section class="fields">
        <h2>Sound</h2>
        <div>
          <label for="setup-mic">Microphone</label>
          <MicSelect id="setup-mic" {draft} {system} />
          <label for="setup-voice">Voice app</label>
          <VoiceSelect id="setup-voice" {draft} {system} />
          <p>
            {system.mics.length ? 'Each is recorded on its own track, so you can mute it later.' : 'No microphone found. You can choose one later in Settings.'}
          </p>
        </div>
      </section>

      <section>
        <h2>Windows</h2>
        <div class="toggle">
          <Toggle id="setup-start" on={draft.startWithWindows} label="Start with Windows" change={(on) => (draft.startWithWindows = on)} />
          <label for="setup-start">Start with Windows</label>
        </div>
      </section>

      {#if system.encoders.every((e) => e === 'x264')}
        <p class="warning wide">
          <Icon name="warning" />No supported graphics card found. Recording will lower your FPS in CS2.
        </p>
      {/if}
    {:else if !error}
      <p class="checking" role="status">Checking this PC</p>
    {/if}

    <footer>
      {#if error}<p class="error" role="alert"><Icon name="warning" />{error}</p>{/if}
      {#if settings.onboarded}<button type="button" class="button" onclick={close}>Cancel</button>{/if}
      {#if system}
        <button class="button primary" disabled={saving}>{saving ? 'Saving' : 'Finish setup'}</button>
      {:else if error}
        <button type="button" class="button primary" onclick={check}>Try again</button>
      {/if}
    </footer>
  </form>
</main>

<style>
  main {
    flex: 1;
    min-height: 0;
    display: grid;
    overflow-y: auto;
    background: var(--panel);
  }

  form {
    width: min(660px, 100vw - 48px);
    margin: auto;
    padding: 4px 0 16px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  h1 {
    font-size: 18px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .intro {
    margin: 12px 0 14px;
    font-size: 13px;
  }

  section {
    display: grid;
    grid-template-columns: 90px 1fr;
    padding: 12px 0;
    border-top: 1px solid var(--line);
  }

  section > div {
    min-width: 0;
  }

  h2 {
    font-size: 12px;
    font-weight: 600;
    line-height: 26px;
    color: var(--text-strong);
  }

  section p {
    margin-top: 6px;
    line-height: 1.5;
    color: var(--text-2);
  }

  .fields > div {
    display: grid;
    grid-template-columns: 90px 1fr;
    gap: 6px 0;
    align-items: center;
  }

  .fields p {
    grid-column: 1 / 3;
    margin-top: 0;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 26px;
  }

  .warning,
  section .warning {
    color: var(--amber);
  }

  .wide {
    display: flex;
    gap: 8px;
    padding: 12px 0;
    border-top: 1px solid var(--line);
  }

  .checking {
    padding: 24px 0;
    border-top: 1px solid var(--line);
    color: var(--text-2);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }

  .error {
    display: flex;
    flex: 1;
    gap: 8px;
    color: var(--red-text);
    user-select: text;
  }
</style>
