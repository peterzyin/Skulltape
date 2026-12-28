<script lang="ts">
  // The name of a setting. What it does appears while the mouse is on it, or the keyboard on its control.
  // The control points to the explanation with `aria-describedby="{id}-hint"`.
  let { id, text, hint, heading = false }: { id: string; text: string; hint?: string; /** Stands above its control. */ heading?: boolean } = $props();
</script>

<span class={['label', { heading }]}>
  {#if heading}<span class="name">{text}</span>{:else}<label class="name" for={id}>{text}</label>{/if}
  {#if hint}<span class="tip" role="tooltip" id="{id}-hint">{hint}</span>{/if}
</span>

<style>
  .label {
    position: relative;
    anchor-name: --label;
    anchor-scope: --label;
  }

  .heading {
    display: block;
    width: fit-content;
    margin-bottom: 4px;
  }

  .tip {
    display: none;
    /* Fixed, so that a scrolling panel does not cut it off; above the name where there is no room below. */
    position: fixed;
    position-anchor: --label;
    position-try-fallbacks: flip-block;
    z-index: 20;
    top: anchor(bottom);
    left: anchor(left);
    margin: 5px 0;
    width: max-content;
    max-width: var(--tip, 280px);
    padding: 6px 9px;
    border: 1px solid var(--popup-line);
    border-radius: 5px;
    background: var(--popup);
    color: var(--text);
    font-weight: 400;
    text-align: left;
    white-space: normal;
    pointer-events: none;
  }

  /* Not for text fields: they count as focused by the keyboard also after a click. */
  .name:hover + .tip,
  :global(.row:has(:focus-visible:not(input))) .tip {
    display: block;
    animation: wait 0.35s;
  }

  @keyframes wait {
    0%,
    99% {
      visibility: hidden;
    }
  }
</style>
