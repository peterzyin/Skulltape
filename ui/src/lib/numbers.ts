// Numbers as the user reads, types and drags them.

export type Scale = {
  min: number;
  max: number;
  step: number;
  unit: string;
  /** How much a drag of one pixel changes, where the usual pace does not suit. */
  perPixel?: number;
};

const decimals = (step: number) => (step >= 1 ? 0 : step >= 0.1 ? 1 : 2);

/** The smallest change by hand: finer than the slider's step, but still readable. */
export const fineStep = (step: number) => (step >= 5 ? 1 : step >= 1 ? 0.1 : 0.01);

/** Inside the limits, in fine steps. */
export function tidy(value: number, { min, max, step }: Scale): number {
  const fine = fineStep(step);
  return Number(Math.max(min, Math.min(max, Math.round(value / fine) * fine)).toFixed(2));
}

/** `12`, `0.05`, `12.3`: as many decimals as the step has, or the value needs. */
export function formatNumber(value: number, step: number): string {
  const short = value.toFixed(decimals(step));
  const full = String(Number(value.toFixed(2)));
  const text = Number(short) === Number(full) ? short : full;
  return Number(text) === 0 ? text.replace('-', '') : text;
}

/** `12%`, `14°`, `350 ms` */
export function formatValue(value: number, { step, unit }: Scale): string {
  return formatNumber(value, step) + (/^[a-z]/i.test(unit) ? ` ${unit}` : unit);
}

/** What was typed, with or without the unit, or `null` if it is not a number. */
export function parseValue(text: string, scale: Scale): number | null {
  const [, number, unit] = /^\s*([-+−]?(?:\d+(?:[.,]\d*)?|[.,]\d+))\s*(%|°|[a-z]*)\s*$/i.exec(text) ?? [];
  if (number === undefined) return null;
  const typed = unit.toLowerCase();
  const seconds = typed === 's' && scale.unit === 'ms';
  if (typed && !seconds && typed !== scale.unit.toLowerCase()) return null;
  return tidy(Number(number.replace('−', '-').replace(',', '.')) * (seconds ? 1000 : 1), scale);
}

/** How far a drag over the value goes: the whole range takes about 160 px or more, unless it has its own pace. */
export function dragStep({ min, max, step, perPixel = Math.min(step, (max - min) / 160) }: Scale, pixels: number, fine: boolean): number {
  return pixels * perPixel * (fine ? 0.1 : 1);
}

/** After a drag: in the slider's steps, or in fine ones. */
export const settle = (value: number, scale: Scale, fine: boolean) => {
  const { min, step } = scale;
  return tidy(fine ? value : min + Math.round((value - min) / step) * step, scale);
};
