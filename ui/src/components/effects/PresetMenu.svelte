<script lang="ts">
  // What can be done with presets: saving, updating, deleting, importing.
  import * as api from '../../lib/api';
  import { app } from '../../lib/app.svelte';
  import { freeName, named } from '../../lib/effects/presets';
  import type { Shelf } from '../../lib/effects/shelf.svelte';
  import { sentence } from '../../lib/format';
  import Dialog from '../Dialog.svelte';
  import Dropdown from '../Dropdown.svelte';
  import Icon from '../Icon.svelte';
  import type { Entry } from '../Menu.svelte';

  let { shelf, changed, kept, more = [] }: {
    shelf: Shelf;
    /** There is something to save. */
    changed: boolean;
    /** Said before one is deleted: what stays. */
    kept: string;
    more?: (Entry | '-')[];
  } = $props();

  const actions = $derived.by<(Entry | '-')[]>(() => {
    const { own } = shelf;
    return [
      { label: 'Save as…', disabled: !changed, run: ask },
      ...(own
        ? ([
            { label: `Update ${own.name}`, disabled: shelf.used !== null || !changed, run: () => void update(own.name) },
            '-',
            { label: 'Show in folder', run: () => app.do(api.revealPreset(shelf.kind, own.name)) },
            { label: `Delete ${own.name}…`, run: () => (deleting = own.name) },
          ] as const)
        : []),
      '-',
      { label: 'Import…', run: () => void shelf.import() },
      ...more,
    ];
  });

  let saving = $state(false);
  let name = $state('');
  let problem = $state('');
  let deleting = $state('');

  const taken = $derived(named(shelf.all, name));
  const wrong = $derived(taken?.builtIn ? `${taken.name} comes with Skulltape.` : problem);

  export function ask() {
    name = freeName(shelf.all, shelf.own?.name ?? 'My preset');
    problem = '';
    saving = true;
  }

  async function save() {
    if (!name.trim() || wrong) return;
    try {
      await shelf.save(name.trim());
      saving = false;
    } catch (e) {
      problem = sentence(e);
    }
  }

  const update = (name: string) => shelf.save(name).catch((e) => app.fail(e));

  function select(node: HTMLInputElement) {
    // The dialog takes the focus first.
    queueMicrotask(() => (node.focus(), node.select()));
  }
</script>

<div class="more"><Dropdown label="More" look="icon-button" entries={actions} right disabled={!app.clip}><Icon name="more" /></Dropdown></div>

{#if saving}
  <Dialog title="Save preset" width={340} close={() => (saving = false)}>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label for="preset-name">Name</label>
      <input
        id="preset-name"
        class="field"
        maxlength="40"
        autocomplete="off"
        spellcheck="false"
        value={name}
        aria-invalid={!!wrong}
        aria-describedby="preset-note"
        oninput={(e) => ((name = e.currentTarget.value), (problem = ''))}
        {@attach select}
      />
      <p id="preset-note" class={{ wrong }}>{wrong || (taken ? 'Replaces your preset of this name.' : '')}</p>
      <div class="answers">
        <button type="button" class="button" onclick={() => (saving = false)}>Cancel</button>
        <button type="submit" class="button primary" disabled={!name.trim() || !!wrong}>{taken && !wrong ? 'Replace' : 'Save'}</button>
      </div>
    </form>
  </Dialog>
{/if}

{#if deleting}
  <Dialog title="Delete {deleting}?" width={340} close={() => (deleting = '')}>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void shelf.remove(deleting);
        deleting = '';
      }}
    >
      <p>{kept}</p>
      <div class="answers">
        <button type="button" class="button" onclick={() => (deleting = '')}>Cancel</button>
        <button type="submit" class="button primary danger">Delete</button>
      </div>
    </form>
  </Dialog>
{/if}

<style>
  .more {
    display: flex;
  }

  .more :global(.popup) {
    min-width: 190px;
    max-width: 264px;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 16px 16px;
  }

  form p {
    min-height: 17px;
    color: var(--text-2);
  }

  form p.wrong {
    color: var(--red-text);
  }

  .answers {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
</style>
