<script lang="ts">
  // The key overlay: its look, which keys it has, and where it stands.
  import * as api from '../../lib/api';
  import { app } from '../../lib/app.svelte';
  import type { KeyFont } from '../../lib/bindings/KeyFont';
  import type { Keys } from '../../lib/bindings/Keys';
  import { block, boxes } from '../../lib/effects/keys';
  import { familyOf } from '../../lib/effects/pen.svelte';
  import { goTo, nameOf, PLACES } from '../../lib/effects/places';
  import { DEFAULTS, sameKeys, SECTIONS, type Param } from '../../lib/effects/table';
  import Dropdown from '../Dropdown.svelte';
  import ParamRow from '../effects/ParamRow.svelte';
  import Segments from '../effects/Segments.svelte';
  import Icon from '../Icon.svelte';
  import Toggle from '../Toggle.svelte';
  import ColourChip from './ColourChip.svelte';
  import Fold from './Fold.svelte';
  import KeyPicker from './KeyPicker.svelte';
  import KeyPresets from './KeyPresets.svelte';
  import MovedKey from './MovedKey.svelte';
  import PlacePicker from './PlacePicker.svelte';
  import Row from './Row.svelte';

  const look = app.look;
  const section = SECTIONS.find((s) => s.key === 'keys')!;
  const param = Object.fromEntries(section.values.map((p) => [p.key, p])) as Record<keyof Keys, Param>;
  const fonts = param.font.kind === 'choice' ? (param.font.options as [KeyFont, string][]) : [];

  const keys = $derived(look.values.keys);
  /** A double-click on a value goes back to the preset, or to how it was at first. */
  const resting = $derived(look.keyPresets.all.find((p) => p.name === look.keyPresets.chosen)?.effects ?? DEFAULTS);
  const picture = $derived(look.picture);
  const settings = $derived(app.settings);
  const forNew = $derived(!!settings?.newClipKeys && sameKeys(settings.newClipKeys, { ...keys, on: true }));

  const shape = $derived(({ 0: 'box', 22: 'rounded', 50: 'circle' } as Record<number, string>)[keys.corners] ?? '');
  const SHAPES: Record<string, number> = { box: 0, rounded: 22, circle: 50 };
  const rows = $derived(keys.topOffset === -25 && keys.bottomOffset === -50 ? 'keyboard' : !keys.topOffset && !keys.bottomOffset ? 'grid' : '');

  const place = (to: Partial<Keys>, what: string) => look.patch('keys', to, what);

  // Leaving the tab ends what only it shows.
  $effect(() => () => (look.movingKeys = false));

  /** Too large for the picture, so a larger number changes nothing. */
  const full = $derived.by(() => {
    const b = block(keys, boxes(keys), picture.width, picture.height);
    return !!b && b.unit < (keys.size / 100) * picture.height - 0.5;
  });
</script>

{#snippet row(name: keyof Keys)}<ParamRow {section} param={param[name]} {resting} />{/snippet}

<div class="panel">
  <div class="body">
    {#if app.clip && !app.clip.keys}
      <div class="empty">
        <p>No keys were recorded with this clip.</p>
        {#if settings?.recordKeys}
          <p>New clips will have them.</p>
        {:else}
          <p>Switch on key recording, and new clips will have them.</p>
          <button type="button" class="button" onclick={() => app.do(api.openSettings('Recording'))}>Open Settings</button>
        {/if}
      </div>
    {:else if app.clip}
      <div class="top">
        <span>Show keys</span>
        <Toggle on={keys.on} label="Show keys" change={(on) => look.showKeys(on)} />
      </div>
      <div class={['all', { off: !keys.on }]}>
        <KeyPresets />
        <Fold id="keys" title="Keys">
          <KeyPicker />
          {@render row('mouse')}
          <Row id="keys-rows" text="Rows" hint="How the rows stand against each other.">
            <Segments
              options={[['keyboard', 'Keyboard'], ['grid', 'Grid']]}
              value={rows}
              label="Rows"
              change={(v) => place(v === 'grid' ? { topOffset: 0, bottomOffset: 0 } : { topOffset: -25, bottomOffset: -50 }, 'keys.rows')}
            />
          </Row>
          {@render row('topOffset')}
          {@render row('bottomOffset')}
          <MovedKey />
        </Fold>
        <Fold id="shape" title="Shape">
          <Row id="keys-shape" text="Shape">
            <Segments options={[['box', 'Box'], ['rounded', 'Rounded'], ['circle', 'Circle']]} value={shape} label="Shape" change={(v) => place({ corners: SHAPES[v] }, 'keys.shape')} />
          </Row>
          {@render row('corners')}
          {@render row('gap')}
          {@render row('rowGap')}
          {@render row('slant')}
          {@render row('depth')}
        </Fold>
        <Fold id="colour" title="Colour">
          <div class="colours">
            <span></span><em>Normal</em><em>Pressed</em>
            <span>Fill</span>
            <ColourChip {section} colour={param.fill} opacity={param.fillOpacity} label="Fill" {resting} />
            <ColourChip {section} colour={param.pressedFill} opacity={param.pressedFillOpacity} label="Pressed fill" {resting} />
            <span>Outline</span>
            <ColourChip {section} colour={param.line} opacity={param.lineOpacity} label="Outline" {resting} />
            <ColourChip {section} colour={param.pressedLine} opacity={param.pressedLineOpacity} label="Pressed outline" {resting} />
            <span>Letters</span>
            <ColourChip {section} colour={param.text} opacity={param.textOpacity} label="Letters" {resting} />
            <ColourChip {section} colour={param.pressedText} opacity={param.pressedTextOpacity} auto={param.autoText} label="Pressed letters" {resting} />
          </div>
          {@render row('lineWidth')}
          {@render row('shadow')}
          {#if keys.shadow}
            {@render row('shadowSize')}
            {@render row('shadowDrop')}
          {/if}
        </Fold>
        <Fold id="letters" title="Letters">
          <Row id="keys-font" text="Font">
            <Dropdown
              label="Font"
              look="field font"
              entries={fonts.map(([font, label]) => ({ label, font: familyOf(font), checked: font === keys.font, run: () => look.set('keys', 'font', font) }))}
            >
              <span style:font-family={familyOf(keys.font)}>{fonts.find(([font]) => font === keys.font)?.[1]}</span><Icon name="down" />
            </Dropdown>
          </Row>
          {@render row('weight')}
          {@render row('textSize')}
          {@render row('wordSize')}
          {@render row('spacing')}
          {@render row('case')}
          {@render row('labels')}
        </Fold>
        <Fold id="pressed" title="When pressed">
          {@render row('glow')}
          {#if keys.glow}{@render row('glowSize')}{/if}
          {@render row('grow')}
          {@render row('fadeMs')}
          {@render row('offsetMs')}
        </Fold>
        <Fold id="place" title="Place">
          {@render row('size')}
          {#if full}<p class="note">As large as fits</p>{/if}
          {@render row('opacity')}
          {@render row('turn')}
          <Row id="keys-place" text="Position">
            <PlacePicker options={PLACES} value={nameOf(keys, picture.width, picture.height)} label="Position" change={(v) => place(goTo(v, keys, picture.width, picture.height), 'keys.move')} />
          </Row>
          {@render row('x')}
          {@render row('y')}
        </Fold>
      </div>
    {/if}
  </div>

  {#if app.clip?.keys}
    <footer>
      <button type="button" class="button" disabled={sameKeys({ ...keys, on: false }, DEFAULTS.keys)} onclick={() => look.resetKeys()}>Reset</button>
      {#if settings && !settings.recordKeys}
        <span class="recording">Key recording is off. <button type="button" class="link" onclick={() => app.do(api.openSettings('Recording'))}>Settings</button></span>
      {:else}
        <button type="button" class="button" title={forNew ? 'New clips start with these keys' : 'New clips will start with these keys'} disabled={forNew} onclick={() => look.useForNewClips(keys)}>
          {#if forNew}<Icon name="check" />Used for new clips{:else}Use for new clips{/if}
        </button>
      {/if}
    </footer>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-height: 0;
  }

  .body {
    /* From the names to the edge of the window. */
    --tip: min(280px, var(--panel-width) - 36px);
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }

  .top {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    height: 40px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
    color: var(--text-strong);
    font-weight: 500;
  }

  .all {
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
  }

  .off {
    opacity: 0.55;
  }

  .colours {
    display: grid;
    grid-template-columns: 78px 1fr 1fr;
    align-items: center;
    gap: 6px 8px;
    margin-bottom: 6px;
    color: var(--icon);
  }

  em {
    color: var(--text-2);
    font-size: 11px;
    font-style: normal;
  }

  .body :global(.dropdown) {
    flex: 1;
  }

  .body :global(.more .dropdown) {
    flex: none;
  }

  .body :global(.font) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    height: 24px;
    padding: 0 6px 0 9px;
    font-size: 13px;
  }

  .note {
    padding-left: 86px;
    color: var(--text-2);
  }

  .empty {
    padding: 16px 12px;
    color: var(--text-2);
  }

  .empty p {
    margin-bottom: 10px;
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 44px;
    padding: 0 12px;
    background: var(--panel);
  }

  .recording {
    color: var(--text-2);
  }
</style>
