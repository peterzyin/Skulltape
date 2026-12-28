import { describe, expect, it } from 'vitest';
import type { Track } from './bindings/Track';
import { fit, LIMITS, readLayout } from './layout';
import { recordedTracks, shownTracks, type Sound } from './player/logic';

describe('layout', () => {
  const nothing = { list: null, panel: null, lane: null, open: false, tab: 'effects' };

  it('starts without sizes', () => {
    for (const json of [null, '', '{', 'null', '[]', '3']) expect(readLayout(json, ['effects'])).toEqual(nothing);
  });

  it('reads what was saved, and drops what is not valid', () => {
    expect(readLayout('{"list":300,"panel":null,"lane":50,"open":true,"tab":"effects"}', ['effects'])).toEqual({
      list: 300, panel: null, lane: 50, open: true, tab: 'effects',
    });
    expect(readLayout('{"list":"300","panel":9999,"lane":-5,"open":"yes","tab":"music"}', ['effects'])).toEqual({
      list: null, panel: LIMITS.panel.max, lane: LIMITS.lane.min, open: false, tab: 'effects',
    });
  });

  it('keeps sizes whole and within their limits', () => {
    expect(fit(300.4, LIMITS.list)).toBe(300);
    expect(fit(10, LIMITS.list)).toBe(LIMITS.list.min);
    expect(fit(5000, LIMITS.list)).toBe(LIMITS.list.max);
  });
});

describe('lanes', () => {
  const sound = (heard: Track[], silent: Track[] = [], missing: Track[] = []): Sound => ({
    tracks: [...heard.map((track) => ({ track, silent: false })), ...silent.map((track) => ({ track, silent: true }))],
    missing,
  });

  it('are for the tracks with something to hear, in a fixed order', () => {
    expect(shownTracks([sound(['mic', 'voice', 'game'])])).toEqual(['game', 'voice', 'mic']);
    expect(shownTracks([sound(['game', 'voice'], ['mic'])])).toEqual(['game', 'voice']);
    expect(shownTracks([sound(['game', 'mic'], ['voice'])])).toEqual(['game', 'mic']);
    expect(shownTracks([sound(['game'], ['voice', 'mic'])])).toEqual(['game']);
    expect(shownTracks([sound(['game'])])).toEqual(['game']);
  });

  it('always have one for CS2', () => {
    expect(shownTracks([sound(['voice'], ['game', 'mic'])])).toEqual(['game', 'voice']);
    expect(shownTracks([sound([], ['game', 'voice', 'mic'])])).toEqual(['game']);
    expect(shownTracks([])).toEqual(['game']);
  });

  it('stay for a track that could not be loaded', () => {
    expect(shownTracks([sound(['game'], ['voice'], ['mic'])])).toEqual(['game', 'mic']);
    expect(shownTracks([sound([], [], ['game', 'voice'])])).toEqual(['game', 'voice']);
  });

  it('of a montage are for what any of its clips has', () => {
    expect(shownTracks([sound(['game'], ['voice', 'mic']), sound(['game', 'mic'], ['voice'])])).toEqual(['game', 'mic']);
    expect(shownTracks([sound(['game'], ['voice', 'mic']), sound(['game'], ['voice'], ['mic'])])).toEqual(['game', 'mic']);
    expect(shownTracks([sound(['game'], ['voice', 'mic']), sound(['game'], ['voice', 'mic'])])).toEqual(['game']);
  });

  it('have room for what is recorded now', () => {
    expect(recordedTracks(null)).toEqual(['game', 'voice', 'mic']);
    expect(recordedTracks({ voiceApp: 'auto', recordMic: true })).toEqual(['game', 'voice', 'mic']);
    expect(recordedTracks({ voiceApp: 'none', recordMic: true })).toEqual(['game', 'mic']);
    expect(recordedTracks({ voiceApp: 'Discord.exe', recordMic: false })).toEqual(['game', 'voice']);
    expect(recordedTracks({ voiceApp: 'none', recordMic: false })).toEqual(['game']);
  });
});
