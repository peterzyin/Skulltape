<script lang="ts">
  import { fileUrl } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { carry } from '../lib/carry.svelte';
  import { clipMenu, openMenu } from '../lib/menus.svelte';
  import type { Clip } from '../lib/bindings/Clip';
  import { clipTitle, headshots, killCount, killsTitle, length, plural } from '../lib/format';
  import { ICONS } from '../lib/icons';
  import { weaponIcon, weaponsUsed } from '../lib/weapons';
  import GameIcon from './GameIcon.svelte';
  import Icon from './Icon.svelte';

  let { clip, selected }: { clip: Clip; selected: boolean } = $props();
  const picked = $derived(app.picked.has(clip.id));

  function press(e: PointerEvent) {
    if (e.button !== 0) return;
    const clicked = () => {
      if (e.ctrlKey || e.shiftKey) app.pick(clip.id, e.shiftKey);
      else void app.open(clip.id, true);
    };
    // One of several takes the others along.
    carry.start(e, () => (picked ? app.pickedClips.toSorted((a, b) => a.startedAt - b.startedAt) : [clip]), clicked);
  }
  const kills = $derived(killCount(clip));
  const heads = $derived(headshots(clip));
  const used = $derived(weaponsUsed(clip.kills));
</script>

<!-- The list has the focus; its arrow keys and S do the same as these clicks. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class={['row', { picked, open: selected }]}
  id="clip-{clip.id}"
  role="option"
  tabindex="-1"
  aria-selected={selected || picked}
  onpointerdown={press}
  oncontextmenu={(e) => openMenu(e, clipTitle(clip), clipMenu(clip))}
>
  <div class="picture">
    {#if clip.thumbnail}<img src={fileUrl(clip.thumbnail)} alt="" loading="lazy" decoding="async" draggable="false" />{/if}
  </div>
  <div class="text">
    {#snippet which()}
      <span class="round">R{clip.round}</span>
      <span class={['kills', { big: kills >= 4 }]}>{killsTitle(kills)}</span>
    {/snippet}
    {#if clip.name}
      <div class="own" title={clip.name}>{clip.name}</div>
    {:else}
      <div class="first">
        {@render which()}
        {#if heads}
          <span class="heads" role="img" aria-label={plural(heads, 'headshot')} title={plural(heads, 'headshot')}>
            <GameIcon url={ICONS.headshot} height={14} />{heads}
          </span>
        {/if}
      </div>
    {/if}
    <div class="second">
      {#if clip.name}{@render which()}{/if}
      <span class="length">{length(clip.durationMs)}</span>
      <span class="weapons" title={used.map((w) => w.title).join(', ')}>
        <!-- There is room for one name at most; the others are in the tooltip. -->
        {#each used as { title, weapon }, i (title)}
          <span class="weapon">
            <GameIcon url={weaponIcon(weapon)} height={12} />
            {#if !weaponIcon(weapon)}{title}{:else if i === 0 && used.length < 3 && !clip.name}<span class="name">{title}</span>{:else}<span class="sr">{title}</span>{/if}
          </span>
        {/each}
      </span>
    </div>
  </div>
  {#if clip.favourite}<span class="sr">Favourite</span>{/if}
  <!-- Only for the mouse: an option in a list cannot hold a button. The key S and the Edit menu do the same. -->
  <span class="icon-button add" aria-hidden="true" title="Add to the timeline" onpointerdown={(e) => e.stopPropagation()} onclick={() => void app.add([clip])}>
    <Icon name="plus" />
  </span>
  <span
    class={['icon-button', { on: clip.favourite }]}
    aria-hidden="true"
    title={clip.favourite ? 'Remove from favourites (S)' : 'Add to favourites (S)'}
    onpointerdown={(e) => e.stopPropagation()}
    onclick={() => app.edit({ favourite: !clip.favourite }, clip.id)}
  >
    <Icon name={clip.favourite ? 'starred' : 'star'} />
  </span>
</div>

<style>
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 9px;
    height: 52px;
    padding: 0 8px 0 12px;
    /* 300 clips: only the visible ones cost anything. */
    content-visibility: auto;
    contain-intrinsic-height: 52px;
  }

  .row:hover {
    background: var(--hover);
  }

  /* The selection already shows where the keyboard is. */
  .row:focus-visible {
    outline: none;
  }

  .row[aria-selected='true'] {
    background: var(--selected);
  }

  .picture {
    width: 78px;
    height: 44px;
    background: #000;
    flex: none;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .first,
  .second {
    display: flex;
    gap: 7px;
    white-space: nowrap;
  }

  .round {
    color: var(--text-strong);
    min-width: 24px;
  }

  .kills {
    /* As wide as "Ace", so that the headshots stand in a column. */
    min-width: 23px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .kills.big {
    color: var(--amber);
  }

  .own {
    overflow: hidden;
    margin-right: 28px;
    color: var(--text-strong);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Beside both buttons. */
  .row:hover .own {
    margin-right: 56px;
  }

  .weapons {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .second {
    margin-top: 2px;
    color: var(--text-2);
  }

  .length {
    flex: none;
    min-width: 28px;
  }

  .heads {
    display: flex;
    align-items: center;
    gap: 3px;
    color: var(--text-2);
  }

  .weapon {
    margin-right: 6px;
  }

  @container list (width < 264px) {
    /* The icon says it; the text stays for screen readers. */
    .name {
      font-size: 0;
    }

    .weapon {
      margin-right: 3px;
    }
  }

  [aria-selected='true'] :is(.second, .heads) {
    color: var(--selected-text);
  }

  .row.picked {
    box-shadow: inset 3px 0 var(--value);
  }

  /* The open one stands out from the others that were chosen. */
  .row.picked:not(.open) {
    background: var(--picked);
  }

  /* On the first line, so that the weapons can use the whole second one. */
  .icon-button {
    position: absolute;
    top: 2px;
    right: 8px;
    opacity: 0;
  }

  .icon-button.add {
    right: 36px;
  }

  .row:hover .icon-button,
  .icon-button.on,
  .open .icon-button:not(.add) {
    opacity: 1;
  }

  .icon-button.on {
    color: var(--amber);
  }
</style>
