<script lang="ts">
  import { onMount } from 'svelte';
  import Logo from '../components/Logo.svelte';
  import TitleBar from '../components/TitleBar.svelte';
  import UpdateButton from '../components/UpdateButton.svelte';
  import * as api from '../lib/api';
  import type { Status } from '../lib/bindings/Status';
  import type { UpdateOffer } from '../lib/bindings/UpdateOffer';
  import { SHORTCUTS } from '../lib/commands';
  import { sentence } from '../lib/format';

  const TABS = { about: 'About', shortcuts: 'Keyboard shortcuts' };
  type Tab = keyof typeof TABS;

  const wanted = () => (localStorage.getItem('about-tab') === 'shortcuts' ? 'shortcuts' : 'about');
  let tab = $state<Tab>(wanted());
  let version = $state('');
  let error = $state('');
  let status = $state.raw<Status | null>(null);
  let offer = $state.raw<UpdateOffer | null>(null);
  let checking = $state(false);
  /** What came of it, unless it is an update. */
  let answer = $state('');
  const playing = $derived(!!status && !['waiting', 'paused'].includes(status.state));

  const PARTS = [
    { name: 'OBS Studio', use: 'records picture and sound', license: 'GPL 2 or later' },
    { name: 'FFmpeg', use: 'cuts and exports clips', license: 'GPL 3 or later' },
    { name: 'Inter', use: 'typeface, © 2016 The Inter Project Authors', license: 'SIL OFL 1.1' },
    { name: 'JetBrains Mono', use: 'typeface, © 2020 The JetBrains Mono Project Authors', license: 'SIL OFL 1.1' },
  ];

  onMount(() => {
    api.appInfo().then((info) => (version = info.version), (e) => (error = sentence(e)));
    void api.onStatus((s) => (status = s));
    void api.onUpdate((u) => (offer = u));
    api.getUpdate().then((u) => (offer ??= u), () => {});
    // First, so that it does not ask while CS2 runs.
    api.getStatus().then((s) => (status ??= s), () => {}).finally(asked);
  });

  /** The Help menu wants to know, see `openUpdates`. */
  function asked() {
    if (!localStorage.getItem('check-update')) return;
    localStorage.removeItem('check-update');
    void check();
  }

  async function check() {
    if (checking || playing) return;
    checking = true;
    answer = '';
    try {
      offer = await api.checkUpdate();
      if (!offer) answer = 'You have the newest version.';
    } catch (e) {
      answer = sentence(e);
    } finally {
      checking = false;
    }
  }

  const install = () => api.installUpdate().catch((e) => (answer = sentence(e)));
</script>

<!-- The menu of the main window chooses the tab, also while this window is open. -->
<svelte:window
  onstorage={() => {
    tab = wanted();
    asked();
  }}
  onkeydown={(e) => e.key === 'Escape' && api.win.close()}
/>

<div class="window">
  <TitleBar title="About Skulltape" fixed />
  <main>
    <div class="tabs" role="tablist">
      {#each Object.entries(TABS) as [id, label] (id)}
        <button type="button" role="tab" id="tab-{id}" aria-selected={tab === id} aria-controls="panel" onclick={() => (tab = id as Tab)}>{label}</button>
      {/each}
    </div>
    <div class="panel" id="panel" role="tabpanel" aria-labelledby="tab-{tab}">
      {#if tab === 'about'}
        <div class="brand">
          <Logo size={64} />
          <div>
            <h2>Skulltape</h2>
            Version {version}
          </div>
          <div class="update">
            {#if offer && !playing}
              <UpdateButton {offer} {install} />
              <span role="status">{answer || `Version ${offer.version} is ready.`}</span>
            {:else}
              <button type="button" class="button" disabled={checking || playing} onclick={check}>
                {checking ? 'Checking' : answer ? 'Check again' : 'Check for updates'}
              </button>
              <span role="status">{playing ? 'Close CS2 to check.' : answer}</span>
            {/if}
          </div>
        </div>
        {#if error}<p class="error">{error}</p>{/if}
        <p>Automatic clips of your CS2 rounds.</p>
        <p>
          Free software under the GNU General Public License, version 3. It comes without any warranty. Not affiliated with Valve.
        </p>
        <h3>Made with</h3>
        <dl>
          {#each PARTS as { name, use, license } (name)}
            <dt>{name}</dt>
            <dd><span>{use}</span><span>{license}</span></dd>
          {/each}
        </dl>
      {:else}
        <div class="keys">
          {#each SHORTCUTS as group (group.label)}
            <section>
              <h3>{group.label}</h3>
              <dl>
                {#each group.commands as { label, keys } (label)}
                  <dt>{label}</dt>
                  <dd><kbd>{keys}</kbd></dd>
                {/each}
                {#if group.label === 'Help'}
                  <dt>Menu bar</dt>
                  <dd><kbd>Alt</kbd></dd>
                {/if}
              </dl>
            </section>
          {/each}
        </div>
      {/if}
    </div>
  </main>
</div>

<style>
  .window {
    background: var(--panel);
  }

  main {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .tabs {
    display: flex;
    gap: 18px;
    padding: 6px 14px 0;
    border-bottom: 1px solid var(--line);
  }

  .tabs button {
    padding: 5px 1px 7px;
    border-bottom: 2px solid transparent;
    font-size: 13px;
    color: var(--text-2);
  }

  .tabs button:hover {
    color: var(--text-top);
  }

  .tabs button[aria-selected='true'] {
    border-color: var(--text-strong);
    color: var(--text-strong);
  }

  .panel {
    flex: 1;
    min-height: 0;
    padding: 16px 14px;
    overflow-y: auto;
    line-height: 1.5;
    user-select: text;
  }

  @font-face {
    font-family: 'Name';
    src: url('../../../crates/effects/assets/BarlowCondensed-Bold.ttf');
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 14px;
    color: var(--text-2);
  }

  .update {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    margin-left: auto;
  }

  .update span:empty {
    display: none;
  }

  h2 {
    font: 34px/1.1 'Name', sans-serif;
    color: var(--text-strong);
  }

  h3 {
    margin: 18px 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  p {
    margin-bottom: 8px;
  }

  .error {
    color: var(--red-text);
  }

  dl {
    display: grid;
    grid-template-columns: 116px 1fr;
  }

  dt,
  dd {
    padding: 5px 0;
    border-top: 1px solid var(--line);
  }

  dd {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    color: var(--text-2);
  }

  .keys {
    columns: 2;
    column-gap: 32px;
  }

  .keys section {
    break-inside: avoid;
    padding-bottom: 14px;
  }

  .keys h3 {
    margin: 0 0 3px;
  }

  .keys dl {
    grid-template-columns: 1fr 88px;
  }

  .keys dt,
  .keys dd {
    border: 0;
    padding: 2px 0;
  }

  kbd {
    color: var(--value);
    font: 12px var(--mono);
  }
</style>
