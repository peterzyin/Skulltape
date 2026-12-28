<script lang="ts">
  import { onMount } from 'svelte';
  import * as api from '../lib/api';
  import type { Settings } from '../lib/bindings/Settings';
  import type { Status } from '../lib/bindings/Status';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';
  import { colors } from '../lib/colors.svelte';
  import { bytes, sentence } from '../lib/format';
  import { ENCODERS, footage, LIMITS, mergeSettings, problems, shareSizes, type LimitedKey, type SettingsSection } from '../lib/settings';
  import { themeOf } from '../lib/theme';
  import AgentAccess from '../components/AgentAccess.svelte';
  import Cs2Folder from '../components/Cs2Folder.svelte';
  import TitleBar from '../components/TitleBar.svelte';
  import Dialog from '../components/Dialog.svelte';
  import ExportFolder from '../components/ExportFolder.svelte';
  import FolderChoice from '../components/FolderChoice.svelte';
  import Hotkey from '../components/Hotkey.svelte';
  import Icon from '../components/Icon.svelte';
  import Label from '../components/Label.svelte';
  import MicSelect from '../components/MicSelect.svelte';
  import NotificationTest from '../components/NotificationTest.svelte';
  import NumberField from '../components/NumberField.svelte';
  import StatusSection from '../components/StatusSection.svelte';
  import ThemeChoice from '../components/ThemeChoice.svelte';
  import Toggle from '../components/Toggle.svelte';
  import VoiceSelect from '../components/VoiceSelect.svelte';

  /** As saved, to know whether something changed. */
  let saved = $state.raw<Settings>();
  let draft = $state<Settings>()!;
  let system = $state<SystemCheck>();
  let status = $state.raw<Status | null>(null);
  let error = $state('');
  let saving = $state(false);
  let asking = $state(false);

  const SECTIONS: { name: SettingsSection; fields: (keyof Settings)[] }[] = [
    { name: 'Status', fields: [] },
    { name: 'Recording', fields: ['bitrateKbps', 'maxBitrateKbps'] },
    { name: 'Clips', fields: ['beforeMs', 'afterMs'] },
    { name: 'Audio', fields: [] },
    { name: 'Storage', fields: ['folder', 'limitGb', 'keepRoundsDays'] },
    { name: 'Export', fields: ['exportFolder'] },
    { name: 'Notifications', fields: [] },
    { name: 'Appearance', fields: [] },
    { name: 'App', fields: [] },
  ];
  /** Another window may ask for one. */
  function wanted(otherwise: SettingsSection): SettingsSection {
    const name = localStorage.getItem('settings-section');
    localStorage.removeItem('settings-section');
    return SECTIONS.find((s) => s.name === name)?.name ?? otherwise;
  }
  let section = $state(wanted('Status'));

  const found = $derived(saved ? problems(draft) : {});
  const wrong = $derived(Object.keys(found).length > 0);
  /** Why the saved hotkey does not work. A new one is tried when it is saved. */
  const keyProblem = $derived(draft?.keepHotkey === saved?.keepHotkey ? status?.warnings.find((w) => w.code === 'hotkey')?.message : undefined);
  const changed = $derived(JSON.stringify(draft) !== JSON.stringify(saved));

  /** Read once, when a recording starts. */
  const AT_START: (keyof Settings)[] = [
    'width', 'height', 'fps', 'bitrateKbps', 'maxBitrateKbps', 'encoder', 'stretch', 'recordMic', 'micDevice', 'recordKeys', 'voiceApp', 'minKills', 'beforeMs', 'afterMs',
  ];
  const nextTime = $derived((status?.state === 'recording' || status?.state === 'starting') && !!saved && AT_START.some((key) => draft[key] !== saved![key]));
  const perMinute = $derived(found.bitrateKbps ? '' : `about ${bytes((draft.bitrateKbps * 1000 * 60) / 8)} per minute`);

  /** Common sizes, and one that was set by hand in the settings file. */
  const sizes = $derived([...new Set(['1280x720', '1600x900', '1920x1080', '2560x1440', '3840x2160', `${draft.width}x${draft.height}`])]);
  const rates = $derived([...new Set([30, 60, 120, 240, draft.fps])]);
  const encoders = $derived([...new Set([...(system?.encoders ?? []), ...(draft.encoder === 'auto' ? [] : [draft.encoder])])]);

  // Tried at once in every window. `discard` takes it back.
  $effect(() => {
    if (draft) colors.show(themeOf(draft));
  });

  const fail = (e: unknown) => (error = sentence(e));

  onMount(async () => {
    api.win.onClose(async () => {
      if (!changed) return true;
      asking = true;
      return false;
    });
    void api.onStatus((s) => {
      // The key became free after it was refused.
      if (error === keyProblem && !s.warnings.some((w) => w.message === error)) error = '';
      status = s;
    });
    api.getStatus().then((s) => (status ??= s), fail);
    // The main window saves too, for example the size for sharing.
    void api.onSettingsChanged((now) => {
      if (!saved || saving) return;
      draft = mergeSettings($state.snapshot(draft), saved, now);
      saved = now;
    });
    try {
      const settings = await api.getSettings();
      draft = { ...settings };
      saved = settings;
      system = await api.checkSystem();
    } catch (e) {
      fail(e);
    }
  });

  async function save() {
    asking = false;
    if (wrong || saving) return;
    saving = true;
    error = '';
    try {
      saved = await api.setSettings($state.snapshot(draft));
      draft = { ...saved };
      await api.win.close();
    } catch (e) {
      fail(e);
      // Windows may have refused one part, such as the hotkey, after the rest was saved.
      saved = await api.getSettings().catch(() => saved);
    } finally {
      saving = false;
    }
  }

  function discard() {
    if (saved) {
      draft = { ...saved };
      // The effect would come after the window is gone.
      colors.show(themeOf(saved));
    }
    void api.win.close();
  }

  function runSetup() {
    localStorage.setItem('run-setup', 'yes');
    void api.win.close();
  }
</script>

{#snippet number(key: LimitedKey, label: string, unit: string, step = 1, hint = '')}
  <div class="row">
    <Label id={key} text={label} {hint} />
    <NumberField id={key} {unit} limits={LIMITS[key]} {step} hint={!!hint} bind:value={draft[key]} problem={found[key]} />
  </div>
  {#if found[key]}<p class="problem" id="problem-{key}">{found[key]}</p>{/if}
{/snippet}

{#snippet toggle(key: 'stretch' | 'hotkeyNote' | 'recordKeys' | 'startWithWindows' | 'checkUpdates' | 'notify' | 'agentControl', label: string, hint = '')}
  <div class="row">
    <Label id={key} text={label} {hint} />
    <Toggle id={key} on={draft[key]} {label} describedby={hint ? `${key}-hint` : undefined} change={(on) => (draft[key] = on)} />
  </div>
{/snippet}

<svelte:window
  onstorage={() => (section = wanted(section))}
  onkeydown={(e) => {
    if (e.key !== 'Escape' || e.defaultPrevented || asking) return;
    // Or the same key press would also close the question that may appear now.
    e.preventDefault();
    void api.win.close();
  }}
/>

<div class="window">
  <TitleBar title="Settings" fixed />
  <main class="body">
    <nav aria-label="Sections">
      {#each SECTIONS as { name, fields } (name)}
        <button type="button" aria-current={section === name} onclick={() => (section = name)}>
          {name}
          {#if fields.some((f) => found[f]) || (name === 'Clips' && keyProblem)}<span class="bad" title="Needs attention"><Icon name="warning" /></span>{/if}
        </button>
      {/each}
    </nav>

    <form
      id="settings"
      onsubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      {#if !saved}
        {#if !error}<p class="note">Loading</p>{/if}
      {:else if section === 'Status'}
        <StatusSection {status} limitGb={saved.limitGb} {fail} />
      {:else if section === 'Recording'}
        <div class="block">
          <Label id="cs2" heading text="CS2 folder" />
          {#if system}<Cs2Folder {draft} {system} {fail} />{/if}
        </div>
        <div class="row">
          <label for="size">Resolution</label>
          <select id="size" class="field" value="{draft.width}x{draft.height}" onchange={(e) => ([draft.width, draft.height] = e.currentTarget.value.split('x').map(Number))}>
            {#each sizes as size (size)}<option value={size}>{size.replace('x', ' × ')}</option>{/each}
          </select>
        </div>
        <div class="row">
          <Label id="fps" text="Frame rate" hint="More frames give better motion blur and cost more FPS." />
          <select id="fps" class="field" aria-describedby="fps-hint" bind:value={draft.fps}>
            {#each rates as n (n)}<option value={n}>{n} fps</option>{/each}
          </select>
        </div>
        {@render number('bitrateKbps', 'Average bitrate', 'Mbps', 1, `Higher looks better but takes more space${perMinute && `, ${perMinute}`}.`)}
        {@render number('maxBitrateKbps', 'Peak bitrate', 'Mbps', 1, 'The most that fast scenes may use.')}
        <div class="row">
          <label for="encoder">Encoder</label>
          <select id="encoder" class="field" bind:value={draft.encoder}>
            <option value="auto">Automatic{system?.encoders.length ? ` (${ENCODERS[system.encoders[0]]})` : ''}</option>
            {#each encoders as id (id)}<option value={id}>{ENCODERS[id] ?? id}</option>{/each}
          </select>
        </div>
        {@render toggle('stretch', 'Stretch 4:3', 'For playing 4:3 stretched. Off adds black bars.')}
        {@render toggle('recordKeys', 'Record keys', 'Saves movement, actions and mouse buttons for the key overlay. Only while CS2 is in front, and it stops while you type. Starts with the next recording.')}
      {:else if section === 'Clips'}
        <div class="row">
          <Label id="minKills" text="Minimum kills" hint="Rounds with fewer kills are not clipped." />
          <select id="minKills" class="field" aria-describedby="minKills-hint" bind:value={draft.minKills}>
            {#each [1, 2, 3, 4, 5] as n (n)}<option value={n}>{n === 5 ? '5 (Ace)' : n}</option>{/each}
          </select>
        </div>
        {@render number('beforeMs', 'Time before first kill', 's', 0.5)}
        {@render number('afterMs', 'Time after last kill', 's', 0.5)}
        <div class="row">
          <Label id="hotkey" text="Keep round hotkey" hint="Saves the current round, even without a kill." />
          <Hotkey id="hotkey" bind:value={draft.keepHotkey} />
        </div>
        <!-- This is the place that the warning sends people to. -->
        {#if keyProblem}<p class="problem">{keyProblem.replace(' in Settings', '')}</p>{/if}
        {@render toggle('hotkeyNote', 'Show note in CS2', 'After the hotkey, says for 2 seconds whether the round will be saved.')}
      {:else if section === 'Audio'}
        {#if system}
          <div class="row">
            <label for="mic">Microphone</label>
            <MicSelect id="mic" {draft} {system} />
          </div>
          {#if !system.mics.length}<p class="note">No microphone found.</p>{/if}
          <div class="row">
            <Label id="voice" text="Voice app" hint="Recorded on its own track. Automatic uses the first one running." />
            <VoiceSelect id="voice" {draft} {system} />
          </div>
        {/if}
      {:else if section === 'Storage'}
        <div class="block">
          <Label id="clips" heading text="Clips folder" />
          {#if system}<FolderChoice {draft} {system} {fail} />{/if}
          {#if found.folder}<p class="problem">{found.folder}</p>{/if}
        </div>
        <div class="row">
          <Label id="limit" text="Limit storage" hint="Off keeps every clip until you delete it. Recording stops when the disk is almost full." />
          <Toggle id="limit" on={draft.limitGb !== null} label="Limit storage" describedby="limit-hint" change={(on) => (draft.limitGb = on ? (saved?.limitGb ?? 100) : null)} />
        </div>
        {#if draft.limitGb !== null}
          <div class="row">
            <Label
              id="limitGb"
              text="Maximum size"
              hint="{found.limitGb || found.bitrateKbps ? '' : `Fits ${footage(draft.limitGb * 2 ** 30, draft.bitrateKbps)}. `}Exports in the default folder count too, but are never deleted."
            />
            <NumberField id="limitGb" unit="GB" limits={LIMITS.limitGb} perPixel={1} hint bind:value={draft.limitGb} problem={found.limitGb} />
          </div>
          {#if found.limitGb}<p class="problem" id="problem-limitGb">{found.limitGb}</p>{/if}
          <p class="note">When full, the oldest clips are deleted. Favorites are kept.</p>
        {/if}
        {@render number('keepRoundsDays', 'Keep full rounds for', 'days', 1, `Lets you extend a clip later. Takes ${perMinute || 'more space'}.`)}
      {:else if section === 'Export'}
        <div class="block">
          <Label id="exports" heading text="Exports folder" hint="Copied clips are saved here too, until you delete them." />
          <ExportFolder {draft} {fail} />
          {#if found.exportFolder}<p class="problem">{found.exportFolder}</p>{/if}
        </div>
        <div class="row">
          <Label id="share" text="Copy size limit" hint="Copied clips are compressed to fit. Long clips lose more quality." />
          <select id="share" class="field" aria-describedby="share-hint" bind:value={draft.shareLimitMb}>
            {#each shareSizes(draft.shareLimitMb) as mb (mb)}<option value={mb}>{mb} MB</option>{/each}
          </select>
        </div>
      {:else if section === 'Notifications'}
        {@render toggle('notify', 'Notify when CS2 closes', 'Shows how many clips were saved, or why there are none.')}
        <NotificationTest {fail} />
      {:else if section === 'Appearance'}
        <ThemeChoice {draft} />
      {:else}
        {@render toggle('startWithWindows', 'Start with Windows')}
        {@render toggle('checkUpdates', 'Check for updates', 'Asks GitHub for a newer version a few times a day, never while CS2 runs.')}
        {@render toggle('agentControl', 'Allow AI agents and other apps', 'They can view, trim and export clips, but not delete them or change settings.')}
        {#if draft.agentControl}
          <p class="note">What an AI agent sees is sent to its AI service.</p>
          <AgentAccess {fail} />
        {/if}
        <div class="row">
          <span>Setup</span>
          <button type="button" class="button" onclick={runSetup}>Run again</button>
        </div>
      {/if}
      {#if saved && !system && !error && ['Recording', 'Audio', 'Storage'].includes(section)}<p class="note">Loading</p>{/if}
    </form>
  </main>

  <footer>
    {#if error && !(section === 'Clips' && error === keyProblem)}
      <p class="error" role="alert"><Icon name="warning" />{error}</p>
    {:else}
      <p class="note" role="status">{nextTime ? 'Recording changes apply after CS2 restarts.' : ''}</p>
    {/if}
    <button type="button" class="button" onclick={discard}>Cancel</button>
    <button type="submit" form="settings" class="button primary" disabled={wrong || saving || !changed}>Save</button>
  </footer>
</div>

{#if asking}
  <Dialog title="Save your changes?" width={360} close={() => (asking = false)}>
    {#if wrong}<p class="ask">Fix the marked settings to save.</p>{/if}
    <div class="answers">
      <button type="button" class="button" onclick={() => (asking = false)}>Keep editing</button>
      <button type="button" class="button" onclick={discard}>Don't save</button>
      <button type="button" class="button primary" disabled={wrong} onclick={save}>Save</button>
    </div>
  </Dialog>
{/if}

<style>
  .window {
    background: var(--panel);
  }

  .ask {
    padding: 0 16px 16px;
  }

  .answers {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 0 16px 16px;
  }

  .body {
    flex: 1;
    display: grid;
    grid-template-columns: 160px 1fr;
    min-height: 0;
    border-top: 1px solid var(--line);
  }

  nav {
    padding: 8px;
    border-right: 1px solid var(--line);
  }

  nav button {
    display: flex;
    justify-content: space-between;
    align-items: center;
    width: 100%;
    height: 28px;
    padding: 0 8px;
    border-radius: 4px;
    font-size: 13px;
  }

  nav button:hover {
    background: var(--hover);
  }

  nav button[aria-current='true'] {
    background: var(--raised);
    color: var(--text-top);
  }

  .bad {
    color: var(--red-text);
  }

  form {
    padding: 8px 20px 16px;
    overflow-y: auto;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 34px;
  }

  .row > :global(select) {
    width: 230px;
  }

  .block {
    padding: 6px 0 10px;
  }

  .note {
    color: var(--text-2);
  }

  form .note {
    max-width: 420px;
    margin: -2px 0 8px;
  }

  .problem {
    margin: -2px 0 6px;
    color: var(--red-text);
  }

  .row + .problem {
    text-align: right;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
  }

  footer p {
    flex: 1;
  }

  .error {
    display: flex;
    gap: 8px;
    color: var(--red-text);
  }
</style>
