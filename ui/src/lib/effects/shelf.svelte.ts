// The presets of one kind, those of Skulltape and the user's own: which one is in use, and what can be done with them.
import * as api from '../api';
import type { App } from '../app.svelte';
import type { Effects } from '../bindings/Effects';
import type { Preset } from '../bindings/Preset';
import { named } from './presets';

export class Shelf {
  all = $state.raw<Preset[]>([]);
  /** Name of the preset chosen last for this clip: the one to update. */
  chosen = $state<string | null>(null);

  #app: App;
  readonly kind: api.PresetKind;
  #current: () => Effects;
  #match: (all: Preset[], chosen: string | null) => Preset | null;
  /** Puts one on the open clip. */
  use: (preset: Preset) => void;

  constructor(app: App, kind: api.PresetKind, of: { current: () => Effects; match: (all: Preset[], chosen: string | null) => Preset | null; use: (preset: Preset) => void }) {
    this.#app = app;
    this.kind = kind;
    this.#current = of.current;
    this.#match = of.match;
    this.use = (preset) => {
      this.chosen = preset.name;
      of.use(preset);
    };
  }

  /** The one that looks as the clip does. */
  used = $derived.by(() => this.#match(this.all, this.chosen));
  /** The user's own preset that Update and Delete mean. */
  own = $derived.by(() => {
    const own = this.used ?? this.all.find((p) => p.name === this.chosen);
    return own && !own.builtIn ? own : null;
  });

  /** Again each time the panel or the list opens: the user may have put a file into the folder. */
  read() {
    api.listPresets(this.kind).then((all) => (this.all = all), (e) => this.#app.fail(e));
  }

  /** Throws a sentence for the user. */
  async save(name: string) {
    this.all = await api.savePreset(this.kind, name, this.#current());
    this.chosen = named(this.all, name)?.name ?? null;
  }

  async remove(name: string) {
    try {
      this.all = await api.deletePreset(this.kind, name);
      if (this.chosen === name) this.chosen = null;
    } catch (e) {
      this.#app.fail(e);
    }
  }

  async import() {
    try {
      const preset = await api.importPreset(this.kind);
      if (!preset) return;
      this.all = await api.listPresets(this.kind);
      this.use(preset);
    } catch (e) {
      this.#app.fail(e);
    }
  }
}
