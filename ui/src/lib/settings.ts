// Checks and conversions for setup and the settings dialog.
import type { Warning } from './bindings/Warning';
import type { Settings } from './bindings/Settings';
import type { SystemCheck } from './bindings/SystemCheck';
import type { VoiceApp } from './bindings/VoiceApp';
import { plural } from './format';

type Problems = Partial<Record<keyof Settings, string>>;

/** In the unit that is shown. The stored value is `scale` times that. */
export type Limits = { min: number; max: number; unit: string; scale?: number };

/** The same limits as the backend, which would otherwise change the values without a word. */
export const LIMITS = {
  limitGb: { min: 1, max: 100_000, unit: ' GB' },
  keepRoundsDays: { min: 0, max: 365, unit: ' days' },
  beforeMs: { min: 0, max: 60, unit: ' seconds', scale: 1000 },
  afterMs: { min: 0, max: 60, unit: ' seconds', scale: 1000 },
  bitrateKbps: { min: 1, max: 200, unit: ' Mbps', scale: 1000 },
  maxBitrateKbps: { min: 1, max: 300, unit: ' Mbps', scale: 1000 },
} satisfies Partial<Record<keyof Settings, Limits>>;

export type LimitedKey = keyof typeof LIMITS;

export function problems(s: Settings): Problems {
  const found: Problems = {};
  const whole = (folder: string) => /^([a-z]:[\\/]|\\\\)/i.test(folder);
  if (!whole(s.folder)) found.folder = 'Use a full path, like D:\\Skulltape.';
  if (s.exportFolder !== null && !whole(s.exportFolder)) found.exportFolder = 'Use a full path.';
  for (const key of Object.keys(LIMITS) as LimitedKey[]) {
    const { min, max, unit, scale = 1 }: Limits = LIMITS[key];
    const value = s[key];
    if (value === null) continue;
    if (!Number.isFinite(value) || value < min * scale || value > max * scale) {
      found[key] = `Choose between ${min} and ${max.toLocaleString('en-GB')}${unit}.`;
    }
  }
  if (!found.maxBitrateKbps && s.maxBitrateKbps < s.bitrateKbps) {
    found.maxBitrateKbps = 'The peak cannot be lower than the average.';
  }
  return found;
}

/** How long recordings of this size last. */
export function footage(bytes: number, bitrateKbps: number): string {
  const hours = Math.round((bytes * 8) / (bitrateKbps * 1000) / 3600);
  if (hours < 1) return 'less than an hour';
  return `about ${plural(hours, 'hour')}`;
}

export function cs2FolderProblem(folder: string): string | null {
  if (/[\\/]game[\\/]csgo[\\/]?$/i.test(folder)) return null;
  return 'This is not the CS2 folder. Choose game\\csgo inside Counter-Strike Global Offensive.';
}

/** Choices for the voice app. The backend knows the apps; a program set by hand stays in the list. */
export function voiceOptions(apps: VoiceApp[], chosen: string): { value: string; label: string }[] {
  const same = (exe: string) => exe.toLowerCase() === chosen.toLowerCase();
  const first = apps.find((a) => a.running);
  const options = [
    { value: 'auto', label: first ? `Automatic (${first.name})` : 'Automatic' },
    { value: 'none', label: 'None' },
    ...apps.map(({ exe, name, running }) => ({ value: same(exe) ? chosen : exe, label: running ? name : `${name} (not running)` })),
  ];
  return options.some((o) => o.value === chosen) ? options : [...options, { value: chosen, label: chosen.replace(/\.exe$/i, '') }];
}

/** Sizes offered for sharing, in MB, and one that was set by hand in the settings file. */
export const shareSizes = (current: number) => [...new Set([10, 25, 50, 100, current])].sort((a, b) => a - b);

export const exportsFolder = (s: Settings) => s.exportFolder ?? `${s.folder.replace(/[\\/]$/, '')}\\exports`;

/** Changes saved elsewhere come in, but what is being edited here stays. */
export function mergeSettings(draft: Settings, before: Settings, now: Settings): Settings {
  const edited = (Object.keys(now) as (keyof Settings)[]).filter((key) => JSON.stringify(draft[key]) !== JSON.stringify(before[key]));
  return { ...now, ...Object.fromEntries(edited.map((key) => [key, draft[key]])) };
}

/** What a user pastes to connect an AI agent. */
export const agentCommand = (cli: string) => `claude mcp add --scope user skulltape -- "${cli}" mcp`;
export const agentConfig = (cli: string) => JSON.stringify({ mcpServers: { skulltape: { command: cli, args: ['mcp'] } } }, null, 2);

export const ENCODERS: Record<string, string> = {
  nvenc: 'NVIDIA',
  amf: 'AMD',
  qsv: 'Intel',
  x264: 'Processor, lowers FPS',
};

/** For what the recorder reports, for example `obs_nvenc_h264_tex`. */
export function encoderName(id: string): string {
  const names = { nvenc: 'NVIDIA', amf: 'AMD', qsv: 'Intel', x264: 'Processor' };
  return Object.entries(names).find(([key]) => id.toLowerCase().includes(key))?.[1] ?? id;
}

/** The first setup starts with what suits this PC. Later, the user's own choices stay. */
export function firstChoices(s: Settings, system: SystemCheck): Settings {
  if (s.onboarded) return s;
  const { drives, mics } = system;
  return {
    ...s,
    folder: drives.some((d) => d.folder === s.folder) ? s.folder : (drives[0]?.folder ?? s.folder),
    recordMic: s.recordMic && mics.length > 0,
  };
}

type Key = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>;

/** A key press as a Tauri accelerator, `null` while only modifiers are down. */
export function accelerator(e: Key): string | null {
  if (/^(Control|Alt|Shift|Meta|OS)/.test(e.code) || !e.code) return null;
  const modifiers = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'];
  return [...modifiers.filter(Boolean), e.code.replace(/^(Key|Digit)/, '')].join('+');
}

/** Without Ctrl or Alt, a letter would fire while typing or playing. Function keys are safe. */
export function hotkeyProblem(hotkey: string): string | null {
  const key = hotkey.split('+').at(-1)!;
  if (/^F\d+$/.test(key) || /\b(Ctrl|Alt|Super)\b/.test(hotkey)) return null;
  return 'Add Ctrl or Alt, or use a function key.';
}

export type SettingsSection = 'Status' | 'Recording' | 'Clips' | 'Audio' | 'Storage' | 'Export' | 'Notifications' | 'Appearance' | 'App';

/** Where the setting is that a warning speaks of. */
const FIXED_IN: Record<string, SettingsSection> = {
  'gsi-config': 'Recording',
  hotkey: 'Clips',
  'mic-missing': 'Audio',
  'mic-silent': 'Audio',
  'exports-large': 'Storage',
  'limit-reached': 'Storage',
};

const LINK = 'Settings';

/** The parts of a warning around the word Settings, which becomes a link, or null for one without it. */
export function settingsLink({ code, message }: Warning): { before: string; after: string; section: SettingsSection } | null {
  const at = message.indexOf(LINK);
  return at < 0 ? null : { before: message.slice(0, at), after: message.slice(at + LINK.length), section: FIXED_IN[code] ?? 'Status' };
}
