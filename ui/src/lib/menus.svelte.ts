// What a right-click offers. Always a second way: everything here can also be found without it.
import type { Entry } from '../components/Menu.svelte';
import * as api from './api';
import { app } from './app.svelte';
import type { Clip } from './bindings/Clip';
import type { Montage } from './bindings/Montage';
import type { MontagePart } from './bindings/MontagePart';
import { COMMANDS, isEnabled, shareLimit, type CommandId } from './commands';
import { plural, TRACK_NAMES } from './format';
import { splitAt, type Block } from './montage';

type Entries = (Entry | '-')[];

class Context {
  at = $state.raw<{ x: number; y: number; label: string; entries: Entries } | null>(null);
}

export const context = new Context();

export function openMenu(e: MouseEvent, label: string, entries: Entries) {
  e.preventDefault();
  e.stopPropagation();
  context.at = { x: e.clientX, y: e.clientY, label, entries };
}

export const command = (id: CommandId): Entry => ({ label: COMMANDS[id].label, keys: COMMANDS[id].keys, disabled: !isEnabled(id), run: COMMANDS[id].run });

/** The sounds of one clip in a montage. */
export const sounds = (part: MontagePart): Entry[] =>
  app.tracks.map((track) => {
    const on = part.mix.find((m) => m.track === track)?.on ?? true;
    return { label: `${TRACK_NAMES[track]} sound in this clip`, checked: on, run: () => app.setTrack(track, { on: !on }, part.id) };
  });

/** For one clip in the list, or for all that are selected if it is one of them. */
export function clipMenu(clip: Clip): Entries {
  const { reel, jobRunning: busy } = app;
  const several = app.picked.has(clip.id) && app.pickedClips.length > 1;
  const clips = several ? app.pickedClips.toSorted((a, b) => a.startedAt - b.startedAt) : [clip];
  // Keys belong to what is open or selected, which may be another clip.
  const keys = (id: CommandId) => (several || (clip.id === app.selectedId && !app.picked.size) ? COMMANDS[id].keys : undefined);
  const favourite = clips.every((c) => c.favourite);
  const extending = app.extending !== null;
  return [
    ...(several ? [] : [{ label: 'Open', disabled: extending, run: () => void app.open(clip.id, false) }]),
    { label: 'Add to the open montage', disabled: extending || !reel.montage, run: () => void app.add(clips) },
    { label: several ? `New montage of ${clips.length} clips` : 'New montage', keys: keys('newMontage'), disabled: extending, run: () => void app.newMontage(clips) },
    '-',
    ...(several
      ? []
      : [
          {
            label: 'Rename',
            keys: keys('rename'),
            disabled: extending,
            run: () => {
              if (clip.id !== app.selectedId) void app.open(clip.id, false);
              app.startNaming();
            },
          },
        ]),
    { label: 'Favourite', keys: keys('favourite'), checked: favourite, run: () => clips.forEach(({ id }) => app.edit({ favourite: !favourite }, id)) },
    ...(several
      ? [{ label: 'Export each', disabled: busy, run: () => void app.exportEach(clips) }]
      : [
          { label: COMMANDS.copy.label, keys: keys('copy'), disabled: busy || extending, run: () => void app.exportClip(clip, shareLimit(), true) },
          { label: COMMANDS.export.label, keys: keys('export'), disabled: busy || extending, run: () => void app.exportClip(clip, null, false) },
          { label: 'Show in folder', run: () => app.do(api.reveal(clip.file)) },
        ]),
    '-',
    { label: several ? `Delete ${plural(clips.length, 'clip')}` : 'Delete', keys: keys('delete'), disabled: busy || extending, run: () => app.askDelete(clips) },
  ];
}

export function montageMenu(montage: Montage): Entries {
  const open = montage.id === app.reel.openId;
  const { jobRunning: busy } = app;
  return [
    { label: 'Open', disabled: open, run: () => void app.openMontage(montage.id) },
    {
      label: 'Rename',
      keys: open ? COMMANDS.rename.keys : undefined,
      run: () => {
        if (!open) void app.openMontage(montage.id);
        app.startNaming();
      },
    },
    { label: 'Export', keys: open ? COMMANDS.export.keys : undefined, disabled: busy, run: () => void app.exportMontage(montage, null, false) },
    '-',
    { label: 'Delete montage', disabled: busy && app.job!.id === montage.id, run: () => (app.asking = { clips: [], montage }) },
  ];
}

/** For the timeline of a clip that is open alone. "Here" is where the pointer is, at `ms` of what the timeline shows. */
export function timelineMenu(ms: number): Entries {
  const { clip } = app;
  if (!clip) return [];
  const loading = app.playerState.phase !== 'ready';
  return [
    { label: COMMANDS.setStart.label, disabled: loading, run: () => app.moveRange('startMs', ms) },
    { label: COMMANDS.setEnd.label, disabled: loading, run: () => app.moveRange('endMs', ms) },
    command('clearTrim'),
    command('extend'),
    '-',
    ...app.tracks.map((track): Entry => {
      const id = ({ game: 'toggleGame', voice: 'toggleVoice', mic: 'toggleMic' } as const)[track];
      return { ...command(id), label: `${TRACK_NAMES[track]} sound`, checked: app.mixOf(track).on };
    }),
    '-',
    { label: 'New montage', disabled: app.extending !== null, run: () => void app.newMontage([clip]) },
    { ...command('deleteOpen'), label: 'Delete', keys: app.picked.size ? undefined : COMMANDS.delete.keys },
  ];
}

/** For a clip in the open montage, which need not be the one under the playhead. The pointer is at `ms` of its file. */
export function partMenu(block: Block, ms: number): Entries {
  const { reel } = app;
  const { part } = block;
  const halves = splitAt(reel.montage!.parts, block, ms);
  const at = reel.blocks.findIndex((b) => b.part.id === part.id);
  const current = at === reel.index;
  const keys = (id: CommandId) => (current ? COMMANDS[id].keys : undefined);
  const entry = (id: CommandId, disabled: boolean, change: () => void): Entry => ({ label: COMMANDS[id].label, keys: keys(id), disabled, run: () => app.arrange(change) });
  return [
    { label: COMMANDS.setStart.label, run: () => app.movePart(part.id, 'startMs', ms) },
    { label: COMMANDS.setEnd.label, run: () => app.movePart(part.id, 'endMs', ms) },
    { label: COMMANDS.split.label, disabled: !halves, run: () => app.arrange(() => reel.split(halves)) },
    '-',
    entry('duplicate', false, () => reel.duplicate(part.id)),
    entry('moveEarlier', at === 0, () => reel.move(part.id, at - 1)),
    entry('moveLater', at === reel.blocks.length - 1, () => reel.move(part.id, at + 2)),
    '-',
    ...sounds(part),
    '-',
    { ...entry('removePart', reel.blocks.length < 2, () => reel.remove(part.id)), keys: app.picked.size ? undefined : keys('delete') },
  ];
}

