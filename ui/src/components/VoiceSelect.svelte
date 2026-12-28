<script lang="ts">
  import type { Settings } from '../lib/bindings/Settings';
  import type { SystemCheck } from '../lib/bindings/SystemCheck';
  import { voiceOptions } from '../lib/settings';

  let { id, draft, system }: { id: string; draft: Settings; system: SystemCheck } = $props();
</script>

<select {id} class="field" aria-describedby="{id}-hint" bind:value={draft.voiceApp}>
  {#each voiceOptions(system.voiceApps, draft.voiceApp) as { value, label } (value)}<option {value}>{label}</option>{/each}
</select>
