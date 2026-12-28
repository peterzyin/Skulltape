// Stands in for the Tauri backend in a plain browser, never part of a build. URL parameters show
// the states that are hard to reach:
//   ?library=empty|300|fails   ?state=waiting|starting|recording|paused|failed   ?warn
//   ?clip=missing|broken|no-sound|silent|no-voice|no-mic|mixed   ?source=none   ?export=fails   ?settings=fails   ?slow
//   ?setup   ?cs2=missing|running   ?mic=none   ?gpu=none   ?voice=none   ?sessions=none
//   ?effects=<preset name>|none   ?keys=none|off|<preset name>   ?newkeys   ?motion=fails|slow|game   ?presets=many
//   ?update   ?update=fails|refused|exporting|0.4   ?check=found|fails
//   ?montages=<number>   ?kills=none   ?notifications=blocked   ?agent   ?limit=100   ?unsaved   ?theme=<name>|Custom   ?background   ?accent   ?open=<clip id>
//   ?names=<name>|<name>, for the first clips of the list   ?live, the first match is being played
//   ?window=note&note=<round>|none
// `mock` in the console plays what comes from outside: mock.agent(id, { trim }), mock.show(id).
import type { Backend, PresetKind } from './api';
import type { Clip } from './bindings/Clip';
import type { ClipPatch } from './bindings/ClipPatch';
import type { Effects } from './bindings/Effects';
import type { ExportRequest } from './bindings/ExportRequest';
import type { KeyAction } from './bindings/KeyAction';
import type { KeyLog } from './bindings/KeyLog';
import type { MatchGroup } from './bindings/MatchGroup';
import type { MatchResult } from './bindings/MatchResult';
import type { MatchStats } from './bindings/MatchStats';
import type { Montage } from './bindings/Montage';
import type { MontageExport } from './bindings/MontageExport';
import type { MotionEnd } from './bindings/MotionEnd';
import type { MotionPart } from './bindings/MotionPart';
import type { Playback } from './bindings/Playback';
import type { Preset } from './bindings/Preset';
import type { RecordingState } from './bindings/RecordingState';
import type { SessionStats } from './bindings/SessionStats';
import type { Settings } from './bindings/Settings';
import type { Span } from './bindings/Span';
import type { Status } from './bindings/Status';
import type { SystemCheck } from './bindings/SystemCheck';
import type { Track } from './bindings/Track';
import type { UpdateOffer } from './bindings/UpdateOffer';
import { named, sameName } from './effects/presets';
import { DEFAULTS } from './effects/table';
import { withoutClips } from './library';

const params = new URLSearchParams(location.search);
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const HOUR = 3_600_000;

const handlers = new Map<string, ((payload: unknown) => void)[]>();
const emit = (event: string, payload?: unknown) => handlers.get(event)?.forEach((h) => h(structuredClone(payload)));

/** Copies of the real clips as further matches, because one match says little about the list. */
function moreMatches(real: MatchGroup, clipCount: number): MatchGroup[] {
  const matches: [string, [number, number] | null, MatchResult, string, MatchStats | null][] = [
    ['workshop/3070244462/de_a_very_long_community_map_name', null, 'unfinished', 'casual', null],
    ['de_nuke', [13, 9], 'win', 'premier', { kills: 21, deaths: 14, assists: 1, mvps: 1 }],
    ['de_ancient', [12, 12], 'tie', 'competitive', { kills: 17, deaths: 18, assists: 6, mvps: 0 }],
    ['de_overpass', [8, 13], 'loss', 'premier', { kills: 104, deaths: 117, assists: 38, mvps: 24 }],
  ];
  const groups: MatchGroup[] = [];
  for (let n = 0, made = 0; made < clipCount; n++) {
    const [map, score, result, mode, stats] = matches[n % matches.length];
    const id = `demo_${n}`;
    const shift = -(n + 3) * 25 * HOUR;
    const clips = real.clips.slice(0, clipCount - made).map((c, i): Clip => {
      const kills = c.kills.slice(0, ((n + i) % 5) + 1).map((k) => ({ ...k, at: k.at + shift }));
      return {
        ...c, id: `${id}_r${i}`, matchId: id, map, round: 2 + i * 4, kills, mix: c.mix.map((m) => ({ ...m })),
        lateKills: kills.length === 2 ? 1 : 0, startedAt: c.startedAt + shift, roundStartedAt: c.roundStartedAt! + shift,
        roundFile: n < 2 ? c.roundFile : null, favorite: (n + i) % 4 === 1,
      };
    });
    made += clips.length;
    groups.push({ match: { id, map, mode, startedAt: real.match.startedAt + shift, score, result, stats }, clips });
  }
  return groups;
}

async function demoLibrary(): Promise<MatchGroup[]> {
  const kind = params.get('library');
  if (kind === 'empty') return [];
  const answer = await fetch('/media/library.json');
  if (!answer.ok) throw new Error('There is no demo library. Run `npm run demo` in the folder ui');
  const real: MatchGroup[] = await answer.json();
  const wanted = params.get('keys');
  const keys = wanted === 'none' || wanted === 'off' ? null : named(await presets.keys, wanted ?? 'Clean')?.effects.keys;
  const plain = named(await presets.effects, params.get('effects') ?? '')?.effects ?? null;
  const effects = keys ? { ...(plain ?? DEFAULTS), keys } : plain;
  for (const clip of real.flatMap((g) => g.clips)) {
    // The library was made before clips had these.
    clip.keys = params.get('keys') === 'none' ? null : clip.file.replace(/mp4$/, 'keys');
    clip.effects = effects;
    clip.name ??= null;
    if (params.get('kills') === 'none') clip.kills = [];
  }
  const all = [...real, ...moreMatches(real[0], Number(kind) || 4)];
  if (params.has('live')) {
    Object.assign(all[0].match, { score: [12, 7], result: 'unfinished' });
    setStatus({ matchId: all[0].match.id });
  }
  // Within a match, the newest is the last one.
  const newest = all.flatMap((g) => g.clips.toReversed());
  params.get('names')?.split('|').forEach((name, i) => (newest[i].name = name || null));
  return all;
}

type Look = { [Section in keyof Effects]?: Partial<Effects[Section]> };

/** What a preset file leaves out is the default. */
const complete = (look: Look) =>
  Object.fromEntries(Object.entries(DEFAULTS).map(([key, values]) => [key, { ...values, ...look[key as keyof Effects] }])) as Effects;

/** Those that come with Skulltape, and some made-up ones of the user. */
async function allPresets(kind: PresetKind): Promise<Preset[]> {
  const files: { name: string; effects: Look }[] = (await (await fetch('/media/presets.json')).json())[kind];
  const many = Array.from({ length: params.get('presets') === 'many' ? 30 : 0 }, (_, i) => i + 1);
  const ownKeys: { name: string; effects: Look }[] = [
    { name: 'KZ keys', effects: { keys: { on: true, slant: 8, corners: 0, pressedFill: '#6be36b', x: 14, y: 78, hidden: ['use', 'reload', 'fire', 'altFire'] } } },
    ...many.map((n) => ({ name: `Try ${n}`, effects: { keys: { on: true, corners: n, pressedFill: '#ff7ac2' } } })),
  ];
  const own: { name: string; effects: Look }[] = kind === 'keys' ? ownKeys : [
    { name: 'Friday montage', effects: { zoom: { on: true, amount: 22 }, flash: { on: true, color: '#ffd9a0' }, vignette: { on: true } } },
    { name: 'Night, warm and slow', effects: { slow: { on: true }, color: { on: true, temperature: 28, exposure: 0.25 }, glow: { on: true } } },
    { name: 'The one with a really long name for 2027', effects: { split: { on: true, always: true }, sharpen: { on: true } } },
    ...many.map((n) => ({ name: `Try ${n}`, effects: { zoom: { on: true, amount: n + 24 } } })),
  ];
  return [...files.map((p) => ({ ...p, builtIn: true })), ...own.map((p) => ({ ...p, builtIn: false }))].map((p) => ({
    ...p,
    effects: complete(p.effects),
  }));
}
const presets = { effects: allPresets('effects'), keys: allPresets('keys') };

/** Runs, stops with the opposite key, and shoots at the kills. */
function madeUpKeys(clip: Clip): KeyLog {
  const labels: Record<KeyAction, string> = {
    forward: 'W', back: 'S', left: 'A', right: 'D', jump: 'Space', duck: 'Ctrl', walk: 'Shift', use: 'E', reload: 'R', fire: 'Mouse 1', altFire: 'Mouse 2',
  };
  const events: KeyLog['events'] = [];
  const press = (action: KeyAction, at: number, ms: number) =>
    events.push({ at: Math.round(at), action, down: true }, { at: Math.round(at + ms), action, down: false });
  const start = clip.roundStartedAt ?? clip.startedAt;
  const end = start + (clip.roundDurationMs ?? clip.durationMs);
  const fights = clip.kills.map((k) => k.at);
  for (let at = start + 300, n = 0; at < end; at += 1300, n++) {
    if (fights.some((k) => Math.abs(k - at - 650) < 1000)) continue;
    const [to, against] = (n % 2 ? ['left', 'right'] : ['right', 'left']) as KeyAction[];
    press('forward', at, 620);
    press(to, at + 140, 560);
    press(against, at + 710, 85);
    if (n % 3 === 1) press('jump', at + 420, 60);
    if (n % 4 === 2) press('walk', at + 820, 380);
    if (n % 5 === 3) press('reload', at + 900, 70);
  }
  for (const [i, k] of fights.entries()) {
    press('duck', k - 420, 700);
    press(i % 2 ? 'left' : 'right', k - 760, 300);
    press(i % 2 ? 'right' : 'left', k - 450, 80);
    for (const shot of [-190, -90, 10]) press('fire', k + shot, 45);
    if (i % 3 === 0) press('altFire', k - 700, 120);
  }
  events.sort((a, b) => a.at - b.at);
  return { labels: Object.entries(labels).map(([action, label]) => ({ action: action as KeyAction, label })), events };
}

let library: Promise<MatchGroup[]> | undefined;
const groups = () => (library ??= demoLibrary());

async function find(id: string): Promise<Clip> {
  const clip = (await groups()).flatMap((g) => g.clips).find((c) => c.id === id);
  if (!clip) throw 'this clip no longer exists';
  return clip;
}

/** Tracks without a sound. With `mixed`, they differ from clip to clip. */
const SILENT: Record<string, (track: Track, clip: Clip) => boolean> = {
  silent: (track) => track !== 'game',
  'no-voice': (track) => track === 'voice',
  'no-mic': (track) => track === 'mic',
  mixed: (track, { round }) => (track === 'voice' && round % 2 === 0) || (track === 'mic' && round % 4 < 2),
};

/** The dev server makes the tracks when they are asked for, see dev/media.ts. */
function playback(clip: Clip, whole: boolean): Playback {
  const kind = params.get('clip') ?? '';
  const file = whole ? clip.roundFile! : clip.file;
  const tracks: Track[] = ['game', 'voice', 'mic'];
  return {
    video: kind === 'broken' ? 'mock/none.mp4' : file,
    durationMs: whole ? clip.roundDurationMs! : clip.durationMs,
    startedAt: whole ? clip.roundStartedAt! : clip.startedAt,
    tracks: tracks.map((track) => ({
      track,
      file: SILENT[kind]?.(track, clip) ? 'mock/silence.wav' : kind === 'no-sound' && track === 'mic' ? 'mock/none.wav' : `mock/tracks/${file.replace(/\.mp4$/, '')}/${track}.wav`,
    })),
  };
}

/** `?montages=2` starts with that many, each of a few clips. */
let montages: Promise<Montage[]> | undefined;
const allMontages = () =>
  (montages ??= groups().then((all) => {
    const clips = all.flatMap((g) => g.clips);
    return Array.from({ length: Number(params.get('montages')) || 0 }, (_, n) => ({
      id: `montage_${n}`, name: n ? `Montage ${n}` : 'Best of December', createdAt: Date.now() - n * HOUR,
      parts: clips.slice(n, n + 4 + n).map((c, i) => ({ id: i + 1, clipId: c.id, trim: c.trim, mix: c.mix, effects: c.effects })),
    }));
  }));

async function saveMontage({ montage }: Args): Promise<Montage> {
  if (params.get('montage') === 'fails') throw 'the disk is full. Free some space on D: and try again';
  const all = await allMontages();
  const saved = montage.id ? montage : { ...montage, id: `montage_${Date.now()}`, createdAt: Date.now() };
  montages = Promise.resolve(montage.id ? all.map((m) => (m.id === saved.id ? saved : m)) : [saved, ...all]);
  return saved;
}

async function exportMontage({ montage, limitMb }: MontageExport) {
  cancelled.delete(montage.id);
  for (let i = 1; i <= 40; i++) {
    await wait(100);
    if (cancelled.has(montage.id)) throw 'cancelled';
    if (params.get('export') === 'fails' && i === 8) throw 'the disk is full. Free some space on D: and try again';
    emit('export-progress', { clipId: montage.id, done: i / 40 });
  }
  return { file: `D:\\Skulltape\\exports\\${montage.name}.mp4`, bytes: Math.round((limitMb ? limitMb * 0.94 : 240) * 2 ** 20) };
}

// An update is never offered while CS2 runs.
const state = (params.get('state') ?? (params.has('update') ? 'waiting' : 'recording')) as RecordingState;
const WARNINGS = {
  failed: { code: 'no-picture', message: 'CS2 is not being recorded. Set it to Fullscreen Windowed.' },
  warn: { code: 'x264', message: 'Recording runs on the processor and may lower your FPS. Update your graphics driver.' },
  hotkey: { code: 'hotkey', message: 'Ctrl+Shift+F9 is used by another program. Choose another hotkey in Settings.' },
  mic: { code: 'mic-missing', message: 'Your microphone is not being recorded. Connect it, or choose another one in Settings.' },
};
const playing = state === 'recording' || state === 'paused';
let status: Status = {
  state,
  map: playing ? 'de_mirage' : null,
  round: playing ? 14 : null,
  matchId: null,
  kills: playing ? 2 : 0,
  keeping: false,
  voiceApp: params.get('voice') === 'none' ? null : 'Mumble',
  encoder: playing ? 'h264_texture_amf' : null,
  warnings: [...(state === 'failed' ? [WARNINGS.failed] : []), ...(params.has('warn') ? [WARNINGS.warn, WARNINGS.mic, WARNINGS.hotkey] : [])],
  usedBytes: params.get('library') === 'empty' ? 0 : 61.8 * 2 ** 30,
  freeBytes: 1.42 * 2 ** 40,
};

function setStatus(change: Partial<Status>) {
  status = { ...status, ...change };
  emit('status', status);
}

// A match goes on: a kill now and then, then the next round.
setInterval(() => {
  if (status.state !== 'recording' || document.hidden) return;
  if (status.kills < 4) setStatus({ kills: status.kills + 1 });
  else setStatus({ kills: 0, round: status.round! + 1, usedBytes: status.usedBytes + 9e7 });
}, 15_000);

let settings: Settings = {
  onboarded: !params.has('setup'), cs2Folder: null, voiceApp: params.get('source') === 'none' ? 'none' : 'auto',
  folder: 'D:\\Skulltape', limitGb: Number(params.get('limit')) || null, keepRoundsDays: 7, minKills: 1, beforeMs: 6000, afterMs: 4000,
  recordMic: params.get('source') !== 'none', micDevice: 'default', recordKeys: params.get('keys') !== 'none', width: 1920, height: 1080, fps: 60, bitrateKbps: 30_000,
  maxBitrateKbps: 50_000, encoder: 'auto', stretch: false, keepHotkey: 'Ctrl+Shift+F9', hotkeyNote: true, exportFolder: null,
  shareLimitMb: 10, startWithWindows: true, checkUpdates: true, notify: true, agentControl: params.has('agent'),
  theme: params.get('theme') ?? 'Graphite', customTheme: { background: params.get('background') ?? '#1b1a26', accent: params.get('accent') ?? '#e0558f' },
  newClipKeys: params.has('newkeys') ? DEFAULTS.keys : null,
};

// The settings window is another page: it shares the settings, and both hear of a change.
const channel = new BroadcastChannel('mock-settings');
if (window.opener) settings = JSON.parse(localStorage.getItem('mock-settings') ?? 'null') ?? settings;
else localStorage.removeItem('mock-settings');
channel.onmessage = ({ data }) => emit('settings-changed', (settings = data));

const system: SystemCheck = {
  cs2Folder: params.get('cs2') === 'missing' ? null : 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\csgo',
  cs2Running: params.get('cs2') === 'running',
  encoders: params.get('gpu') === 'none' ? ['x264'] : ['amf', 'x264'],
  voiceApps: [
    { exe: 'TeamSpeak.exe', name: 'TeamSpeak', running: false },
    { exe: 'mumble.exe', name: 'Mumble', running: params.get('voice') !== 'none' },
  ],
  mics:
    params.get('mic') === 'none'
      ? []
      : [
          { id: '{0.0.1.00000000}.{a1}', name: 'Headset Microphone (Some Wireless Headset With a Long Name)' },
          { id: '{0.0.1.00000000}.{b2}', name: 'Microphone (USB Audio Device)' },
        ],
  drives: [
    { folder: 'D:\\Skulltape', freeBytes: 1.42 * 2 ** 40 },
    { folder: 'C:\\Users\\Me\\Videos\\Skulltape', freeBytes: 46.3 * 2 ** 30 },
  ],
};

const session = (daysAgo: number, minutes: number, more: Partial<SessionStats> = {}): SessionStats => ({
  startedAt: Date.now() - daysAgo * 24 * HOUR, durationMs: minutes * 60_000, encoder: 'h264_texture_amf', frames: minutes * 3600,
  lateFrames: 0, skippedFrames: 0, rounds: 22, clips: 14, slowestClipMs: 3100, warnings: [], failed: false, ...more,
});
const sessions =
  params.get('sessions') === 'none'
    ? []
    : [
        session(0.1, 47),
        session(1, 92, { clips: 27, skippedFrames: 41 }),
        session(2.2, 12, { clips: 3, failed: true }),
        session(4, 38, { encoder: 'obs_x264', clips: 9, skippedFrames: 3300 }),
      ];

let requested = params.get('open');

const cancelled = new Set<string>();

async function exportClip({ clipId, limitMb, trim }: ExportRequest) {
  const clip = await find(clipId);
  cancelled.delete(clipId);
  const steps = limitMb ? 60 : 12;
  for (let i = 1; i <= steps; i++) {
    await wait(100);
    if (cancelled.has(clipId)) throw 'cancelled';
    if (params.get('export') === 'fails' && i === 8) throw 'the disk is full. Free some space on D: and try again';
    emit('export-progress', { clipId, done: i / steps });
  }
  const part = trim ? (trim.endMs - trim.startMs) / clip.durationMs : 1;
  return { file: clip.file, bytes: Math.round(limitMb ? limitMb * 0.94 * 2 ** 20 : clip.bytes * part) };
}

let update: UpdateOffer | null =
  params.has('update') && state === 'waiting' ? { version: '0.3.0', progress: null, exporting: params.get('update') === 'exporting' } : null;

/** `?update=0.4` stays at that much of the download. */
async function installUpdate() {
  const stop = Number(params.get('update')) || 1;
  const show = (progress: number | null) => emit('update', (update = { ...update!, progress }));
  for (let done = 0; done <= stop; done += 0.01) {
    show(done);
    await wait(50);
    if (params.get('update') === 'fails' && done > 0.4) {
      show(null);
      throw 'The update could not be downloaded. Check your connection and try again.';
    }
  }
  if (stop === 1) console.info('Skulltape would start again');
}

const PART_MS = 1000;
const drawn = new Set<string>();
let blurring = 0;

/** The dev server makes the files, see dev/media.ts. Slow motion has no parts here. */
async function motionParts({ id, effects }: Args): Promise<MotionPart[]> {
  const { durationMs, file } = await find(id);
  if (!effects.blur.on) return [];
  const frames = Math.round((durationMs * 60) / 1000);
  return Array.from({ length: Math.ceil(durationMs / PART_MS) }, (_, n) => {
    const first = n * 60;
    const times = Array.from({ length: Math.min(60, frames - first) }, (_, i) => ((first + i) * 1000) / 60);
    const name = `mock/motion/${file.replace(/\.mp4$/, '')}/${n}-${times.length}-${Math.round(effects.blur.amount)}.h264`;
    return { startMs: n * PART_MS, endMs: Math.min(durationMs, (n + 1) * PART_MS), times, file: name, ready: drawn.has(name) };
  }).filter((p) => p.times.length);
}

async function renderMotion(args: Args): Promise<MotionEnd> {
  const mine = ++blurring;
  const kind = params.get('motion');
  if (kind === 'game') return 'game';
  const parts = await motionParts(args);
  for (const p of parts.slice(parts.findIndex((p) => p.file === args.from))) {
    if (p.ready || (args.trim && p.startMs >= args.trim.endMs)) break;
    await wait(kind === 'slow' ? 3000 : 400);
    if (mine !== blurring) throw 'cancelled';
    if (kind === 'fails') throw 'the disk is full. Free some space on C: and try again';
    drawn.add(p.file);
    emit('motion-part', p.file);
  }
  return 'done';
}

type Args = {
  trim: Span | null; from: string; effects: Effects; id: string; patch: ClipPatch; want: Span; request: ExportRequest & MontageExport; montage: Montage; settings: Settings; paused: boolean; path: string; name: string; kind: PresetKind;
};

const commands: Record<string, (args: Args) => unknown> = {
  get_status: () => status,
  list_library: () => {
    if (params.get('library') === 'fails') throw 'the folder D:\\Skulltape cannot be read. Is the disk connected?';
    return groups();
  },
  open_clip: async ({ id }) => {
    const clip = await find(id);
    if (params.get('clip') === 'missing') throw 'the file D:\\Skulltape\\clips\\2026-12-22_19-05-42_dust2\\Dust II R5 4K.mp4 is missing';
    return playback(clip, false);
  },
  open_round: async ({ id }) => playback(await find(id), true),
  patch_clip: async ({ id, patch }) => Object.assign(await find(id), patch),
  recut_clip: async ({ id, want }) => {
    const clip = await find(id);
    await wait(900);
    // The media stays as it is; only the numbers follow.
    return Object.assign(clip, { startedAt: clip.roundStartedAt! + want.startMs, durationMs: want.endMs - want.startMs, trim: null });
  },
  delete_clip: async ({ id }) => {
    await find(id);
    library = Promise.resolve(withoutClips(await groups(), new Set([id])));
    emit('library-changed');
  },
  export_clip: ({ request }) => exportClip(request),
  list_montages: allMontages,
  save_montage: saveMontage,
  delete_montage: async ({ id }) => void (montages = Promise.resolve((await allMontages()).filter((m) => m.id !== id))),
  export_montage: ({ request }) => exportMontage(request),
  cancel_export: ({ id }) => void cancelled.add(id),
  motion_parts: motionParts,
  render_motion: renderMotion,
  stop_motion: () => void blurring++,
  clip_keys: async ({ id }) => {
    const clip = await find(id);
    return clip.keys && madeUpKeys(clip);
  },
  list_presets: ({ kind }) => presets[kind],
  save_preset: async ({ kind, name, effects }) => {
    const all = await presets[kind];
    if (all.some((p) => p.builtIn && sameName(p.name, name))) throw `${name} comes with Skulltape. Choose another name`;
    const others = all.filter((p) => !sameName(p.name, name));
    const saved = { name, builtIn: false, effects: kind === 'keys' ? { ...DEFAULTS, keys: effects.keys } : { ...effects, keys: DEFAULTS.keys } };
    presets[kind] = Promise.resolve([...others, saved].sort((a, b) => Number(b.builtIn) - Number(a.builtIn) || (a.builtIn ? 0 : a.name.localeCompare(b.name))));
    return presets[kind];
  },
  delete_preset: async ({ kind, name }) => (presets[kind] = Promise.resolve((await presets[kind]).filter((p) => !sameName(p.name, name)))),
  import_preset: async ({ kind }) => {
    const look: Look = kind === 'keys' ? { keys: { on: true, corners: 50, pressedFill: '#2ed3c6', y: 20 } } : { color: { on: true, saturation: 0, contrast: 25 }, zoom: { on: true } };
    const preset = { name: 'From a friend', builtIn: false, effects: complete(look) };
    presets[kind] = Promise.resolve([...(await presets[kind]).filter((p) => !sameName(p.name, preset.name)), preset]);
    return preset;
  },
  reveal_preset: ({ name }) => console.info(`Explorer would show the preset ${name}`),
  reveal: ({ path }) => console.info(`Explorer would show ${path}`),
  get_settings: () => settings,
  set_settings: ({ settings: wanted }) => {
    if (params.get('settings') === 'fails') throw `the hotkey ${wanted.keepHotkey} is already used by another program`;
    settings = wanted;
    localStorage.setItem('mock-settings', JSON.stringify(settings));
    channel.postMessage(settings);
    emit('settings-changed', settings);
    return settings;
  },
  set_paused: ({ paused }) => setStatus({ state: paused ? 'paused' : 'recording' }),
  check_system: async () => (await wait(300), system),
  copy_diagnostics: () => {},
  open_logs_folder: () => console.info('Explorer would show the logs'),
  recent_sessions: () => sessions,
  close_settings: () => !params.has('unsaved'),
  requested_clip: () => {
    const id = requested;
    requested = null;
    return id;
  },
  get_update: () => update,
  check_update: async () => {
    await wait(900);
    if (params.get('check') === 'fails') throw 'No answer. Check your connection.';
    if (params.get('check') === 'found') emit('update', (update = { version: '0.3.0', progress: null, exporting: false }));
    return update;
  },
  get_note: () => (params.has('note') ? { round: Number(params.get('note')) || null } : null),
  install_update: installUpdate,
  update_failed: () => (params.get('update') === 'refused' ? 'The update was not installed. Restart your PC and try again.' : null),
  notifications_allowed: () => params.get('notifications') !== 'blocked',
  open_notification_settings: () => console.info('The Windows settings would open'),
  test_notification: () => console.info('A notification would appear'),
  agent_info: () => ({ cli: 'C:\\Program Files\\Skulltape\\skulltape-cli.exe' }),
  open_window: ({ name }) => {
    const size = name === 'settings' ? 'width=780,height=600' : 'width=560,height=460';
    const query = new URLSearchParams(params);
    query.set('window', name);
    window.open(`?${query}`, name, `popup,${size}`);
  },
  open_clips_folder: () => console.info(`Explorer would show ${settings.folder}`),
  quit: () => console.info('Skulltape would quit'),
  app_info: () => ({ version: '0.1.1' }),
  pick_folder: () => 'E:\\Games\\Skulltape',
};

Object.assign(window, {
  mock: {
    async agent(id: string, change: Partial<Clip>) {
      Object.assign(await find(id), change);
      emit('library-changed');
    },
    show: (id: string) => emit('open-clip', id),
  },
});

let maximized = false;
let onMaximized = (_: boolean) => {};
let mayClose = async () => true;

export const mock: Backend = {
  async call(command, args) {
    await wait(params.has('slow') ? 2500 : 40);
    // Copies, as they would be after a trip through JSON.
    return structuredClone(await commands[command](args as Args));
  },
  async on(event, handler) {
    handlers.set(event, [...(handlers.get(event) ?? []), handler]);
  },
  url: (path) => `/media/${path.split('/').map(encodeURIComponent).join('/')}`,
  window: {
    minimize: async () => console.info('The window would be minimized'),
    toggleMaximize: async () => onMaximized((maximized = !maximized)),
    close: async () => {
      if (await mayClose()) window.close();
    },
    onClose: (handler) => (mayClose = handler),
    onMaximized: (handler) => (onMaximized = handler),
    setFullscreen: (on) => (on ? document.documentElement.requestFullscreen() : document.exitFullscreen()),
  },
};
