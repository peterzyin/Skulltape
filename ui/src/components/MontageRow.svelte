<script lang="ts">
  import { fileUrl } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import type { Montage } from '../lib/bindings/Montage';
  import { montageMenu, openMenu } from '../lib/menus.svelte';
  import { length, plural } from '../lib/format';
  import { totalMs } from '../lib/montage';

  let { montage }: { montage: Montage } = $props();
  const blocks = $derived(app.reel.blocksOf(montage));
  const pictures = $derived(blocks.flatMap((b) => b.clip.thumbnail ?? []).slice(0, 2));
</script>

<!-- The list has the focus, see ClipRow.svelte. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="row" id="montage-{montage.id}" role="option" tabindex="-1" aria-selected={montage.id === app.reel.openId} onclick={() => void app.openMontage(montage.id)} oncontextmenu={(e) => openMenu(e, montage.name, montageMenu(montage))}>
  <div class="pictures">
    {#each pictures as picture, i (i)}<img src={fileUrl(picture)} alt="" loading="lazy" decoding="async" draggable="false" />{/each}
  </div>
  <div class="text">
    <div class="name">{montage.name}</div>
    <div class="about">{length(totalMs(blocks))} <span>{plural(blocks.length, 'clip')}</span></div>
  </div>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 9px;
    height: 52px;
    padding: 0 8px 0 12px;
  }

  .row:hover {
    background: var(--hover);
  }

  .row[aria-selected='true'] {
    background: var(--selected);
  }

  .pictures {
    display: flex;
    flex: none;
    gap: 2px;
    width: 78px;
    height: 44px;
    background: #000;
  }

  img {
    flex: 1;
    min-width: 0;
    height: 100%;
    object-fit: cover;
  }

  .text {
    min-width: 0;
  }

  .name {
    overflow: hidden;
    color: var(--text-strong);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .about {
    margin-top: 2px;
    color: var(--text-2);
  }

  .about span {
    margin-left: 5px;
  }

  [aria-selected='true'] .about {
    color: var(--selected-text);
  }
</style>
