// The formulas against those of the export: samples.json is written by crates/effects/tests/samples.rs.
import { describe, expect, it } from 'vitest';
import type { Effects } from '../bindings/Effects';
import type { KeyLog } from '../bindings/KeyLog';
import type { Shape } from '../bindings/Shape';
import type { Span } from '../bindings/Span';
import type { KeyAction } from '../bindings/KeyAction';
import { colour, cropWidth, fall, flash, hold, shake, split, starts, vignette, zoom } from './formulas';
import { block, boxes, light, presses } from './keys';
import { paints, placed, type Pen } from './keycap';
import samples from './samples.json';
import { DEFAULTS } from './table';
import { speed, TimeMap } from './time';

/** Samples hold only what differs from the defaults, and are switched on. */
const look = (partial: object): Effects =>
  Object.fromEntries(
    Object.entries(DEFAULTS).map(([key, values]) => [key, { ...values, ...('on' in values && { on: true }), ...(partial as Record<string, object>)[key] }]),
  ) as Effects;

function near(result: unknown, wanted: unknown) {
  if (typeof wanted === 'number') expect(Math.abs((result as number) - wanted), `${result} instead of ${wanted}`).toBeLessThan(2e-3);
  else if (wanted === null) expect(result).toBeNull();
  else if (typeof wanted === 'string') expect(result).toBe(wanted);
  else for (const [key, value] of Object.entries(wanted as object)) near((result as Record<string, unknown>)[key], value);
}

describe('the live picture is that of the export', () => {
  it('rises and falls', () => {
    for (const s of samples.envelopes.hold) near(hold(s.d, s.in, s.hold, s.out), s.result);
    for (const s of samples.envelopes.fall) near(fall(s.d, s.length), s.result);
  });
  it('picks the kills', () => {
    for (const s of samples.kills.chosen) {
      const kills = s.kills.map(({ atMs, headshot }) => ({ time: atMs, headshot }));
      expect(starts(look(s.effects), kills, s.clip as Span)).toEqual(s.result);
    }
  });
  it('moves at the kills', () => {
    const { atKills } = samples;
    for (const s of atKills.zoom) near(zoom(look(s.effects), s.t, s.kills), s.result);
    for (const s of atKills.shake) near(shake(look(s.effects), s.t, s.kills, s.height), s.result);
    for (const s of atKills.split) near(split(look(s.effects), s.t, s.kills, s.height), s.result);
    for (const s of atKills.flash) near(flash(look(s.effects), s.t, s.kills), s.result);
  });
  it('has the same colours', () => {
    for (const s of samples.colour) near(colour(look(s.effects), s.rgb as [number, number, number]), s.result);
    for (const s of samples.vignette) near(vignette(look(s.effects), s.r), s.result);
  });
  it('runs slower at the same places', () => {
    for (const s of samples.slow) {
      const { slow } = look(s.effects);
      near(speed(slow, s.kills, s.u), s.result.speed);
      const { t } = s.result;
      const map = new TimeMap(slow, s.kills, 10_000);
      expect(Math.abs(map.toOutput(s.u) - t), `${map.toOutput(s.u)} instead of ${t}`).toBeLessThan(0.5);
      expect(Math.abs(map.toSource(t) - s.u)).toBeLessThan(0.5);
    }
  });
  it('keeps the same part', () => {
    for (const s of samples.frame.crop) expect(cropWidth(s.shape as Shape, s.width, s.height)).toBe(s.result.width);
  });
  it('has the keys at the same places', () => {
    for (const s of samples.keys.block) {
      const { keys } = look(s.effects);
      const all = boxes(keys);
      const { x, y, unit, width, height } = block(keys, all, s.width, s.height)!;
      near({ x, y, unit, width, height, boxes: all.map((k) => [k.action, k.x, k.y, k.w, k.h]) }, s.result);
    }
  });
  it('makes the keys of the same parts', () => {
    // Letters are measured by the browser, which these values do not depend on.
    const pen: Pen = { capital: 0.7, width: (text) => text.length * 0.6 };
    for (const s of samples.keys.paints) {
      const { keys } = look(s.effects);
      const box = boxes(keys)[s.key];
      const parts = paints(keys, box, 'Ab', s.level, pen).map((p) => [...p.colour, p.opacity, p.blur]);
      expect(parts.length).toBe(s.result.paints.length);
      near({ place: placed(keys, box, s.level), paints: parts }, s.result);
    }
  });
  it('lights the keys at the same time', () => {
    const pressed = presses(samples.keys.log as KeyLog);
    for (const s of samples.keys.lit) {
      const { fadeMs, offsetMs } = look(s.effects).keys;
      near(light(pressed, s.action as KeyAction, s.at - offsetMs, fadeMs), s.result);
    }
  });
});
