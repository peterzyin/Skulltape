import { describe, expect, it } from 'vitest';
import { beforeKill, columns, correction, isSilent, nextKill, peaks, playFrom, previousKill, reachesEnd, spread, waveHeight } from './logic';

describe('correction', () => {
  it('leaves noise alone', () => {
    expect(correction(3)).toEqual({ restart: false, videoRate: 1 });
    expect(correction(-3)).toEqual({ restart: false, videoRate: 1 });
  });
  it('lets the video catch up, or wait', () => {
    expect(correction(10).videoRate).toBeCloseTo(1.01);
    expect(correction(-10).videoRate).toBeCloseTo(0.99);
  });
  it('never changes the speed by more than 2 %', () => {
    expect(correction(39).videoRate).toBeCloseTo(1.02);
    expect(correction(-39).videoRate).toBeCloseTo(0.98);
  });
  it('starts again when far off', () => {
    expect(correction(41).restart).toBe(true);
    expect(correction(-500).restart).toBe(true);
  });
  it('converges without overshooting', () => {
    let drift = 38;
    for (let ms = 0; ms < 5000; ms += 20) drift -= (correction(drift).videoRate - 1) * 20;
    expect(Math.abs(drift)).toBeLessThan(5);
  });
});

describe('range', () => {
  const range = { startMs: 2000, endMs: 8000 };
  it('plays from the playhead', () => {
    expect(playFrom(5000, range, 10_000)).toBe(5000);
    expect(playFrom(500, range, 10_000)).toBe(500);
  });
  it('starts over at the end of the range and of the file', () => {
    expect(playFrom(8000, range, 10_000)).toBe(2000);
    expect(playFrom(9990, range, 10_000)).toBe(2000);
  });
  it('stops when it runs into the end, not when started behind it', () => {
    expect(reachesEnd(7990, 8010, range, 10_000)).toBe(true);
    expect(reachesEnd(9000, 9020, range, 10_000)).toBe(false);
  });
  it('leaves the end of the file to the video', () => {
    expect(reachesEnd(9990, 10_000, { startMs: 0, endMs: 10_000 }, 10_000)).toBe(false);
  });
});

describe('jumping between kills', () => {
  const kills = [6000, 9000, 9400];
  it('lands a second before the kill', () => {
    expect(nextKill(0, kills)).toBe(5000);
    expect(nextKill(5000, kills)).toBe(8000);
    expect(previousKill(12_000, kills)).toBe(8400);
  });
  it('goes back again when pressed twice while playing', () => {
    expect(previousKill(8300, kills)).toBe(5000);
    expect(previousKill(5300, kills)).toBeNull();
  });
  it('has nowhere to go past the last one', () => {
    expect(nextKill(8400, kills)).toBeNull();
    expect(nextKill(0, [])).toBeNull();
  });
  it('never goes before the start', () => expect([nextKill(-1000, [400]), beforeKill(400)]).toEqual([0, 0]));
  it('lands in the same place from a marker as from the keys', () => expect(kills.map(beforeKill)).toEqual([5000, 8000, 8400]));
});

describe('peaks', () => {
  it('finds the loudest sample of either channel in each part', () => {
    const left = new Float32Array(16);
    const right = new Float32Array(16);
    left[4] = -0.5;
    right[12] = 0.25;
    expect([...peaks([left, right], 2)]).toEqual([0.5, 0.25]);
  });
  it('knows silence', () => {
    expect(isSilent(peaks([new Float32Array(64)], 4))).toBe(true);
    expect(isSilent(new Float32Array([0, 0.01]))).toBe(false);
  });
});

describe('waveform', () => {
  it('measures against the loudest moment of the track', () => {
    expect(waveHeight(0.8, 0.8, 1)).toBeCloseTo(0.7);
    expect(waveHeight(0.02, 0.02, 1)).toBeCloseTo(0.7);
    expect(waveHeight(0.2, 0.8, 1)).toBeCloseTo(0.35);
  });
  it('follows the volume, up to the full lane', () => {
    expect(waveHeight(0.2, 0.8, 0.5)).toBeCloseTo(0.175);
    expect(waveHeight(0.8, 0.8, 2)).toBe(1);
    expect(waveHeight(0.8, 0.8, 0)).toBe(0);
  });
  it('does not blow up noise', () => {
    expect(waveHeight(0.001, 0.001, 1)).toBeLessThan(0.45);
    expect(waveHeight(0, 0, 1)).toBe(0);
  });
  it('fits the peaks into the columns, without losing a loud one', () => {
    const some = new Float32Array([0, 0.5, 0.25, 0]);
    expect([...columns(some, 2)]).toEqual([0.5, 0.25]);
    expect([...columns(some, 8)]).toEqual([0, 0, 0.5, 0.5, 0.25, 0.25, 0, 0]);
    expect(Math.max(...columns(some, 3))).toBe(0.5);
  });
});

describe('spread', () => {
  it('leaves markers alone that have room', () => expect(spread([10, 40, 90], 18, 100)).toEqual([10, 40, 90]));
  it('moves close ones apart around their middle', () => {
    expect(spread([50, 52], 18, 100)).toEqual([42, 60]);
    expect(spread([50, 50, 50], 18, 200)).toEqual([32, 50, 68]);
  });
  it('makes room for a pushed neighbor too', () => {
    const at = spread([50, 52, 62], 18, 200);
    expect(at[1] - at[0]).toBeCloseTo(18);
    expect(at[2] - at[1]).toBeCloseTo(18);
  });
  it('stays inside', () => {
    expect(spread([0, 1], 18, 100)).toEqual([0, 18]);
    expect(spread([99, 100], 18, 100)).toEqual([82, 100]);
    expect(spread([], 18, 100)).toEqual([]);
  });
});
