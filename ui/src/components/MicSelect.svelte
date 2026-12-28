<script lang="ts">
  import type { Settings } from '../lib/bindings/Settings';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';

  let { id, draft, system }: { id: string; draft: Settings; system: SystemCheck } = $props();
  const gone = $derived(draft.micDevice !== 'default' && !system.mics.some((m) => m.id === draft.micDevice));
</script>

<select
  {id}
  class="field"
  value={draft.recordMic ? draft.micDevice : ''}
  onchange={(e) => {
    const { value } = e.currentTarget;
    draft.recordMic = value !== '';
    if (value) draft.micDevice = value;
  }}
>
  <option value="">None</option>
  <option value="default">Windows default</option>
  {#each system.mics as { id, name } (id)}<option value={id}>{name}</option>{/each}
  {#if gone}<option value={draft.micDevice}>Not connected</option>{/if}
</select>
