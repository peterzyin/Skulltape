import { describe, expect, it } from 'vitest';
import { follow } from './drag';

const percent = { min: 0, max: 200, step: 1, unit: '%' };
const seconds = { min: 0, max: 60, step: 0.5, perPixel: 0.1, unit: 's' };

describe('dragging a number', () => {
  it('waits until the mouse has moved 3 px', () => {
    const move = follow(100, percent);
    expect([move(1, 0, false), move(1, 1, false), move(-1, 0, false), move(2, 0, false)]).toEqual([null, null, null, 103]);
  });
  it('raises to the right and up, lowers to the left and down', () => {
    const first = (dx: number, dy: number) => follow(100, percent)(dx, dy, false);
    expect([first(10, 0), first(-10, 0), first(0, -10), first(0, 10)]).toEqual([110, 90, 110, 90]);
  });
  it('keeps to the direction it began with', () => {
    const down = follow(100, percent);
    expect([down(2, 5, false), down(50, 0, false), down(0, 5, false)]).toEqual([95, 95, 90]);
    const right = follow(100, percent);
    expect([right(5, 2, false), right(0, 50, false)]).toEqual([105, 105]);
  });
  it('stops at the limits and turns back at once', () => {
    const move = follow(190, percent);
    expect([move(500, 0, false), move(-10, 0, false), move(-900, 0, false), move(5, 0, false)]).toEqual([200, 190, 0, 5]);
  });
  it('is finer with Shift', () => {
    const move = follow(100, percent);
    expect([move(5, 0, true), move(10, 0, true), move(10, 0, false)]).toEqual([100.5, 101.5, 112]);
  });
  it('adds up small movements at its own pace', () => {
    const move = follow(5, seconds);
    expect([move(3, 0, false), move(2, 0, false), move(4, 0, false), move(1, 0, false)]).toEqual([5.5, 5.5, 6, 6]);
  });
  it('starts at the lowest value where there is none', () => {
    expect(follow(NaN, { ...percent, min: 1 })(10, 0, false)).toBe(11);
    expect(follow(500, percent)(-10, 0, false)).toBe(190);
  });
});
