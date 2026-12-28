<script lang="ts">
  let { id, value, min = 0, max, step = 0.01, label, text, describedby, disabled = false, change, done }: {
    id?: string;
    value: number;
    min?: number;
    max: number;
    step?: number;
    label: string;
    /** The value as a screen reader says it. */
    text: string;
    /** The id of an explanation. */
    describedby?: string;
    disabled?: boolean;
    change: (value: number) => void;
    /** Let go after a change. */
    done?: () => void;
  } = $props();
</script>

<input
  {id}
  type="range"
  {min}
  {max}
  {step}
  {value}
  {disabled}
  aria-label={label}
  aria-valuetext={text}
  aria-describedby={describedby}
  oninput={(e) => change(e.currentTarget.valueAsNumber)}
  onchange={() => done?.()}
  onpointerup={(e) => e.currentTarget.blur()}
/>

<style>
  input {
    appearance: none;
    width: 100%;
    min-width: 0;
    height: 18px;
    background: linear-gradient(var(--rail), var(--rail)) center / 100% 2px no-repeat;
  }

  input::-webkit-slider-thumb {
    appearance: none;
    width: 12px;
    height: 12px;
    border: 1.5px solid var(--knob);
    border-radius: 6px;
    background: var(--panel);
  }

  input:hover::-webkit-slider-thumb {
    border-color: var(--text-top);
  }

  input:focus-visible {
    border-radius: 3px;
  }

  input:disabled {
    opacity: 0.4;
  }
</style>
