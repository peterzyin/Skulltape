// The only way to the backend: one function per command and event (docs/ARCHITECTURE.md, "UI
// commands"). In a plain browser during development, a mock answers instead of Tauri.
import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { Clip } from './bindings/Clip';
import type { ClipPatch } from './bindings/ClipPatch';
import type { Effects } from './bindings/Effects';
import type { ExportProgress } from './bindings/ExportProgress';
import type { ExportRequest } from './bindings/ExportRequest';
import type { ExportResult } from './bindings/ExportResult';
import type { Kept } from './bindings/Kept';
import type { KeyLog } from './bindings/KeyLog';
import type { Montage } from './bindings/Montage';
import type { MontageExport } from './bindings/MontageExport';
import type { MotionEnd } from './bindings/MotionEnd';
import type { MotionPart } from './bindings/MotionPart';
import type { MatchGroup } from './bindings/MatchGroup';
import type { Playback } from './bindings/Playback';
import type { Preset } from './bindings/Preset';
import type { SessionStats } from './bindings/SessionStats';
import type { Settings } from './bindings/Settings';
import type { Span } from './bindings/Span';
import type { Status } from './bindings/Status';
import type { SystemCheck } from './bindings/SystemCheck';
import type { UpdateOffer } from './bindings/UpdateOffer';
import type { SettingsSection } from './settings';

export type Backend = {
  call(command: string, args?: Record<string, unknown>): Promise<unknown>;
  on(event: string, handler: (payload: unknown) => void): Promise<unknown>;
  url(path: string): string;
  window: WindowControls;
};

type WindowControls = {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  /** Asks the `onClose` handler first, as Alt+F4 does. */
  close(): Promise<void>;
  /** `mayClose` runs before the window goes away and can keep it open. */
  onClose(mayClose: () => Promise<boolean>): void;
  onMaximized(handler: (maximized: boolean) => void): void;
  setFullscreen(on: boolean): Promise<void>;
};

const tauri: Backend = {
  call: invoke,
  on: (event, handler) => listen(event, (e) => handler(e.payload)),
  url: convertFileSrc,
  window: {
    minimize: () => getCurrentWindow().minimize(),
    toggleMaximize: () => getCurrentWindow().toggleMaximize(),
    close: () => getCurrentWindow().close(),
    onClose: (mayClose) =>
      void getCurrentWindow().onCloseRequested(async (e) => {
        if (!(await mayClose())) e.preventDefault();
      }),
    onMaximized: (handler) => {
      const report = async () => handler(await getCurrentWindow().isMaximized());
      void getCurrentWindow().onResized(report);
      void report();
    },
    setFullscreen: (on) => getCurrentWindow().setFullscreen(on),
  },
};

// The condition is false in a build, which leaves the mock out of it.
const backend = import.meta.env.DEV && !isTauri() ? (await import('./mock')).mock : tauri;

const call = <T>(command: string, args?: Record<string, unknown>) => backend.call(command, args) as Promise<T>;
const on = <T>(event: string) => (handler: (payload: T) => void) => backend.on(event, handler as (payload: unknown) => void);

export const getStatus = () => call<Status>('get_status');
export const listLibrary = () => call<MatchGroup[]>('list_library');
export const openClip = (id: string) => call<Playback>('open_clip', { id });
export const openRound = (id: string) => call<Playback>('open_round', { id });
export const patchClip = (id: string, patch: ClipPatch) => call<Clip>('patch_clip', { id, patch });
/** `want` is in the time of the round file. */
export const recutClip = (id: string, want: Span) => call<Clip>('recut_clip', { id, want });
export const deleteClip = (id: string) => call<void>('delete_clip', { id });
export const exportClip = (request: ExportRequest) => call<ExportResult>('export_clip', { request });
/** Newest first. */
export const listMontages = () => call<Montage[]>('list_montages');
/** A new one has no id yet. Answers with what was saved. */
export const saveMontage = (montage: Montage) => call<Montage>('save_montage', { montage });
export const deleteMontage = (id: string) => call<void>('delete_montage', { id });
export const exportMontage = (request: MontageExport) => call<ExportResult>('export_montage', { request });
/** Of a clip or a montage. */
export const cancelExport = (id: string) => call<void>('cancel_export', { id });
/** What of the clip has motion blur, or frames that slow motion lacks. */
export const motionParts = (request: { id: string; effects: Effects; trim: Span | null }) => call<MotionPart[]>('motion_parts', request);
/** Makes the part with the file `from` and those after it; `onMotionPart` hears of each. Fails with `cancelled` when stopped. */
export const renderMotion = (request: { id: string; effects: Effects; trim: Span | null; from: string }) => call<MotionEnd>('render_motion', request);
export const stopMotion = () => call<void>('stop_motion');
export const clipKeys = (id: string) => call<KeyLog | null>('clip_keys', { id });
/** Looks of the key overlay are a list of their own. */
export type PresetKind = 'effects' | 'keys';
/** Those that come with Skulltape first. */
export const listPresets = (kind: PresetKind) => call<Preset[]>('list_presets', { kind });
/** Replaces the user's own preset of this name. */
export const savePreset = (kind: PresetKind, name: string, effects: Effects) => call<Preset[]>('save_preset', { kind, name, effects });
export const deletePreset = (kind: PresetKind, name: string) => call<Preset[]>('delete_preset', { kind, name });
/** Asks for a file. `null` if none was chosen. */
export const importPreset = (kind: PresetKind) => call<Preset | null>('import_preset', { kind });
export const revealPreset = (kind: PresetKind, name: string) => call<void>('reveal_preset', { kind, name });
export const reveal = (path: string) => call<void>('reveal', { path });
export const getSettings = () => call<Settings>('get_settings');
export const setSettings = (settings: Settings) => call<Settings>('set_settings', { settings });
export const setPaused = (paused: boolean) => call<void>('set_paused', { paused });
export const checkSystem = () => call<SystemCheck>('check_system');
export const pickFolder = () => call<string | null>('pick_folder');
export const openClipsFolder = () => call<void>('open_clips_folder');
export const openWindow = (name: 'settings' | 'about') => call<void>('open_window', { name });

export function openSettings(section: SettingsSection) {
  // Read by the settings window, also when it is already open.
  localStorage.setItem('settings-section', section);
  return openWindow('settings');
}

/** The about window opens and asks for a newer version. */
export function openUpdates() {
  localStorage.setItem('about-tab', 'about');
  // Another value each time, so that a window that is already open hears of it.
  localStorage.setItem('check-update', String(Date.now()));
  return openWindow('about');
}

export const appInfo = () => call<{ version: string }>('app_info');
/** Ends the recording too. */
export const quit = () => call<void>('quit');
export const copyDiagnostics = () => call<void>('copy_diagnostics');
export const openLogsFolder = () => call<void>('open_logs_folder');
/** Newest first. */
export const recentSessions = () => call<SessionStats[]>('recent_sessions');
/** False if the settings window stays open, because it is asking about unsaved changes. */
export const closeSettings = () => call<boolean>('close_settings');
/** The clip that something outside the window asked to show. Answers only once. */
export const requestedClip = () => call<string | null>('requested_clip');
/** What the note over CS2 says. */
export const getNote = () => call<Kept | null>('get_note');
export const notificationsAllowed = () => call<boolean>('notifications_allowed');
export const openNotificationSettings = () => call<void>('open_notification_settings');
export const testNotification = () => call<void>('test_notification');
export const agentInfo = () => call<{ cli: string }>('agent_info');

/** A newer version that can be installed now. */
export const getUpdate = () => call<UpdateOffer | null>('get_update');
/** Asks now. `null` when this is the newest version. */
export const checkUpdate = () => call<UpdateOffer | null>('check_update');
/** Downloads and installs it. Skulltape ends and starts again when that works. */
export const installUpdate = () => call<void>('install_update');
/** Why the last update was not installed. Answers only once. */
export const updateFailed = () => call<string | null>('update_failed');

export const onStatus = on<Status>('status');
export const onSettingsChanged = on<Settings>('settings-changed');
export const onLibraryChanged = on<void>('library-changed');
/** Something outside the window asks to show this clip. */
export const onOpenClip = on<string>('open-clip');
/** The file of a part that is there now. */
export const onMotionPart = on<string>('motion-part');
export const onExportProgress = on<ExportProgress>('export-progress');
export const onUpdate = on<UpdateOffer | null>('update');
export const onNote = on<Kept | null>('note');

/** What the page can load a file from. */
export const fileUrl = (path: string) => backend.url(path);
export const win = backend.window;
