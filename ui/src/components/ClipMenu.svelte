<script lang="ts">
  // What can be done with the clip under the playhead of a montage.
  import { app } from '../lib/app.svelte';
  import { command, sounds } from '../lib/menus.svelte';
  import Dropdown from './Dropdown.svelte';
  import Icon from './Icon.svelte';
  import type { Entry } from './Menu.svelte';

  const { reel } = app;
  const entries = $derived.by<(Entry | '-')[]>(() => [
    ...(['duplicate', 'moveEarlier', 'moveLater', 'clearTrim', 'removePart'] as const).map(command),
    '-',
    ...(reel.block ? sounds(reel.block.part) : []),
    '-',
    command('spreadEffects'),
  ]);
</script>

<Dropdown label="This clip" look="icon-button" {entries} up><Icon name="more" /></Dropdown>
