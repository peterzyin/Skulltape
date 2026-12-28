<script lang="ts">
  // The picture in small: eight places at its edges. The middle belongs to the crosshair.
  const GRID = ['topLeft', 'top', 'topRight', 'left', null, 'right', 'bottomLeft', 'bottom', 'bottomRight'];

  let { options, value, label, change }: {
    options: [string, string][];
    /** Empty when it is at none of them. */
    value: string;
    label: string;
    change: (value: string) => void;
  } = $props();

  let root = $state<HTMLElement>();
  const nameOf = $derived(Object.fromEntries(options));

  function onkeydown(e: KeyboardEvent) {
    const steps: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const step = steps[e.key];
    if (!step || e.ctrlKey) return;
    e.preventDefault();
    const at = GRID.indexOf(value || 'topLeft');
    const go = (n: number) => [(n % 3) + step[0], Math.floor(n / 3) + step[1]];
    let [x, y] = go(at);
    // Across the empty middle.
    if (x === 1 && y === 1) [x, y] = go(4);
    if (x < 0 || x > 2 || y < 0 || y > 2) return;
    change(GRID[y * 3 + x]!);
    (root!.children[y * 3 + x] as HTMLElement).focus();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus (the places take the focus) -->
<div class="places" role="radiogroup" aria-label={label} bind:this={root} {onkeydown}>
  {#each GRID as place (place)}
    {#if place}
      <button
        type="button"
        role="radio"
        aria-checked={place === value}
        aria-label={nameOf[place]}
        title={nameOf[place]}
        tabindex={place === (value || 'topLeft') ? 0 : -1}
        onclick={() => change(place)}
      ></button>
    {:else}
      <span></span>
    {/if}
  {/each}
</div>

<style>
  .places {
    display: grid;
    grid-template-columns: repeat(3, 22px);
    grid-template-rows: repeat(3, 13px);
    width: fit-content;
    padding: 2px;
    border: 1px solid var(--field-line);
    border-radius: 4px;
    background: var(--input);
  }

  button {
    display: grid;
    place-items: center;
    border-radius: 2px;
  }

  button::before {
    content: '';
    width: 12px;
    height: 5px;
    border-radius: 1px;
    background: var(--rail);
  }

  button:hover::before {
    background: var(--icon);
  }

  button[aria-checked='true']::before {
    background: var(--value);
  }
</style>
