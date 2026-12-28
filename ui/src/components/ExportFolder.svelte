<script lang="ts">
  import * as api from '../lib/api';
  import type { Settings } from '../lib/bindings/Settings';
  import { exportsFolder } from '../lib/settings';

  let { draft, fail }: { draft: Settings; fail: (error: unknown) => void } = $props();
  const folder = $derived(exportsFolder(draft));

  async function browse() {
    try {
      draft.exportFolder = (await api.pickFolder()) ?? draft.exportFolder;
    } catch (e) {
      fail(e);
    }
  }
</script>

<div>
  <span class="folder-path" title={folder}><bdi>{folder}</bdi></span>
  {#if draft.exportFolder !== null}
    <button type="button" class="link" onclick={() => (draft.exportFolder = null)}>Reset</button>
  {/if}
  <button type="button" class="button" aria-describedby="exports-hint" onclick={browse}>Choose</button>
</div>

<style>
  div {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .link {
    white-space: nowrap;
  }
</style>
