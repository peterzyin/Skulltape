// Everything the main window can do, once: menus, buttons, keys and the list of shortcuts use this.
import * as api from './api';
import { app } from './app.svelte';
import { isPlain } from './effects/table';
import { plural } from './format';
import type { PanelId } from './panels';

export type Command = {
  label: string;
  /** As shown to the user, and as `keyName` reads a key press. */
  keys?: string;
  enabled?: () => boolean;
  /** Present for commands that switch something on and off, or choose one of several. */
  checked?: () => boolean;
  run: () => void;
};

export const shareLimit = () => app.settings?.shareLimitMb ?? 10;
const paused = () => app.status?.state === 'paused';
const hasClip = () => app.clip !== null;
const editing = () => hasClip() && !app.extending;
const inMontage = () => app.reel.montage !== null;
/** A clip alone, not one in a montage. */
const alone = () => editing() && !inMontage();
const canDeleteOpen = () => hasClip() && !(app.jobRunning && app.job!.id === app.clip!.id);
const ready = () => app.playerState.phase === 'ready';
const hasClips = () => (app.groups?.length ?? 0) > 0;
const canExport = () => !app.jobRunning && (inMontage() || (editing() && app.playback !== null && !app.openError));
/** Where the clip under the playhead stands in the montage. */
const index = () => app.reel.index;
const partId = () => app.reel.blocks[index()].part.id;
const move = (gap: number) => app.arrange(() => app.reel.move(partId(), gap));
/** What was chosen in the list, or what is open. In a montage, clips play in the order they happened. */
const chosen = () => (app.pickedClips.length ? app.pickedClips.toSorted((a, b) => a.startedAt - b.startedAt) : app.clip && !inMontage() ? [app.clip] : []);

/** Those the star is for. */
const liked = () => (app.pickedClips.length ? app.pickedClips : app.clip ? [app.clip] : []);

const filter = (label: string, minKills: number): Command => ({
  label,
  enabled: hasClips,
  checked: () => app.filter.minKills === minKills,
  run: () => (app.filter = { ...app.filter, minKills }),
});

// In fullscreen, the stage covers it.
const hasSidebar = () => hasClips() && !app.fullscreen;

/** Shows a tab of the sidebar, or closes the sidebar if it shows that already. */
const tab = (id: PanelId, label: string, keys: string): Command => {
  const shown = () => app.layout.open && app.layout.tab === id;
  return { label, keys, enabled: hasSidebar, checked: shown, run: () => (shown() ? app.layout.toggle() : app.layout.show(id)) };
};

function openAbout(tab: 'about' | 'shortcuts') {
  // Read by the about window, also when it is already open.
  localStorage.setItem('about-tab', tab);
  app.do(api.openWindow('about'));
}

const list = {
  copy: {
    get label() {
      return `Copy, under ${shareLimit()} MB`;
    },
    keys: 'Ctrl+C',
    enabled: canExport,
    run: () => app.export(shareLimit(), true),
  },
  copyOriginal: { label: 'Copy, original quality', keys: 'Ctrl+Shift+C', enabled: canExport, run: () => app.export(null, true) },
  export: { label: 'Export, original quality', keys: 'Ctrl+E', enabled: canExport, run: () => app.export(null, false) },
  reveal: { label: 'Show in folder', enabled: hasClip, run: () => app.do(api.reveal(app.clip!.file)) },
  openFolder: { label: 'Open clips folder', run: () => app.do(api.openClipsFolder()) },
  pause: {
    get label() {
      return paused() ? 'Resume recording' : 'Pause recording';
    },
    enabled: () => app.status !== null,
    run: () => app.do(api.setPaused(!paused())),
  },
  settings: { label: 'Settings', keys: 'Ctrl+,', run: () => app.do(api.openWindow('settings')) },
  close: { label: 'Close to tray', keys: 'Ctrl+W', run: () => void api.win.close() },
  quit: { label: 'Quit Skulltape', run: () => app.quit() },

  // A deletion opens another clip, so changes to that one came later.
  undo: {
    get label() {
      if (app.undoDeleteFirst) return 'Undo delete';
      if (app.reel.canUndo) return 'Undo montage change';
      return app.look.canUndo ? 'Undo effect change' : app.deleted ? 'Undo delete' : 'Undo';
    },
    keys: 'Ctrl+Z',
    enabled: () => app.reel.canUndo || app.look.canUndo || app.deleted !== null,
    run: () => {
      if (app.undoDeleteFirst) void app.undoDelete();
      else if (app.reel.canUndo) app.arrange(() => app.reel.undo());
      else if (app.look.canUndo) app.look.undo();
      else void app.undoDelete();
    },
  },
  redo: {
    get label() {
      return app.reel.canRedo ? 'Redo montage change' : app.look.canRedo ? 'Redo effect change' : 'Redo';
    },
    keys: 'Ctrl+Y',
    enabled: () => app.reel.canRedo || app.look.canRedo,
    run: () => (app.reel.canRedo ? app.arrange(() => app.reel.redo()) : app.look.redo()),
  },
  setStart: { label: 'Start here', keys: 'I', enabled: ready, run: () => app.moveRange('startMs', app.timeMs) },
  setEnd: { label: 'End here', keys: 'O', enabled: ready, run: () => app.moveRange('endMs', app.timeMs) },
  clearTrim: { label: 'Clear trim', enabled: () => editing() && !!app.clip!.trim, run: () => app.resetTrim() },
  extend: { label: 'Extend', keys: 'E', enabled: () => alone() && !!app.clip!.roundFile, run: () => app.extend() },
  rename: { label: 'Rename', keys: 'F2', enabled: () => !app.fullscreen && (inMontage() || alone()), run: () => app.startNaming() },
  favorite: {
    label: 'Favorite',
    keys: 'S',
    enabled: () => liked().length > 0,
    checked: () => liked().length > 0 && liked().every((c) => c.favorite),
    run: () => {
      const favorite = !liked().every((c) => c.favorite);
      for (const { id } of liked()) app.edit({ favorite }, id);
    },
  },
  delete: {
    get label() {
      if (app.pickedClips.length) return `Delete ${plural(app.pickedClips.length, 'clip')}`;
      return inMontage() ? 'Remove from montage' : 'Delete';
    },
    keys: 'Del',
    enabled: () => {
      if (app.fullscreen || app.extending) return false;
      if (app.pickedClips.length) return !app.jobRunning;
      if (inMontage()) return app.reel.blocks.length > 1;
      return canDeleteOpen();
    },
    run: () => {
      if (app.pickedClips.length) app.askDelete(app.pickedClips);
      else if (inMontage()) app.arrange(() => app.reel.remove(partId()));
      else void app.delete();
    },
  },
  /** Unlike `delete`, whatever is selected in the list. */
  removePart: { label: 'Remove from montage', enabled: () => app.reel.blocks.length > 1, run: () => app.arrange(() => app.reel.remove(partId())) },
  deleteOpen: { label: 'Delete the open clip', enabled: () => alone() && canDeleteOpen(), run: () => void app.delete() },

  newMontage: {
    get label() {
      return app.pickedClips.length ? `New montage of ${plural(app.pickedClips.length, 'clip')}` : 'New montage';
    },
    keys: 'Ctrl+M',
    enabled: () => !app.extending && chosen().length > 0,
    run: () => void app.newMontage(chosen()),
  },
  deleteMontage: { label: 'Delete montage', enabled: () => inMontage() && !(app.jobRunning && app.job!.id === app.reel.openId), run: () => (app.asking = { clips: [], montage: app.reel.montage! }) },
  split: { label: 'Split here', keys: 'B', enabled: () => app.reel.halves !== null, run: () => app.arrange(() => app.reel.split()) },
  duplicate: { label: 'Duplicate', keys: 'Ctrl+D', enabled: () => index() >= 0, run: () => app.arrange(() => app.reel.duplicate(partId())) },
  moveEarlier: { label: 'Move earlier', keys: 'Ctrl+Left', enabled: () => index() > 0, run: () => move(index() - 1) },
  moveLater: { label: 'Move later', keys: 'Ctrl+Right', enabled: () => index() >= 0 && index() < app.reel.blocks.length - 1, run: () => move(index() + 2) },
  spreadEffects: {
    label: 'Use effects and keys on all clips',
    enabled: () => app.reel.blocks.length > 1,
    run: () => app.arrange(() => app.reel.spreadEffects()),
  },
  pickAll: { label: 'Select all clips', keys: 'Ctrl+A', enabled: hasClips, run: () => app.pickAll() },

  showAll: filter('All clips', 0),
  show2: filter('2K and up', 2),
  show3: filter('3K and up', 3),
  show4: filter('4K and up', 4),
  show5: filter('Aces only', 5),
  showFavorites: {
    label: 'Only favorites',
    enabled: hasClips,
    checked: () => app.filter.favorites,
    run: () => (app.filter = { ...app.filter, favorites: !app.filter.favorites }),
  },
  previousClip: { label: 'Previous clip', keys: 'Up', enabled: hasClips, run: () => app.step(-1) },
  nextClip: { label: 'Next clip', keys: 'Down', enabled: hasClips, run: () => app.step(1) },
  previousKill: { label: 'Previous kill', keys: ',', enabled: ready, run: () => app.jump(-1) },
  nextKill: { label: 'Next kill', keys: '.', enabled: ready, run: () => app.jump(1) },
  fullscreen: {
    label: 'Fullscreen',
    keys: 'F',
    enabled: () => app.playback !== null,
    checked: () => app.fullscreen,
    run: () => app.setFullscreen(!app.fullscreen),
  },

  sidebar: { label: 'Sidebar', keys: 'Ctrl+B', enabled: hasSidebar, checked: () => app.layout.open, run: () => app.layout.toggle() },
  effects: tab('effects', 'Effects', 'X'),
  keys: tab('keys', 'Keys', 'K'),
  compare: {
    label: 'Show without effects',
    keys: 'C',
    enabled: () => hasClip() && (app.look.compare || !isPlain(app.look.saved)),
    checked: () => app.look.compare,
    run: () => (app.look.compare = !app.look.compare),
  },

  resetView: { label: 'Reset view', enabled: () => hasClips() && app.layout.changed && !app.fullscreen, run: () => app.layout.reset() },

  shortcuts: { label: 'Keyboard shortcuts', keys: 'F1', run: () => openAbout('shortcuts') },
  diagnostics: { label: 'Copy diagnostics', run: () => app.do(api.copyDiagnostics()) },
  checkUpdates: { label: 'Check for updates', run: () => app.do(api.openUpdates()) },
  about: { label: 'About Skulltape', run: () => openAbout('about') },

  // Not in a menu.
  play: { label: 'Play or pause', keys: 'Space', enabled: () => hasClip() && !app.openError, run: () => app.togglePlay() },
  back1: { label: 'Back 1 second', keys: 'Left', enabled: ready, run: () => app.seekTo(app.now - 1000) },
  forward1: { label: 'Forward 1 second', keys: 'Right', enabled: ready, run: () => app.seekTo(app.now + 1000) },
  back5: { label: 'Back 5 seconds', keys: 'Shift+Left', enabled: ready, run: () => app.seekTo(app.now - 5000) },
  forward5: { label: 'Forward 5 seconds', keys: 'Shift+Right', enabled: ready, run: () => app.seekTo(app.now + 5000) },
  toggleGame: { label: 'CS2 sound on or off', keys: '1', enabled: () => app.canToggle('game'), run: () => app.toggleTrack('game') },
  toggleVoice: { label: 'Voice sound on or off', keys: '2', enabled: () => app.canToggle('voice'), run: () => app.toggleTrack('voice') },
  toggleMic: { label: 'Mic sound on or off', keys: '3', enabled: () => app.canToggle('mic'), run: () => app.toggleTrack('mic') },
  mute: { label: 'Mute', keys: 'M', run: () => app.toggleMute() },
  leave: {
    label: 'Cancel or go back',
    keys: 'Esc',
    run: () => {
      if (app.fullscreen) app.setFullscreen(false);
      else if (app.picked.size) app.picked = new Set();
      else void app.cancelExtend();
    },
  },
} satisfies Record<string, Command>;

export type CommandId = keyof typeof list;
export const COMMANDS: Record<CommandId, Command> = list;

/** `-` is a line between groups. */
export const MENUS: { label: string; items: (CommandId | '-')[] }[] = [
  {
    label: 'File',
    items: ['copy', 'copyOriginal', 'export', '-', 'reveal', 'openFolder', '-', 'pause', 'settings', '-', 'close', 'quit'],
  },
  { label: 'Edit', items: ['undo', 'redo', '-', 'setStart', 'setEnd', 'clearTrim', 'extend', '-', 'rename', 'favorite', 'pickAll', 'delete'] },
  { label: 'Montage', items: ['newMontage', '-', 'split', 'duplicate', 'moveEarlier', 'moveLater', 'spreadEffects', '-', 'deleteMontage'] },
  {
    label: 'View',
    items: [
      'showAll', 'show2', 'show3', 'show4', 'show5', '-', 'showFavorites', '-',
      'previousClip', 'nextClip', 'previousKill', 'nextKill', '-', 'sidebar', 'effects', 'keys', 'compare', '-', 'fullscreen', 'resetView',
    ],
  },
  { label: 'Help', items: ['shortcuts', 'diagnostics', '-', 'checkUpdates', 'about'] },
];

const inMenus = new Set<string>(MENUS.flatMap((m) => m.items));

/** Every key, in the groups of the menus, and then what is in no menu. */
export const SHORTCUTS: { label: string; commands: Command[] }[] = [
  ...MENUS.map(({ label, items }) => ({ label, commands: items.flatMap((id) => (id === '-' ? [] : COMMANDS[id])) })),
  { label: 'Player', commands: Object.entries(COMMANDS).flatMap(([id, command]) => (inMenus.has(id) ? [] : command)) },
].map(({ label, commands }) => ({ label, commands: commands.filter((c) => c.keys) }));

export const isEnabled = (id: CommandId) => COMMANDS[id].enabled?.() ?? true;

/** Returns false when nothing belongs to these keys. */
export function runKeys(keys: string): boolean {
  const id = (Object.keys(COMMANDS) as CommandId[]).find((id) => COMMANDS[id].keys === keys);
  if (!id) return false;
  if (isEnabled(id)) COMMANDS[id].run();
  return true;
}
