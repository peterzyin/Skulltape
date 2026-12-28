<script lang="ts">
  import type { Settings } from '../lib/bindings/Settings';
  import type { Theme } from '../lib/bindings/Theme';
  import { CUSTOM, THEMES, themeVars } from '../lib/theme';

  let { draft }: { draft: Settings } = $props();
  const all = $derived([...THEMES, { name: CUSTOM, theme: draft.customTheme }]);
  const css = (theme: Theme) => Object.entries(themeVars(theme)).map(([name, value]) => `${name}:${value}`).join(';');

  const PARTS = [
    { key: 'background', label: 'Background' },
    { key: 'accent', label: 'Accent' },
  ] as const;
</script>

<div class="themes" role="radiogroup" aria-label="Theme">
  {#each all as { name, theme } (name)}
    <label>
      <input type="radio" name="theme" value={name} checked={draft.theme === name} onchange={() => (draft.theme = name)} />
      <!-- The window, very small. -->
      <span class="small" style={css(theme)} aria-hidden="true">
        <span class="list"><i></i><i class="on"></i><i></i></span>
        <span class="stage"><i class="picture"></i><i class="game"></i><i class="voice"></i><i class="button"></i></span>
      </span>
      {name}
    </label>
  {/each}
</div>
{#if draft.theme === CUSTOM}
  {#each PARTS as { key, label } (key)}
    <div class="row">
      <label for="theme-{key}">{label}</label>
      <input id="theme-{key}" type="color" value={draft.customTheme[key]} oninput={(e) => (draft.customTheme = { ...draft.customTheme, [key]: e.currentTarget.value })} />
    </div>
  {/each}
{/if}

<style>
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 10px;
    margin: 4px -5px 12px;
  }

  .themes label {
    position: relative;
    display: grid;
    gap: 6px;
    padding: 5px 5px 7px;
    border-radius: 6px;
    text-align: center;
  }

  .themes label:hover {
    background: var(--hover);
  }

  .themes label:has(:checked) {
    box-shadow: inset 0 0 0 2px var(--value);
  }

  .themes label:has(:focus-visible) {
    outline: 2px solid var(--value);
    outline-offset: 1px;
  }

  [type='radio'] {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .small {
    display: grid;
    grid-template-columns: 32% 1fr;
    gap: 2px;
    height: 66px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--gap);
  }

  .list,
  .stage {
    display: grid;
    align-content: start;
    gap: 3px;
    background: var(--panel);
  }

  .list {
    padding: 5px 4px;
  }

  .list i {
    height: 9px;
    border-radius: 1px;
    background: var(--raised);
  }

  .list .on {
    background: var(--selected);
  }

  .picture {
    height: 27px;
    background: #000;
  }

  .game,
  .voice {
    height: 6px;
    margin: 0 5px;
    background: var(--wave-game);
  }

  .voice {
    background: var(--wave-voice);
  }

  .button {
    justify-self: end;
    width: 24px;
    height: 7px;
    margin-right: 5px;
    border-radius: 4px;
    background: var(--accent);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 34px;
  }

  [type='color'] {
    width: 44px;
    height: 26px;
    padding: 2px;
    border: 1px solid var(--field-line);
    border-radius: 4px;
    background: var(--input);
  }
</style>
