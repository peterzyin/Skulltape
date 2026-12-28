<script lang="ts">
  import * as api from '../lib/api';
  import type { Settings } from '../lib/bindings/Settings';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';
  import { bytes } from '../lib/format';
  import { footage } from '../lib/settings';

  let { draft, system, fail }: { draft: Settings; system: SystemCheck; fail: (error: unknown) => void } = $props();

  // A folder of the user's own stays in the list, also after choosing a drive.
  // svelte-ignore state_referenced_locally
  let own = $state(system.drives.some((d) => d.folder === draft.folder) ? '' : draft.folder);

  async function browse() {
    try {
      const folder = await api.pickFolder();
      if (!folder) return;
      draft.folder = folder;
      if (!system.drives.some((d) => d.folder === folder)) own = folder;
    } catch (e) {
      fail(e);
    }
  }
</script>

<div role="radiogroup" aria-label="Folder for clips">
  {#each system.drives as { folder, freeBytes } (folder)}
    <label>
      <input type="radio" value={folder} bind:group={draft.folder} />
      <span class="path">{folder}</span>
      <span class="room">{bytes(freeBytes)} free, {footage(freeBytes, draft.bitrateKbps)}</span>
    </label>
  {/each}
  {#if own}
    <label><input type="radio" value={own} bind:group={draft.folder} /><span class="path">{own}</span></label>
  {/if}
</div>
<button type="button" class="link" onclick={browse}>Choose another folder</button>

<style>
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }

  .path {
    font: 12px var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .room {
    margin-left: auto;
    color: var(--text-2);
    white-space: nowrap;
  }

  input {
    accent-color: var(--accent);
    margin: 0 2px 0 0;
    flex: none;
  }

  button {
    margin: 4px 0 2px 23px;
  }
</style>
