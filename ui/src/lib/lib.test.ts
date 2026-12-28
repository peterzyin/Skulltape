import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Clip } from './bindings/Clip';
import type { MatchGroup } from './bindings/MatchGroup';
import type { Settings } from './bindings/Settings';
import type { SessionStats } from './bindings/SessionStats';
import type { Status } from './bindings/Status';
import { bytes, clipLabel, clipTitle, killsTitle, length, longTime, mapTitle, plural, roundTitle, sentence, skipped, statusTitle, timecode, when } from './format';
import { keyName } from './keys';
import { ALL, between, changes, killTimes, moveEnd, neighbor, readFilter, replaceClip, visible, withoutClips } from './library';
import { Saver } from './saver';
import {
  accelerator, agentCommand, agentConfig, cs2FolderProblem, encoderName, exportsFolder, firstChoices, hotkeyProblem, LIMITS, mergeSettings, problems,
  settingsLink, shareSizes, voiceOptions,
} from './settings';
import { ICONS } from './icons';
import { killTitle, WEAPONS, weaponIcon, weaponsUsed } from './weapons';
import type { SystemCheck } from './bindings/SystemCheck';

const clip = (id: string, kills: number, more: Partial<Clip> = {}): Clip => ({
  id, matchId: 'm', name: null, map: 'de_mirage', round: 1, lateKills: 0, startedAt: 1000, durationMs: 10_000, bytes: 1,
  kills: Array.from({ length: kills }, (_, i) => ({ at: 7000 + i * 1000, weapon: 'ak47', headshot: false })),
  file: '', thumbnail: null, roundFile: null, roundStartedAt: null, roundDurationMs: null,
  favorite: false, kept: false, trim: null, mix: [], effects: null, keys: null, ...more,
});
const group = (...clips: Clip[]): MatchGroup => ({
  match: { id: 'm', map: 'de_mirage', mode: 'premier', startedAt: 0, score: [13, 9], result: 'win', stats: null },
  clips,
});

describe('format', () => {
  it('names maps like the backend', () => {
    expect(mapTitle('de_mirage')).toBe('Mirage');
    expect(mapTitle('de_dust2')).toBe('Dust II');
    expect(mapTitle('workshop/123/de_new_map')).toBe('New Map');
  });
  it('names kill counts', () => expect([0, 1, 5, 6].map(killsTitle)).toEqual(['Kept', '1K', 'Ace', '6K']));
  it('calls a clip by its name, if it has one', () => {
    const [plain, named] = [clip('a', 3), clip('a', 3, { name: 'The 1v3' })];
    expect([clipTitle(plain), clipLabel(plain)]).toEqual(['Mirage R1', 'Mirage R1 3K']);
    expect([clipTitle(named), clipLabel(named), roundTitle(named)]).toEqual(['The 1v3', 'The 1v3', 'Mirage R1']);
  });
  it('lists each weapon once', () => {
    const kill = (weapon: string) => ({ at: 0, weapon, headshot: false });
    expect(weaponsUsed([kill('famas'), kill('famas'), kill('knife_stiletto'), kill('')])).toEqual([
      { title: 'FAMAS', weapon: 'famas' },
      { title: 'Knife', weapon: 'knife_stiletto' },
    ]);
  });
  it('has an icon for every weapon, and one for all knives', () => {
    const wanted = [...Object.keys(WEAPONS), 'bayonet', 'knife_karambit', 'kill', 'kill_headshot', 'headshot'];
    expect(wanted.filter((name) => !ICONS[name])).toEqual([]);
    expect(weaponIcon('ak47')).toBe(ICONS.ak47);
    expect(weaponIcon('knife_from_next_year')).toBe(ICONS.knife);
    expect(['from_next_year', ''].map(weaponIcon)).toEqual([undefined, undefined]);
  });
  it('names a kill', () => {
    expect(killTitle({ at: 0, weapon: 'ak47', headshot: true })).toBe('AK-47, headshot');
    expect(killTitle({ at: 0, weapon: '', headshot: false })).toBe('Kill');
  });
  it('says what the recorder does', () => {
    const status: Status = {
      state: 'recording', map: 'de_mirage', round: 14, matchId: null, kills: 2, keeping: false, voiceApp: null, encoder: null, warnings: [], usedBytes: 0, freeBytes: 0,
    };
    expect(statusTitle(status)).toBe('Recording Mirage R14, 2 kills');
    expect(statusTitle({ ...status, kills: 1, keeping: true })).toBe('Recording Mirage R14, 1 kill, keeping this round');
    expect(statusTitle({ ...status, map: null })).toBe('Recording CS2');
    expect(statusTitle({ ...status, state: 'paused' })).toBe('Paused');
  });
  it('writes the share of skipped frames', () => {
    const share = (skippedFrames: number, frames = 10_000) => skipped({ skippedFrames, frames } as SessionStats);
    expect([share(0), share(3), share(240), share(0, 0)]).toEqual(['0%', '<0.1%', '2.4%', '0%']);
  });
  it('counts', () => expect([plural(1, 'kill'), plural(2, 'kill')]).toEqual(['1 kill', '2 kills']));
  it('names keys as the menus do', () => {
    const key = { ctrlKey: false, shiftKey: false };
    expect(keyName({ ...key, key: 'c', ctrlKey: true })).toBe('Ctrl+C');
    expect(keyName({ ...key, key: 'ArrowLeft', shiftKey: true })).toBe('Shift+Left');
    expect(keyName({ ...key, key: ' ' })).toBe('Space');
  });
  it('writes times', () => {
    expect(length(59_700)).toBe('1:00');
    expect([47, 60, 92].map((m) => longTime(m * 60_000))).toEqual(['47 min', '1 h 0 min', '1 h 32 min']);
    expect(timecode(61_239)).toBe('1:01.23');
    expect(timecode(-5)).toBe('0:00.00');
  });
  it('writes sizes', () => {
    expect(bytes(9.4 * 1024 ** 2)).toBe('9.4 MB');
    expect(bytes(1000 * 1024 ** 3)).toBe('1.0 TB');
  });
  it('writes days', () => {
    const at = new Date(2026, 11, 22, 19, 5).getTime();
    expect(when(at, new Date(2026, 11, 22, 23).getTime())).toBe('Today 19:05');
    expect(when(at, new Date(2026, 11, 23, 1).getTime())).toBe('Yesterday 19:05');
    expect(when(at, new Date(2026, 11, 25).getTime())).toBe('Tue 22 Dec 19:05');
  });
  it('makes a sentence of any error', () => {
    expect(sentence('the file is missing')).toBe('The file is missing.');
    expect(sentence(new Error('Full.'))).toBe('Full.');
  });
});

describe('library', () => {
  const groups = [group(clip('a', 1), clip('b', 3, { favorite: true }), clip('c', 2, { lateKills: 1 }))];
  const ids = (g: MatchGroup[]) => g.flatMap((m) => m.clips.map((c) => c.id));

  it('shows the newest round first', () => {
    expect(ids(visible(groups, { minKills: 0, favorites: false }))).toEqual(['c', 'b', 'a']);
  });
  it('counts late kills when filtering', () => {
    expect(ids(visible(groups, { minKills: 3, favorites: false }))).toEqual(['c', 'b']);
    expect(ids(visible(groups, { minKills: 0, favorites: true }))).toEqual(['b']);
    expect(visible(groups, { minKills: 5, favorites: false })).toEqual([]);
  });
  it('steps through the list', () => {
    expect(neighbor(groups, 'a', 1)?.id).toBe('b');
    expect(neighbor(groups, 'c', 1)).toBeUndefined();
    expect(neighbor(groups, 'gone', 1)?.id).toBe('a');
  });
  it('replaces one clip', () => {
    expect(replaceClip(groups, clip('a', 4))[0].clips.map((c) => c.kills.length)).toEqual([4, 3, 2]);
  });
  it('drops a clip, and a match with it when it was the last', () => {
    expect(ids(withoutClips(groups, new Set(['b'])))).toEqual(['a', 'c']);
    expect(withoutClips([group(clip('a', 1))], new Set(['a']))).toEqual([]);
  });
  it('takes all clips from one to another', () => {
    expect([between(groups, 'a', 'c'), between(groups, 'c', 'b'), between(groups, null, 'b'), between(groups, 'gone', 'b')]).toEqual([['a', 'b', 'c'], ['b', 'c'], ['b'], ['b']]);
  });
  it('reads a stored filter, and ignores what it does not know', () => {
    expect(readFilter('{"minKills":3,"favorites":true}')).toEqual({ minKills: 3, favorites: true });
    expect(readFilter('{"minKills":99}')).toEqual(ALL);
    expect([null, '', 'null', '7'].map(readFilter)).toEqual([ALL, ALL, ALL, ALL]);
  });
  it('sees what somebody else changed in a clip', () => {
    const before = clip('a', 1, { mix: [{ track: 'game', on: true, gain: 1 }] });
    expect(changes(before, { ...before, favorite: true })).toEqual({ file: false, trim: false, mix: false, effects: false });
    expect(changes(before, { ...before, trim: { startMs: 1, endMs: 2 } })).toEqual({ file: false, trim: true, mix: false, effects: false });
    expect(changes(before, { ...before, mix: [{ track: 'game', on: false, gain: 1 }] }).mix).toBe(true);
    expect(changes(before, { ...before, startedAt: 0, durationMs: 11_000 }).file).toBe(true);
  });
  it('places kills in the file', () => expect(killTimes(clip('a', 2), 1000)).toEqual([6000, 7000]));
  it('keeps the ends of a span apart and inside the file', () => {
    const span = { startMs: 2000, endMs: 5000 };
    expect(moveEnd(span, 'startMs', 4900, 9000, 500)).toEqual({ startMs: 4500, endMs: 5000 });
    expect(moveEnd(span, 'startMs', -10, 9000, 500)).toEqual({ startMs: 0, endMs: 5000 });
    expect(moveEnd(span, 'endMs', 99_000, 9000, 500)).toEqual({ startMs: 2000, endMs: 9000 });
    expect(moveEnd(span, 'endMs', 0, 9000, 500)).toEqual({ startMs: 2000, endMs: 2500 });
  });
});

describe('Saver', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it('saves once after a burst of edits', () => {
    const save = vi.fn(async () => {});
    const saver = new Saver(save);
    saver.add('a', { favorite: true });
    vi.advanceTimersByTime(300);
    saver.add('a', { trim: null });
    vi.advanceTimersByTime(300);
    expect(save).not.toHaveBeenCalled();
    vi.advanceTimersByTime(200);
    expect(save.mock.calls).toEqual([['a', { favorite: true, trim: null }]]);
  });
  it('keeps an edit visible until the backend has it', async () => {
    let done = () => {};
    const saver = new Saver(() => new Promise<void>((r) => (done = r)));
    saver.add('a', { favorite: true });
    const saved = saver.flush();
    expect(saver.apply(clip('a', 1)).favorite).toBe(true);
    saver.add('a', { favorite: false });
    expect(saver.apply(clip('a', 1)).favorite).toBe(false);
    saver.forget('a');
    done();
    await saved;
    expect(saver.apply(clip('a', 1, { favorite: false })).favorite).toBe(false);
  });
  it('keeps waiting edits visible, and forgets those of a deleted clip', () => {
    const save = vi.fn(async () => {});
    const saver = new Saver(save);
    saver.add('a', { favorite: true });
    expect(saver.apply(clip('a', 1)).favorite).toBe(true);
    saver.forget('a');
    void saver.flush();
    expect(save).not.toHaveBeenCalled();
  });
});

describe('settings', () => {
  const good: Settings = {
    onboarded: true, cs2Folder: null, voiceApp: 'auto',
    folder: 'D:\\Skulltape', limitGb: 100, keepRoundsDays: 7, minKills: 1, beforeMs: 6000, afterMs: 4000,
    recordMic: true, micDevice: 'default', recordKeys: false, width: 1920, height: 1080, fps: 60, bitrateKbps: 30_000,
    maxBitrateKbps: 50_000, encoder: 'auto', stretch: false, keepHotkey: 'Ctrl+Shift+F9', hotkeyNote: true, exportFolder: null, shareLimitMb: 10,
    startWithWindows: false, checkUpdates: true, notify: true, agentControl: false,
    theme: 'Graphite', customTheme: { background: '#1b1a26', accent: '#e0558f' }, newClipKeys: null,
  };
  it('accepts the defaults', () => expect(problems(good)).toEqual({}));
  it('accepts no storage limit', () => expect(problems({ ...good, limitGb: null })).toEqual({}));
  it('explains what is wrong', () => {
    expect(problems({ ...good, folder: 'clips' }).folder).toMatch(/full path/);
    expect(problems({ ...good, limitGb: NaN }).limitGb).toBe('Choose between 1 and 100,000 GB.');
    expect(problems({ ...good, exportFolder: 'x' }).exportFolder).toMatch(/full path/);
    expect(problems({ ...good, beforeMs: 61_000 }).beforeMs).toBe('Choose between 0 and 60 seconds.');
    expect(problems({ ...good, maxBitrateKbps: 20_000 }).maxBitrateKbps).toMatch(/lower than the average/);
  });
  it('has limits in the shown unit', () => {
    expect(problems({ ...good, beforeMs: LIMITS.beforeMs.max * 1000, keepRoundsDays: LIMITS.keepRoundsDays.max })).toEqual({});
    expect(problems({ ...good, keepRoundsDays: LIMITS.keepRoundsDays.max + 1 }).keepRoundsDays).toBe('Choose between 0 and 365 days.');
  });
  it('knows the CS2 folder', () => {
    expect(cs2FolderProblem('D:\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\csgo')).toBeNull();
    expect(cs2FolderProblem('D:\\Steam')).toMatch(/game\\csgo/);
    expect(cs2FolderProblem('D:\\games\\notcsgo')).not.toBeNull();
  });
  it('offers voice apps, and keeps an unknown one', () => {
    const apps = [
      { exe: 'TeamSpeak.exe', name: 'TeamSpeak', running: false },
      { exe: 'mumble.exe', name: 'Mumble', running: true },
    ];
    expect(voiceOptions(apps, 'auto').map((o) => o.label)).toEqual(['Automatic (Mumble)', 'None', 'TeamSpeak (not running)', 'Mumble']);
    expect(voiceOptions([], 'auto')[0].label).toBe('Automatic');
    expect(voiceOptions(apps, 'Other-App.exe').at(-1)).toEqual({ value: 'Other-App.exe', label: 'Other-App' });
    expect(voiceOptions(apps, 'Mumble.EXE').map((o) => o.value)).toEqual(['auto', 'none', 'TeamSpeak.exe', 'Mumble.EXE']);
  });
  it('offers sizes, with one set by hand', () => {
    expect(shareSizes(10)).toEqual([10, 25, 50, 100]);
    expect(shareSizes(8)).toEqual([8, 10, 25, 50, 100]);
  });
  it('knows where exports go', () => {
    expect(exportsFolder(good)).toBe('D:\\Skulltape\\exports');
    expect(exportsFolder({ ...good, folder: 'D:\\' })).toBe('D:\\exports');
    expect(exportsFolder({ ...good, exportFolder: 'E:\\x' })).toBe('E:\\x');
  });
  it('takes in what was saved elsewhere, but keeps what is being edited', () => {
    const draft = { ...good, minKills: 3 };
    expect(mergeSettings(draft, good, { ...good, minKills: 2, shareLimitMb: 50 })).toEqual({ ...good, minKills: 3, shareLimitMb: 50 });
  });
  it('writes what connects an agent', () => {
    const cli = 'C:\\Program Files\\Skulltape\\skulltape-cli.exe';
    expect(agentCommand(cli)).toBe(`claude mcp add --scope user skulltape -- "${cli}" mcp`);
    expect(JSON.parse(agentConfig(cli))).toEqual({ mcpServers: { skulltape: { command: cli, args: ['mcp'] } } });
  });
  it('names encoders', () => {
    expect(['obs_nvenc_h264_tex', 'h264_texture_amf', 'obs_qsv11_v2', 'obs_x264', 'new'].map(encoderName)).toEqual(['NVIDIA', 'AMD', 'Intel', 'Processor', 'new']);
  });

  const system: SystemCheck = {
    cs2Folder: 'x', cs2Running: false, encoders: ['nvenc'], voiceApps: [],
    mics: [{ id: 'a', name: 'A' }], drives: [{ folder: 'E:\\Skulltape', freeBytes: 1 }],
  };
  it('fills in what fits this PC at the first setup', () => {
    const first = { ...good, onboarded: false };
    expect(firstChoices(first, system).folder).toBe('E:\\Skulltape');
    expect(firstChoices(first, { ...system, mics: [] }).recordMic).toBe(false);
    expect(firstChoices(first, { ...system, drives: [] })).toEqual(first);
  });
  it('leaves earlier choices alone when setup runs again', () => {
    expect(firstChoices(good, { ...system, mics: [] })).toEqual(good);
  });
  it('reads a hotkey', () => {
    const key = { code: 'F9', ctrlKey: true, altKey: false, shiftKey: true, metaKey: false };
    expect(accelerator(key)).toBe('Ctrl+Shift+F9');
    expect(accelerator({ ...key, code: 'KeyK', shiftKey: false })).toBe('Ctrl+K');
    expect(accelerator({ ...key, code: 'ShiftLeft' })).toBeNull();
    expect(hotkeyProblem('Shift+K')).not.toBeNull();
    expect(hotkeyProblem('F9')).toBeNull();
    expect(hotkeyProblem('Alt+K')).toBeNull();
  });
});

describe('settingsLink', () => {
  it('makes a link of the word, and knows the page', () =>
    expect(settingsLink({ code: 'mic-missing', message: 'Connect it, or choose another one in Settings.' })).toEqual({
      before: 'Connect it, or choose another one in ', after: '.', section: 'Audio',
    }));
  it('leaves a warning alone that settings cannot fix', () =>
    expect(settingsLink({ code: 'x264', message: 'Update your graphics driver.' })).toBeNull());
  it('shows the status for a code it does not know', () => expect(settingsLink({ code: 'new', message: 'See Settings.' })?.section).toBe('Status'));
});
