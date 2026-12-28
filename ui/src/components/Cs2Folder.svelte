<script lang="ts">
  import * as api from '../lib/api';
  import type { Settings } from '../lib/bindings/Settings';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';
  import { cs2FolderProblem } from '../lib/settings';
  import Icon from './Icon.svelte';

  let { draft, system, fail }: { draft: Settings; system: SystemCheck; fail: (error: unknown) => void } = $props();

  const folder = $derived(draft.cs2Folder ?? system.cs2Folder);
  let problem = $state('');

  async function browse() {
    try {
      const chosen = await api.pickFolder();
      if (!chosen) return;
      problem = cs2FolderProblem(chosen) ?? '';
      if (!problem) draft.cs2Folder = chosen;
    } catch (e) {
      fail(e);
    }
  }
</script>

<div>
  {#if folder}
    <span class="found"><Icon name="check" /></span>
    <span class="folder-path" title={folder}><bdi>{folder}</bdi></span>
  {:else}
    <span class="missing">CS2 not found</span>
  {/if}
  <button type="button" class="button" onclick={browse}>{folder ? 'Change' : 'Choose folder'}</button>
</div>
{#if problem}<p class="problem" role="alert">{problem}</p>{/if}

<style>
  div {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .found {
    color: var(--green-text);
  }

  .missing {
    flex: 1;
    color: var(--amber);
  }

  .problem {
    margin-top: 4px;
    color: var(--red-text);
  }
</style>
