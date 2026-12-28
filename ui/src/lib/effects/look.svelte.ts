// The effects of the open clip: what the panel changes, undo, presets and recorded keys.
import * as api from '../api';
import type { App } from '../app.svelte';
import type { Effects } from '../bindings/Effects';
import type { KeyAction } from '../bindings/KeyAction';
import type { KeyLog } from '../bindings/KeyLog';
import type { Keys } from '../bindings/Keys';
import { cropWidth } from './formulas';
import { History } from './history';
import { ACTIONS, dressed, presses, type Pressed } from './keys';
import { matching } from './presets';
import { Shelf } from './shelf.svelte';
import { DEFAULTS, isPlain, sameEffects, sameKeys, sameSection, withoutKeys, withValue, type Section, type SectionKey, type Value } from './table';

export type Recorded = { log: KeyLog; pressed: Pressed };

function readOpen(): Record<string, boolean> {
  try {
    return { ...JSON.parse(localStorage.getItem('effects-sections') ?? '{}') };
  } catch {
    return {};
  }
}

export class Look {
  #app: App;
  #sections = $state.raw(readOpen());

  /** Shows the clip as it was recorded. */
  compare = $state(false);
  /** A preset in the open list, shown until the mouse leaves it. */
  tried = $state.raw<Effects | null>(null);

  /** Of the effects, and of the key overlay. Neither changes what the other is about. */
  readonly presets: Shelf;
  readonly keyPresets: Shelf;

  /** Each key can be moved in the picture, and this one was touched last. */
  movingKeys = $state(false);
  movedKey = $state<KeyAction | null>(null);

  canUndo = $state(false);
  canRedo = $state(false);
  #history = new History<Effects | null>();

  #recorded = $state.raw<{ clipId: string; keys: Recorded | null } | null>(null);
  #reading = '';

  constructor(app: App) {
    this.#app = app;
    this.presets = new Shelf(app, 'effects', {
      current: () => this.values,
      match: (all, chosen) => matching(all, withoutKeys(this.saved), chosen),
      use: ({ effects }) => this.apply(effects),
    });
    this.keyPresets = new Shelf(app, 'keys', {
      current: () => this.values,
      match: (all, chosen) => {
        const keys = { ...this.values.keys, on: true };
        const same = all.filter((p) => sameKeys(dressed(keys, p), keys));
        return same.find((p) => p.name === chosen) ?? same[0] ?? null;
      },
      use: (preset) => this.patch('keys', dressed(this.values.keys, preset), 'all keys'),
    });
  }

  // ---- What the panel shows ----

  /** A section of a panel by its name. The others are closed at first. */
  isOpen(section: string, first = false) {
    return this.#sections[section] ?? first;
  }

  fold(section: string, open: boolean) {
    this.#sections = { ...this.#sections, [section]: open };
    localStorage.setItem('effects-sections', JSON.stringify(this.#sections));
  }

  get saved(): Effects | null {
    return this.#app.clip?.effects ?? null;
  }

  values = $derived(this.saved ?? DEFAULTS);
  /** Any value is not as it was at first, also of an effect that is off. The keys do not count. */
  changed = $derived(!sameEffects(withoutKeys(this.saved), null));
  /** What the player draws, `null` for nothing. */
  shown = $derived.by(() => {
    const look = this.compare ? null : (this.tried ?? this.saved);
    return isPlain(look) ? null : look;
  });
  /** Size of the finished picture, in pixels of the recording. */
  picture = $derived.by(() => {
    const { width, height } = this.#app.playerState;
    return width ? { width: cropWidth(this.values.frame.shape, width, height), height } : { width: 1920, height: 1080 };
  });

  // ---- Changes ----

  /** `more` while a drag goes on: all of it is one step to undo. */
  set(section: SectionKey, key: string, value: Value, more = false) {
    this.patch(section, { [key]: value }, `${section}.${key}`, more);
  }

  /** Several values of one section, as a single step to undo. */
  patch(section: SectionKey, values: Record<string, Value>, what: string, more = false) {
    this.#change({ ...this.values, [section]: { ...this.values[section], ...values } }, what, more);
  }

  /** The drag is over. */
  settle() {
    this.#app.reel.settle();
    this.#history.close();
    this.#history.dropIf((before) => sameEffects(before, this.saved));
    this.#count();
  }

  switch(section: SectionKey, on: boolean) {
    this.set(section, 'on', on);
    this.fold(section, on);
  }

  /** Back to the defaults, but as on or off as it was. */
  resetSection({ key, switch: canBeOff }: Section) {
    const on = canBeOff ? { on: (this.values[key] as { on: boolean }).on } : {};
    this.#change({ ...this.values, [key]: { ...DEFAULTS[key], ...on } }, `reset ${key}`);
  }

  isChanged({ key, switch: canBeOff }: Section) {
    const same = canBeOff ? withValue(this.values, key, 'on', false) : this.values;
    return !sameSection(same, DEFAULTS, key);
  }

  /** The keys stay as they are. */
  apply(effects: Effects | null) {
    if (!effects) this.presets.chosen = null;
    this.#change({ ...(effects ?? DEFAULTS), keys: this.values.keys }, 'all');
  }

  /** The mouse is on a preset in the list. */
  try(effects: Effects | null) {
    this.tried = { ...(effects ?? DEFAULTS), keys: this.values.keys };
  }

  // ---- The key overlay ----

  /** The first time in a clip, as new clips have them. */
  showKeys(on: boolean) {
    const first = on && sameKeys(this.values.keys, DEFAULTS.keys);
    this.patch('keys', { ...(first && this.#app.settings?.newClipKeys), on }, 'keys.on');
  }

  hideKey(action: KeyAction, hide: boolean) {
    const { hidden } = this.values.keys;
    this.set('keys', 'hidden', ACTIONS.filter((a) => (a === action ? hide : hidden.includes(a))));
    if (hide && this.movedKey === action) this.movedKey = null;
  }

  resetKeys() {
    this.keyPresets.chosen = null;
    this.patch('keys', { ...DEFAULTS.keys, on: this.values.keys.on }, 'reset keys');
  }

  /** `null`: they start without. */
  useForNewClips(keys: Keys | null) {
    const { settings } = this.#app;
    if (!settings) return;
    this.#app.settings = { ...settings, newClipKeys: keys && { ...keys, on: true } };
    api.setSettings(this.#app.settings).catch((e) => this.#app.fail(e));
  }

  #change(effects: Effects | null, what: string, more = false) {
    const before = this.saved;
    this.compare = false;
    this.tried = null;
    // Only what the user could tell apart is a step.
    if (!this.#app.clip || sameEffects(before, effects)) return;
    // A montage has one history for everything in it.
    if (!this.#app.reel.montage) this.#history.add(before, what, more);
    this.#count();
    this.#save(effects, what, more);
  }

  #save(effects: Effects | null, what?: string, more?: boolean) {
    this.#app.editEffects(effects && sameEffects(effects, null) ? null : effects, what, more);
  }

  #count() {
    this.canUndo = this.#history.canUndo;
    this.canRedo = this.#history.canRedo;
  }

  undo() {
    if (this.canUndo) this.#save(this.#history.undo(this.saved));
    this.#count();
  }

  redo() {
    if (this.canRedo) this.#save(this.#history.redo(this.saved));
    this.#count();
  }

  /** An AI agent, for example. That can be undone too. */
  changedOutside(before: Effects | null) {
    this.#history.add(before, 'outside');
    this.#count();
  }

  /** Another clip is open now. */
  forget() {
    this.#history.clear();
    this.#count();
    this.turn();
    this.compare = false;
  }

  /** The montage goes on with its next clip. */
  turn() {
    this.presets.chosen = null;
    this.keyPresets.chosen = null;
    this.movingKeys = false;
    this.movedKey = null;
    this.tried = null;
  }

  // ---- Recorded keys ----

  /** `null` as long as they are not known. */
  get recorded(): Recorded | null {
    return this.#recorded?.clipId === this.#app.clip?.id ? (this.#recorded?.keys ?? null) : null;
  }

  /** Only when they are shown. */
  readKeys(clipId: string) {
    if (this.#recorded?.clipId === clipId || this.#reading === clipId) return;
    this.#reading = clipId;
    api.clipKeys(clipId).then(
      (log) => {
        if (this.#reading === clipId) this.#recorded = { clipId, keys: log && { log, pressed: presses(log) } };
      },
      (e) => {
        if (this.#reading === clipId) this.#recorded = { clipId, keys: null };
        this.#app.fail(e);
      },
    ).finally(() => {
      if (this.#reading === clipId) this.#reading = '';
    });
  }
}
