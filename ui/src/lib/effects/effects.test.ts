import { describe, expect, it } from 'vitest';
import type { Effects } from '../bindings/Effects';
import type { KeyAction } from '../bindings/KeyAction';
import type { KeyLog } from '../bindings/KeyLog';
import type { Keys } from '../bindings/Keys';
import type { Preset } from '../bindings/Preset';
import { dragStep, formatNumber, formatValue, parseValue, settle } from '../numbers';
import { vignetteGradient } from './formulas';
import { History } from './history';
import { isLight, rgb } from './keycap';
import { block, boxes, COMMON, dressed, labelOf, placeAt, turned, withMove } from './keys';
import { goTo, nameOf, PLACES } from './places';
import { freeName, matching, named } from './presets';
import { DEFAULTS, effective, isPlain, sameEffects, sameKeys, SECTIONS, withValue, type NumberParam } from './table';

const zoomed = (amount: number): Effects => withValue(withValue(DEFAULTS, 'zoom', 'on', true), 'zoom', 'amount', amount);
const preset = (name: string, effects: Effects, builtIn = true): Preset => ({ name, builtIn, effects });

describe('the table', () => {
  it('has clean numbers', () => {
    const numbers = SECTIONS.flatMap((s) => s.values.filter((p) => p.kind === 'number') as NumberParam[]);
    expect(numbers.filter(({ min, max, step }) => [min, max, step].some((n) => String(n).length > 5))).toEqual([]);
  });
  it('knows the kill effects', () => {
    expect(SECTIONS.filter((s) => s.at_kills).map((s) => s.key)).toEqual(['slow', 'zoom', 'shake', 'flash', 'split']);
  });
  it('knows when there is nothing to draw', () => {
    expect(isPlain(null)).toBe(true);
    expect(isPlain(withValue(DEFAULTS, 'zoom', 'amount', 50))).toBe(true);
    expect(isPlain(withValue(DEFAULTS, 'frame', 'shape', 'vertical'))).toBe(false);
    expect(isPlain(zoomed(0))).toBe(false);
  });
  it('scales with the strength, like the backend', () => {
    let e = withValue(zoomed(20), 'timing', 'strength', 50);
    e = withValue(withValue(e, 'slow', 'speed', 40), 'colour', 'saturation', 140);
    const half = effective(e);
    expect([half.zoom.amount, half.slow.speed, half.colour.saturation, half.zoom.inMs]).toEqual([10, 70, 120, 80]);
    expect(effective(half)).toEqual(half);
    expect(effective(withValue(zoomed(50), 'timing', 'strength', 200)).zoom.amount).toBe(60);
  });
  it('compares what 32 bits make of a number', () => {
    expect(sameEffects(withValue(DEFAULTS, 'colour', 'exposure', 0.35), withValue(DEFAULTS, 'colour', 'exposure', 0.3499999940395355))).toBe(true);
    expect(sameEffects(null, DEFAULTS)).toBe(true);
    expect(sameEffects(null, zoomed(12))).toBe(false);
  });
});

describe('presets', () => {
  const all = [preset('Clean', zoomed(6)), preset('Impact', zoomed(16)), preset('Copy', zoomed(6), false)];
  it('finds the one that is used', () => {
    expect(matching(all, zoomed(16), null)?.name).toBe('Impact');
    expect(matching(all, zoomed(6), 'Copy')?.name).toBe('Copy');
    expect(matching(all, zoomed(6), 'Impact')?.name).toBe('Clean');
    expect(matching(all, zoomed(7), 'Clean')).toBeNull();
    expect(matching(all, null, 'Clean')).toBeNull();
  });
  it('counts any value that was changed, also of what is switched off', () => {
    expect(matching(all, withValue(zoomed(6), 'timing', 'strength', 80), 'Clean')).toBeNull();
    expect(matching(all, withValue(zoomed(6), 'glow', 'amount', 80), 'Clean')).toBeNull();
  });
  it('compares names as Windows does', () => {
    expect(named(all, ' CLEAN ')?.name).toBe('Clean');
    expect([freeName(all, 'New'), freeName(all, 'Copy'), freeName([...all, preset('copy 2', DEFAULTS)], 'Copy')]).toEqual(['New', 'Copy 2', 'Copy 3']);
  });
});

describe('undo', () => {
  it('goes back and forth', () => {
    const history = new History<number>();
    history.add(1, 'a', false, 0);
    history.add(2, 'b', false, 10);
    expect([history.undo(3), history.undo(2), history.canUndo]).toEqual([2, 1, false]);
    expect([history.redo(1), history.redo(2), history.canRedo]).toEqual([2, 3, false]);
    history.undo(3);
    history.add(2, 'c', false, 20);
    expect(history.canRedo).toBe(false);
  });
  it('makes one step of a drag, however slow, and of quick changes', () => {
    const history = new History<number>();
    history.add(1, 'a', true, 0);
    history.add(2, 'a', true, 9000);
    history.close(9001);
    history.add(3, 'a', false, 9100);
    history.add(4, 'a', false, 20_000);
    expect([history.undo(5), history.undo(4), history.canUndo]).toEqual([4, 1, false]);
  });
  it('forgets a drag that ended where it began', () => {
    const history = new History<number>();
    history.add(1, 'a', false, 0);
    history.add(2, 'b', true, 10);
    history.dropIf((before) => before === 2);
    history.dropIf((before) => before === 2);
    expect([history.undo(2), history.canUndo]).toEqual([1, false]);
  });
  it('starts a new step after going back', () => {
    const history = new History<number>();
    history.add(1, 'a', false, 0);
    history.undo(2);
    history.add(1, 'a', false, 1);
    expect(history.canUndo).toBe(true);
  });
});

describe('numbers', () => {
  const ms = { min: 0, max: 2000, step: 10, unit: 'ms' };
  const percent = { min: 0, max: 100, step: 1, unit: '%' };
  const stops = { min: -2, max: 2, step: 0.05, unit: '' };
  it('writes them', () => {
    expect([formatValue(350, ms), formatValue(12, percent), formatValue(0.3499999940395355, stops), formatValue(-0.001, stops)]).toEqual(['350 ms', '12%', '0.35', '0.00']);
    expect([formatNumber(12.5, 1), formatNumber(4.5, 0.1), formatNumber(-40, 1)]).toEqual(['12.5', '4.5', '-40']);
  });
  it('reads what people type', () => {
    expect(['120', ' 120 ms', '0.12 s', '1e3', 'ten', '', '9999', '12 %'].map((t) => parseValue(t, ms))).toEqual([120, 120, 120, null, null, null, 2000, null]);
    expect(['12,5', '12.5%', '.5', '−3'].map((t) => parseValue(t, percent))).toEqual([12.5, 12.5, 0.5, 0]);
    expect(['-0,33', '−1.5'].map((t) => parseValue(t, stops))).toEqual([-0.33, -1.5]);
  });
  it('knows degrees', () => {
    const turn = { min: -180, max: 180, step: 1, unit: '°' };
    expect([formatValue(-14.5, turn), parseValue('-14.5°', turn), parseValue('200', turn)]).toEqual(['-14.5°', -14.5, 180]);
  });
  it('drags in steps, or finely', () => {
    expect([settle(83, ms, false), settle(83.4, ms, true), settle(0.518, stops, false)]).toEqual([80, 83, 0.5]);
    expect(dragStep(percent, 40, false)).toBe(25);
    expect(dragStep(percent, 40, true)).toBe(2.5);
    expect(dragStep(ms, 10, false)).toBe(100);
    expect(dragStep({ ...ms, perPixel: 2 }, 10, false)).toBe(20);
  });
});

describe('the key overlay', () => {
  const keys = (more: Partial<Keys> = {}): Keys => ({ ...DEFAULTS.keys, on: true, ...more });
  const [W, H] = [1920, 1080];
  /** Where a key is in the picture. */
  const spot = (k: Keys, action: KeyAction) => {
    const all = boxes(k);
    const b = block(k, all, W, H)!;
    const box = all.find((one) => one.action === action)!;
    const [x, y] = turned((box.x - b.middle[0]) * b.unit, (box.y - b.middle[1]) * b.unit, k.turn);
    return [Math.round(b.x + x), Math.round(b.y + y)];
  };
  it('names the keys', () => {
    const log = { ...COMMON, labels: [...COMMON.labels.filter((l) => l.action !== 'jump'), { action: 'jump' as const, label: 'Wheel down' }] };
    const names = (k: Keys, l: KeyLog) => (['forward', 'jump', 'fire'] as const).map((a) => labelOf(k, l, a));
    expect(names(keys(), COMMON)).toEqual(['W', '', 'M1']);
    expect(names(keys({ case: 'upper' }), log)).toEqual(['W', 'WHEEL DOWN', 'M1']);
    expect(labelOf(keys(), null, 'use')).toBe('');
  });
  it('writes in black on a light colour', () => {
    expect(['#ffffff', '#2f6bdf', '#ffee00', '#ff0000'].map((c) => isLight(rgb(c)))).toEqual([true, false, true, false]);
  });
  it('moves the rows by any amount', () => {
    const x = (k: Keys, action: KeyAction) => boxes(k).find((one) => one.action === action)!.x;
    expect([x(keys(), 'forward'), x(keys({ topOffset: 0 }), 'forward'), x(keys({ topOffset: -12.3 }), 'forward')]).toEqual([2.5, 2.75, 2.627]);
    expect([x(keys(), 'jump'), x(keys({ bottomOffset: 0 }), 'jump')]).toEqual([1.25, 1.75]);
  });
  it('leaves the other keys where they are when one is moved', () => {
    for (const turn of [0, 20]) {
      const before = keys({ turn, x: 40, y: 60 });
      const after = { ...before, ...withMove(before, { action: 'forward', x: 137.5, y: -150, w: 40 }, W, H) };
      expect(after.moved).toEqual([{ action: 'forward', x: 137.5, y: -150, w: 40 }]);
      const [a, b] = [spot(before, 'left'), spot(after, 'left')];
      expect(Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]))).toBeLessThanOrEqual(1);
      expect(spot(after, 'forward')).not.toEqual(spot(before, 'forward'));
      expect(withMove(after, { action: 'forward', x: 0, y: 0, w: 0 }, W, H).moved).toEqual([]);
    }
  });
  it('stays in the picture', () => {
    expect(placeAt(keys(), -500, 5000, W, H)).toEqual(placeAt(keys(), 0, H, W, H));
    const { x, y } = placeAt(keys(), -500, 5000, W, H);
    expect(x > 10 && x < 20 && y > 85 && y < 95).toBe(true);
  });
  it('goes to a place and knows it', () => {
    for (const [name] of PLACES) expect(nameOf({ ...keys(), ...goTo(name, keys(), 608, H) }, 608, H)).toBe(name);
    expect(nameOf(keys({ x: 41 }), W, H)).toBe('');
  });
  it('takes the look of a preset, and the place only of one\'s own', () => {
    const now = keys({ x: 12, hidden: [], topOffset: 3, corners: 1 });
    const effects = { ...DEFAULTS, keys: keys({ slant: 14, x: 70 }) };
    expect(dressed(now, { name: 'a', builtIn: true, effects })).toEqual(keys({ x: 12, hidden: [], topOffset: 3, slant: 14 }));
    expect(dressed(now, { name: 'a', builtIn: false, effects })).toEqual(effects.keys);
  });
  it('compares lists', () => {
    expect(sameKeys(keys({ moved: [{ action: 'jump', x: 1, y: 2, w: 0 }] }), keys({ moved: [{ action: 'jump', x: 1.0000001, y: 2, w: 0 }] }))).toBe(true);
    expect(sameKeys(keys(), keys({ hidden: ['use'] }))).toBe(false);
  });
});

it('draws the vignette from clear to dark', () => {
  const gradient = vignetteGradient(DEFAULTS);
  expect(gradient).toContain('rgb(0 0 0 / 0.0000) 47.50%');
  expect(gradient).toMatch(/rgb\(0 0 0 \/ 0\.0000\) 100\.00%\)$/);
  expect(vignetteGradient(withValue(DEFAULTS, 'vignette', 'on', true))).toMatch(/0\.3500\) 100\.00%\)$/);
});
