<script lang="ts">
  // One end of a clip in the timeline.
  import { timecode } from '../lib/format';

  let { end, label, left, value, max, set, grab, nudge }: {
    end: 'startMs' | 'endMs';
    label: string;
    /** In %. */
    left: number;
    value: number;
    max: number;
    /** It is not where the file ends. */
    set: boolean;
    grab: (e: PointerEvent) => void;
    nudge: (ms: number) => void;
  } = $props();

  function onkeydown(e: KeyboardEvent) {
    const direction = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
    if (!direction || e.ctrlKey) return;
    e.preventDefault();
    nudge(direction * (e.shiftKey ? 1000 : 100));
  }
</script>

<div
  class={['handle', end, { set }]}
  style:left="{left}%"
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax={max}
  aria-valuenow={value}
  aria-valuetext={timecode(value)}
  title={label}
  onpointerdown={(e) => {
    e.stopPropagation();
    if (e.button === 0) grab(e);
  }}
  {onkeydown}
></div>

<style>
  .handle {
    position: absolute;
    top: var(--handle-top, 24px);
    bottom: 0;
    z-index: 2;
    width: 14px;
    margin-left: -7px;
    cursor: ew-resize;
    touch-action: none;
  }

  .handle::before {
    content: '';
    position: absolute;
    inset: var(--handle-inset, 18px) 5px 0;
    border: solid var(--dim);
    border-width: 2px;
  }

  .handle.startMs::before {
    left: 7px;
    border-right: 0;
  }

  .handle.endMs::before {
    right: 7px;
    border-left: 0;
  }

  .handle.set::before,
  .handle:hover::before {
    border-color: var(--text-top);
  }

  :global(.fullscreen) .handle {
    display: none;
  }
</style>
