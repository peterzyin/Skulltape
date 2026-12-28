import { describe, expect, it } from 'vitest';
import type { SlowSound } from '../bindings/SlowSound';
import { DEFAULTS } from '../effects/table';
import { TimeMap } from '../effects/time';
import { retime } from './retime';

const RATE = 48_000;
const HZ = 440;
const tone = (seconds: number) => Float32Array.from({ length: RATE * seconds }, (_, i) => 0.5 * Math.sin((2 * Math.PI * HZ * i) / RATE));
// Half speed from 0.9 to 1.4 s, with 0.2 s to get there and back.
const slow = { ...DEFAULTS.slow, on: true, speed: 50, beforeMs: 100, holdMs: 400, easeMs: 200 };
const time = new TimeMap(slow, [1000], 3000);
const play = (how: SlowSound) => retime([tone(3), tone(3)], time, how)[1];

/** By counting how often it goes up through zero. */
function pitch(sound: Float32Array, fromMs: number, toMs: number): number {
  let ups = 0;
  for (let i = fromMs * 48; i < toMs * 48; i++) if (sound[i - 1] < 0 && sound[i] >= 0) ups++;
  return (ups * 1000) / (toMs - fromMs);
}
const steepest = (sound: Float32Array) => sound.reduce((most, v, i) => (i ? Math.max(most, Math.abs(v - sound[i - 1])) : 0), 0);
const STEP = Math.PI * (HZ / RATE);
/** In the slowest part. */
const [FROM, TO] = [1200, 1700];

describe('the sound of slow motion', () => {
  it('is as long as the picture', () => {
    for (const how of ['slowed', 'keepPitch', 'mute'] as const) expect(play(how).length).toBe(Math.round(time.toOutput(3000) * 48));
  });
  it('is untouched elsewhere', () => {
    const [sound, whole] = [play('slowed'), tone(3)];
    expect(sound.subarray(0, 700 * 48)).toEqual(whole.subarray(0, 700 * 48));
    expect(sound.subarray(-1000 * 48)).toEqual(whole.subarray(-1000 * 48));
  });
  it('gets deeper when slowed', () => {
    expect(pitch(play('slowed'), FROM, TO)).toBeCloseTo(HZ / 2, -1);
  });
  it('can keep its pitch', () => {
    expect(pitch(play('keepPitch'), FROM, TO)).toBeCloseTo(HZ, -1);
  });
  it('can be silent', () => {
    const sound = play('mute');
    expect(sound.subarray(FROM * 48, TO * 48).every((v) => v === 0)).toBe(true);
    expect(pitch(sound, 100, 600)).toBeCloseTo(HZ, -1);
  });
  it('never clicks', () => {
    for (const how of ['slowed', 'keepPitch', 'mute'] as const) expect(steepest(play(how)), how).toBeLessThan(STEP * 1.15);
  });
  it('can begin and end in a slow part', () => {
    const short = new TimeMap(slow, [0, 1000], 1100);
    for (const how of ['slowed', 'keepPitch', 'mute'] as const) {
      const [sound] = retime([tone(1.1)], short, how);
      expect(sound.length).toBe(Math.round(short.toOutput(1100) * 48));
      expect(sound.every(Number.isFinite)).toBe(true);
    }
  });
  it('may be shorter than the video', () => {
    expect(retime([tone(0.5)], time, 'slowed')[0].length).toBe(24_000);
    expect(retime([new Float32Array(0)], time, 'slowed')[0].length).toBe(0);
  });
});
