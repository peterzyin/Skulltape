import { describe, expect, it } from 'vitest';
import type { MotionPart } from '../bindings/MotionPart';
import { codec, frameAt, frames, nextPart, partAt, stretches } from './parts';

const part = (startMs: number, count = 60, stepMs = 1000 / 60): MotionPart => ({
  startMs,
  endMs: startMs + 1000,
  times: Array.from({ length: count }, (_, i) => Math.round((startMs + i * stepMs) * 100) / 100),
  file: `${startMs}`,
  ready: false,
});
const parts = [part(0), part(1000), part(3000)];

describe('the stream', () => {
  const unit = (type: number, ...more: number[]) => [0, 0, 0, 1, type, ...more];
  const file = new Uint8Array([
    ...unit(9, 16), ...unit(0x67, 0x64, 0, 0x1f, 8), ...unit(0x68, 1), ...unit(0x65, 7, 7, 7),
    ...unit(9, 48), 0, 0, 1, 0x41, 5, 5,
    ...unit(9, 48), ...unit(0x41, 6),
  ]);
  it('falls into frames', () => {
    const found = frames(file);
    expect(found.map((f) => f.key)).toEqual([true, false, false]);
    expect(found.reduce((sum, f) => sum + f.data.length, 0)).toBe(file.length);
    expect([...found[2].data]).toEqual([...unit(9, 48), ...unit(0x41, 6)]);
  });
  it('says what it needs', () => {
    expect(codec(file)).toBe('avc1.64001f');
    expect(codec(new Uint8Array(20))).toBeNull();
    expect(frames(new Uint8Array(20))).toEqual([]);
  });
});

describe('what to show', () => {
  it('finds the part', () => {
    expect(partAt(parts, 0)).toBe(0);
    expect(partAt(parts, 999.4)).toBe(0);
    expect(partAt(parts, 999.6)).toBe(1);
    expect(partAt(parts, 2500)).toBe(-1);
    expect(partAt(parts, 3500)).toBe(2);
    expect(partAt(parts, 9000)).toBe(-1);
    expect(partAt([], 0)).toBe(-1);
  });
  it('shows the frame that has begun', () => {
    expect(frameAt(parts[1], 1000, null)).toBe(0);
    expect(frameAt(parts[1], 1016.6, null)).toBe(1);
    expect(frameAt(parts[1], 1030, null)).toBe(1);
    expect(frameAt(parts[1], 1999, null)).toBe(59);
  });
  it('shows each frame once, though the clock trembles', () => {
    let before: number | null = null;
    const seen: number[] = [];
    for (let i = 0; i < 60; i++) {
      // Right at the change from one frame to the next, a little before or after it.
      const ms = i * (1000 / 60) + (i % 2 ? 2 : -2) + 1000;
      before = frameAt(parts[1], Math.max(1000, ms), before);
      seen.push(before);
    }
    expect(seen).toEqual(Array.from({ length: 60 }, (_, i) => i));
  });
});

describe('slow motion on the screen', () => {
  it('never steps back', () => {
    let before: number | null = null;
    // A third of the speed, so about three times as many pictures as frames, and an uneven clock.
    for (let i = 0; i < 180; i++) {
      const now: number = frameAt(parts[1], 1000 + i * 5.5 + (i % 3), before);
      if (before !== null) expect([before, before + 1]).toContain(now);
      before = now;
    }
    expect(before).toBe(59);
  });
});

describe('what to make', () => {
  const all = { startMs: 0, endMs: 4000 };
  it('begins at the playhead and comes back', () => {
    expect(nextPart(parts, new Set(), 1500, all)).toBe(1);
    expect(nextPart(parts, new Set(['1000']), 1500, all)).toBe(2);
    expect(nextPart(parts, new Set(['1000', '3000']), 1500, all)).toBe(0);
    expect(nextPart(parts, new Set(['0', '1000', '3000']), 1500, all)).toBe(-1);
  });
  it('leaves out what is cut off', () => {
    expect(nextPart(parts, new Set(), 0, { startMs: 1200, endMs: 2500 })).toBe(1);
    expect(nextPart(parts, new Set(['1000']), 0, { startMs: 1200, endMs: 2500 })).toBe(-1);
  });
  it('makes one line of neighbours', () => {
    expect(stretches(parts, new Set())).toEqual([{ startMs: 0, endMs: 2000, ready: false }, { startMs: 3000, endMs: 4000, ready: false }]);
    expect(stretches(parts, new Set(['0'])).map((s) => s.ready)).toEqual([true, false, false]);
  });
});
