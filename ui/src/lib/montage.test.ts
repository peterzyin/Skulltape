import { describe, expect, it } from 'vitest';
import type { Clip } from './bindings/Clip';
import type { Montage } from './bindings/Montage';
import { blocksOf, freeName, gapAt, moved, placeAt, splitAt, totalMs, withClips } from './montage';

const clip = (id: string, durationMs: number, trim: Clip['trim'] = null) => ({ id, durationMs, trim, mix: [], effects: null }) as unknown as Clip;
const clips = [clip('a', 10_000), clip('b', 8000, { startMs: 2000, endMs: 5000 }), clip('c', 4000)];
const find = (id: string) => clips.find((c) => c.id === id);
const parts = withClips([], clips);
const blocks = blocksOf(parts, find);
const ids = (of: { id: number }[]) => of.map((p) => p.id);

describe('montage', () => {
  it('puts the kept parts one after another', () => {
    expect(blocks.map((b) => [b.at, b.ms])).toEqual([[0, 10_000], [10_000, 3000], [13_000, 4000]]);
    expect(totalMs(blocks)).toBe(17_000);
  });
  it('leaves out clips that are gone', () => {
    expect(blocksOf(parts, (id) => (id === 'b' ? undefined : find(id))).map((b) => b.at)).toEqual([0, 10_000]);
  });
  it('finds the moment of the file', () => {
    const at = (ms: number) => {
      const place = placeAt(blocks, ms)!;
      return [place.block.clip.id, place.ms];
    };
    expect(at(-5)).toEqual(['a', 0]);
    expect(at(9999)).toEqual(['a', 9999]);
    expect(at(10_000)).toEqual(['b', 2000]);
    expect(at(12_500)).toEqual(['b', 4500]);
    expect(at(99_000)).toEqual(['c', 4000]);
    expect(placeAt([], 0)).toBeNull();
  });
  it('drops at the nearest gap', () => {
    expect([0, 4999, 5001, 11_600, 16_999].map((ms) => gapAt(blocks, ms))).toEqual([0, 0, 1, 2, 3]);
  });
  it('gives each clip its own id, also the same clip twice', () => {
    const more = withClips(parts, [clips[0]], 1);
    expect(ids(more)).toEqual([1, 4, 2, 3]);
    expect(more[1].clipId).toBe('a');
  });
  it('moves a clip', () => {
    expect(ids(moved(parts, 1, 3))).toEqual([2, 3, 1]);
    expect(ids(moved(parts, 3, 0))).toEqual([3, 1, 2]);
    expect(ids(moved(parts, 1, 2))).toEqual([2, 1, 3]);
    expect(moved(parts, 2, 1)).toBe(parts);
    expect(moved(parts, 2, 2)).toBe(parts);
  });
  it('splits, but not into scraps', () => {
    const halves = splitAt(parts, blocks[1], 3000.4)!;
    expect(ids(halves)).toEqual([1, 2, 4, 3]);
    expect(halves.slice(1, 3).map((p) => p.trim)).toEqual([{ startMs: 2000, endMs: 3000 }, { startMs: 3000, endMs: 5000 }]);
    expect(totalMs(blocksOf(halves, find))).toBe(17_000);
    expect(splitAt(parts, blocks[1], 2400)).toBeNull();
    expect(splitAt(parts, blocks[1], 4600)).toBeNull();
  });
  it('finds a free name', () => {
    const named = (...names: string[]) => names.map((name) => ({ name }) as Montage);
    expect(freeName([])).toBe('Montage 1');
    expect(freeName(named('montage 1', 'Best of', 'Montage 3'))).toBe('Montage 2');
  });
});
