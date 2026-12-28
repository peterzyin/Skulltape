// What the window shows and what its buttons do. Components read from here and call these methods.
import { untrack } from 'svelte';
import * as api from './api';
import type { Clip } from './bindings/Clip';
import type { ClipPatch } from './bindings/ClipPatch';
import type { Effects } from './bindings/Effects';
import type { ExportResult } from './bindings/ExportResult';
import type { MatchGroup } from './bindings/MatchGroup';
import type { Montage } from './bindings/Montage';
import type { Playback } from './bindings/Playback';
import type { Settings } from './bindings/Settings';
import type { Span } from './bindings/Span';
import type { Status } from './bindings/Status';
import type { Track } from './bindings/Track';
import type { TrackMix } from './bindings/TrackMix';
import type { UpdateOffer } from './bindings/UpdateOffer';
import { colours } from './colours.svelte';
import { starts } from './effects/formulas';
import { Look } from './effects/look.svelte';
import { Motion } from './effects/motion.svelte';
import { effective, isPlain } from './effects/table';
import { timeMap, type TimeMap } from './effects/time';
import { clipTitle, sentence } from './format';
import { Layout } from './layout.svelte';
import { ALL, between, changes, killTimes, moveEnd, neighbour, readFilter, replaceClip, visible, withoutClips, type Filter } from './library';
import { placeAt } from './montage';
import { SoundCard } from './player/card';
import { nextKill, previousKill, recordedTracks, shownTracks, type Sound } from './player/logic';
import { EMPTY, Player, type PlayerState } from './player/player';
import { Reel } from './reel.svelte';
import { Saver } from './saver';
import { themeOf } from './theme';

/** The name of a clip or a montage while it is a text field. */
type Naming = { of: 'clip' | 'montage'; id: string; before: string; text: string };

type ExportJob = {
  /** Of the clip or the montage. */
  id: string;
  title: string;
  /** Every frame is made again. */
  drawn: boolean;
  /** MB, or `null` for the original quality. */
  limitMb: number | null;
  copy: boolean;
  phase: 'running' | 'cancelling' | 'done';
  /** 0 to 1 */
  progress: number;
  file: string;
  bytes: number;
};

/** One of the two players. The other one gets the next clip of a montage ready. */
type Deck = {
  player: Player;
  /** The file in it, empty for none. */
  file: string;
  loading: Promise<Playback> | null;
};

/** The player's clock may end a little before the file does, and a montage must not wait for that. */
const TAIL_MS = 20;

const UNPLAYABLE = 'This video cannot be played. The file may have been moved, deleted or damaged.';

export class App {
  status = $state.raw<Status | null>(null);
  settings = $state.raw<Settings | null>(null);
  /** A newer version that can be installed now. */
  update = $state.raw<UpdateOffer | null>(null);
  /** "Run setup again" in the settings window. */
  setupAgain = $state(false);
  setup = $derived(this.settings !== null && (this.setupAgain || !this.settings.onboarded));
  #all = $state.raw<MatchGroup[] | null>(null);
  /** Deleted for the user, but still on disk as long as it can be undone. */
  deleted = $state.raw<{ clips: Clip[]; montage?: Montage } | null>(null);
  /** What the user is asked about before it is deleted. */
  asking = $state.raw<{ clips: Clip[]; montage?: Montage } | null>(null);
  /** Nothing else that can be undone was done since. */
  #deletedLast = $state(false);
  undoDeleteFirst = $derived(this.deleted !== null && this.#deletedLast);
  /** `null` until the library has been read. */
  groups = $derived(this.#all && this.deleted?.clips.length ? withoutClips(this.#all, new Set(this.deleted.clips.map((c) => c.id))) : this.#all);
  #byId = $derived(new Map(this.groups?.flatMap((g) => g.clips).map((c) => [c.id, c])));
  libraryError = $state('');
  /** Something the user asked for did not work. */
  error = $state('');

  #filter = $state.raw(readFilter(localStorage.getItem('filter')));
  selectedId = $state<string | null>(null);
  /** The open montage, if one is open. */
  reel = new Reel(this);
  /** What plays: in a montage, the clip under the playhead as it is there. */
  clip = $derived.by((): Clip | null => (this.reel.montage ? this.reel.clip : (this.find(this.selectedId) ?? null)));
  shown = $derived(visible(this.groups ?? [], this.filter));
  /** Clips chosen together in the list, if there are several. */
  picked = $state.raw<ReadonlySet<string>>(new Set());

  /** What is open in the player: the clip's file, or the full round while extending. */
  playback = $state.raw<Playback | null>(null);
  openError = $state('');
  playerState = $state.raw(EMPTY);
  timeMs = $state(0);
  volume = $state(Number(localStorage.getItem('volume') ?? 1));
  muted = $state(false);
  fullscreen = $state(false);

  /** New start and end in the full round while extending, else `null`. */
  extending = $state.raw<Span | null>(null);
  savingRange = $state(false);
  naming = $state<Naming | null>(null);
  /** The part to keep: the new range while extending, else the clip's trim. */
  range = $derived<Span>(this.extending ?? this.clip?.trim ?? { startMs: 0, endMs: this.playback?.durationMs ?? 0 });
  kills = $derived(this.clip && this.playback ? killTimes(this.clip, this.playback.startedAt) : []);
  /** The playhead and the length of the whole timeline. */
  now = $derived.by(() => (this.reel.montage ? this.reel.now : this.timeMs));
  totalMs = $derived.by(() => (this.reel.montage ? this.reel.totalMs : (this.playback?.durationMs ?? this.clip?.durationMs ?? 0)));

  recorded = $derived(recordedTracks(this.settings));
  /** Those with a lane in the timeline. */
  tracks = $derived.by((): Track[] => {
    const { blocks } = this.reel;
    const known = blocks.length ? blocks.flatMap((b) => this.reel.sound(b.clip) ?? []) : this.playerState.phase === 'ready' ? [this.playerState] : [];
    if (known.length && known.length >= blocks.length) return (this.#lanes = shownTracks(known));
    // Until everything is loaded, nobody knows what it has: the lanes that are there stay.
    return shownTracks([...known, { tracks: [], missing: this.#lanes ?? this.recorded }]);
  });
  #lanes: Track[] | null = null;

  layout = new Layout();
  job = $state.raw<ExportJob | null>(null);
  /** Effects and presets. */
  look = new Look(this);
  motion = new Motion(this);

  /** What slow motion depends on, as JSON: other changes must not make it again. */
  #slow = $derived.by(() => (this.clip && this.playback && !this.extending ? this.#slowOf(this.clip, this.playback, this.look.shown) : ''));
  /** Slow motion in the player, `null` where time runs as recorded. */
  time = $derived.by(() => this.#timeOf(this.#slow));

  #slowOf(clip: Clip, playback: Playback, look: Effects | null): string {
    if (!look?.slow.on) return '';
    const effects = effective(look);
    const times = killTimes(clip, playback.startedAt);
    const range = clip.trim ?? { startMs: 0, endMs: playback.durationMs };
    const kills = starts(effects, clip.kills.map((k, i) => ({ time: times[i], headshot: k.headshot })), range);
    return JSON.stringify([clip.id, playback.startedAt, playback.durationMs, effects.slow, kills]);
  }

  /** The last few, because both players must get the very same one for a clip. */
  #times = new Map<string, TimeMap | null>();

  #timeOf(slow: string): TimeMap | null {
    if (!slow) return null;
    let time = this.#times.get(slow);
    if (time === undefined) {
      const [, , durationMs, values, kills] = JSON.parse(slow);
      time = timeMap(values, kills, durationMs);
      if (this.#times.size >= 8) this.#times.delete(this.#times.keys().next().value!);
      this.#times.set(slow, time);
    }
    return time;
  }

  get filter() {
    return this.#filter;
  }

  set filter(filter: Filter) {
    this.#filter = filter;
    localStorage.setItem('filter', JSON.stringify(filter));
  }

  // Made in `start`, because the settings and about windows need no player.
  #decks!: [Deck, Deck];
  #front = 0;

  get #deck() {
    return this.#decks[this.#front];
  }

  get #spare() {
    return this.#decks[1 - this.#front];
  }

  get #player() {
    return this.#deck.player;
  }

  #saver = new Saver((id, patch) => api.patchClip(id, patch).catch((e) => this.fail(e)));
  #opening = 0;
  #deleteTimer = 0;

  /** For the main window, once, before anything is shown. */
  async start() {
    const card = new SoundCard();
    const deck = (i: number): Deck => ({
      player: new Player(
        (s) => i === this.#front && this.#hear(s),
        card,
        () => i === this.#front && this.#goOn(),
      ),
      file: '',
      loading: null,
    });
    this.#decks = [deck(0), deck(1)];
    this.#player.setVolume(this.volume);
    api.win.onClose(() => this.#mayClose());
    this.#readSetupWish();
    addEventListener('storage', () => this.#readSetupWish());
    void api.onSettingsChanged((s) => this.#use(s));
    void api.onStatus((s) => (this.status = s));
    void api.onUpdate((u) => (this.update = u));
    void api.onLibraryChanged(() => this.loadLibrary());
    void api.onOpenClip((id) => this.show(id));
    void api.onExportProgress(({ clipId, done }) => {
      if (this.job?.id === clipId && this.job.phase === 'running') this.job = { ...this.job, progress: done };
    });
    $effect.root(() => {
      this.motion.start();
      this.reel.start(card.audio);
      $effect(() => this.#lookAhead());
      $effect(() => {
        const { time } = this;
        const sound = this.look.shown?.slow.sound ?? 'slowed';
        // The sound is made again each time, so not at every step of a drag.
        const timer = setTimeout(() => this.#player.setTime(time, sound), 150);
        return () => clearTimeout(timer);
      });
    });
    api.getStatus().then((s) => (this.status ??= s), (e) => this.fail(e));
    api.getSettings().then((s) => this.#use(s), (e) => this.fail(e));
    api.getUpdate().then((u) => (this.update ??= u), (e) => this.fail(e));
    api.updateFailed().then((why) => why && this.fail(why), (e) => this.fail(e));
    await this.loadLibrary();
    const wanted = await api.requestedClip().catch(() => null);
    if (wanted) await this.show(wanted);
  }

  #hear(state: PlayerState) {
    this.playerState = state;
    this.timeMs = this.#player.timeMs;
    if (state.phase === 'ready' && this.clip && !this.extending) this.reel.keepSound(this.clip.file, state);
    if (state.playing) this.#followTime();
  }

  find(id: string | null): Clip | undefined {
    return id === null ? undefined : this.#byId.get(id);
  }

  #use(settings: Settings) {
    this.settings = settings;
    colours.show(themeOf(settings));
  }

  /** Left by the settings window, which may be open without this one. */
  #readSetupWish() {
    if (!localStorage.getItem('run-setup')) return;
    localStorage.removeItem('run-setup');
    this.#player.pause();
    this.setupAgain = true;
  }

  /** The settings window closes with this one, so it gets to ask about unsaved changes first. */
  async #mayClose(): Promise<boolean> {
    // An error, or no answer, must not keep the window open.
    const patience = new Promise<boolean>((r) => setTimeout(() => r(true), 3000));
    if (!(await Promise.race([api.closeSettings().catch(() => true), patience]))) return false;
    await this.finish();
    return true;
  }

  /** Carries out what still waits: edits, and a deletion that can no longer be undone. */
  async finish() {
    this.endNaming();
    // A backend that hangs must not keep the window open.
    const patience = new Promise((r) => setTimeout(r, 1500));
    await Promise.race([Promise.all([this.#saver.flush(), this.reel.flush().then(() => this.#deleteNow())]), patience]);
  }

  fail(error: unknown) {
    this.error = sentence(error);
  }

  #reading = 0;

  async loadLibrary() {
    const reading = ++this.#reading;
    this.libraryError = '';
    let before: Clip | null;
    try {
      const [groups, montages] = await Promise.all([api.listLibrary(), api.listMontages()]);
      // A later reading is under way and knows more.
      if (reading !== this.#reading) return;
      before = this.clip;
      this.#all = groups.map((g) => ({ ...g, clips: g.clips.map((c) => this.#saver.apply(c)) }));
      this.reel.read(montages);
    } catch (e) {
      if (reading === this.#reading) this.libraryError = sentence(e);
      return;
    }
    if (this.clip) {
      if (before) this.#follow(before, this.clip);
      return;
    }
    // The clip under the playhead is gone, but others of the montage are there.
    if (this.reel.blocks.length) return void this.openMontage(this.reel.openId!);
    this.close();
    const first = neighbour(this.shown, null, 0);
    if (first) void this.open(first.id, false);
  }

  /** Something outside this window, such as an AI agent, may have changed the open clip. */
  #follow(before: Clip, now: Clip) {
    const { file, trim, mix, effects } = changes(before, now);
    if (effects && !this.reel.montage) this.look.changedOutside(before.effects);
    if (mix) this.#player.setMix(now.mix);
    // The player shows the full round then, which stays as it is.
    if (this.extending) return;
    if (file) return void (this.reel.montage ? this.#goTo(this.reel.partId!, this.range.startMs) : this.open(now.id, this.playerState.playing));
    if (trim) this.#setRange();
    if (trim || mix || effects) this.#outdateJob();
  }

  /** Opens a clip that something outside asked for, also when the list hides it. */
  async show(id: string) {
    if (this.deleted?.clips.some((c) => c.id === id)) return void (await this.undoDelete());
    const known = () => this.groups?.some((g) => g.clips.some((c) => c.id === id));
    if (!known()) await this.loadLibrary();
    if (!known()) {
      if (!this.libraryError) this.fail('this clip no longer exists');
      return;
    }
    if (!this.shown.some((g) => g.clips.some((c) => c.id === id))) this.filter = ALL;
    if (this.selectedId !== id || this.extending) await this.open(id, false);
  }

  // ---- The open clip ----

  close() {
    this.endNaming();
    this.#opening++;
    this.#going++;
    this.#empty(this.#deck);
    this.#empty(this.#spare);
    this.reel.open(null);
    this.look.forget();
    this.playback = null;
    this.openError = '';
    this.selectedId = null;
    this.extending = null;
  }

  async open(id: string, play: boolean) {
    this.endNaming();
    void this.#saver.flush();
    void this.reel.flush();
    if (id !== this.selectedId) this.look.forget();
    this.reel.open(null);
    this.selectedId = id;
    this.picked = new Set();
    this.extending = null;
    if (this.job?.phase === 'done') this.job = null;
    await this.#show(() => api.openClip(id), play);
  }

  /** Opens what is `step` places further down the list. From clip to clip it goes on playing if it was. */
  async step(step: number) {
    const montages = this.reel.all.map((m) => m.id);
    const at = this.reel.openId ? montages.indexOf(this.reel.openId) : montages.length + this.shown.flatMap((g) => g.clips).findIndex((c) => c.id === this.selectedId);
    if (montages[at + step] && at + step !== at) return this.openMontage(montages[at + step]);
    const next = neighbour(this.shown, this.selectedId, step);
    if (next && next.id !== this.selectedId) await this.open(next.id, this.playerState.playing || this.#playNext);
  }

  /** Playing was asked for, but the clip is still loading. */
  #playNext = false;

  /** With `at`, it begins there and not at the start of its trim. */
  async #show(open: () => Promise<Playback>, play: boolean, at: number | null = null) {
    const opening = ++this.#opening;
    this.#going++;
    this.#playNext = play;
    this.#empty(this.#deck);
    this.#empty(this.#spare);
    this.playback = null;
    this.openError = '';
    try {
      // Holding an arrow key runs through the list: open only the clip it stops at.
      await new Promise((r) => setTimeout(r, 80));
      if (opening !== this.#opening) return;
      const playback = await open();
      if (opening !== this.#opening) return;
      this.playback = playback;
      this.#player.setMix(this.clip!.mix);
      await this.#load(this.#player, playback, this.clip!.thumbnail && api.fileUrl(this.clip!.thumbnail));
      if (opening !== this.#opening) return;
      if (this.playerState.phase === 'failed') {
        this.openError = UNPLAYABLE;
        return;
      }
      Object.assign(this.#deck, { file: playback.video, loading: Promise.resolve(playback) });
      this.#setRange();
      if (at !== null || this.extending || this.clip!.trim) this.seek(at ?? this.range.startMs);
      if (this.#playNext) this.#player.play();
      this.#playNext = false;
    } catch (e) {
      if (opening === this.#opening) this.openError = sentence(e);
    }
  }

  #load(player: Player, playback: Playback, poster: string | null = null) {
    const tracks = playback.tracks.map((t) => ({ track: t.track, url: api.fileUrl(t.file) }));
    return player.load({ video: api.fileUrl(playback.video), durationMs: playback.durationMs, tracks }, poster);
  }

  #empty(deck: Deck) {
    Object.assign(deck, { file: '', loading: null });
    deck.player.unload();
  }

  retry() {
    if (this.reel.partId !== null) void this.#goTo(this.reel.partId, this.reel.block?.span.startMs ?? 0);
    else if (this.selectedId) void this.open(this.selectedId, false);
  }

  /** Changes the clip itself, also while a montage is open. */
  edit(patch: ClipPatch, id = this.clip?.id) {
    const clip = this.find(id ?? null);
    if (!clip) return;
    this.#all = replaceClip(this.#all!, { ...clip, ...patch });
    this.#saver.add(clip.id, patch);
  }

  /** Makes the name of what is open a text field. */
  startNaming() {
    const { montage } = this.reel;
    const what = montage ?? this.clip;
    if (!what || this.extending) return;
    const before = what.name ?? '';
    this.naming = { of: montage ? 'montage' : 'clip', id: what.id, before, text: before };
  }

  /** Also when something else opens or the window closes, so that nothing typed is lost. */
  endNaming(keep = true) {
    const { naming } = this;
    this.naming = null;
    const name = naming?.text.trim();
    if (!naming || !keep || name === naming.before) return;
    if (naming.of === 'montage') this.reel.rename(naming.id, name!);
    else this.edit({ name: name || null }, naming.id);
  }

  /** Of what plays: the clip, or the clip in its montage. `more` while a drag goes on. */
  editEffects(effects: Effects | null, what = 'effects', more = false) {
    if (this.reel.montage) this.reel.edit({ effects }, what, more);
    else this.edit({ effects });
    this.#outdateJob();
  }

  /** What a lane shows. In a montage it stands for all clips. */
  mixOf(track: Track): TrackMix {
    const of = (mix?: TrackMix[]) => mix?.find((m) => m.track === track) ?? { track, on: true, gain: 1 };
    const now = of(this.clip?.mix);
    return this.reel.montage ? { ...now, on: this.reel.blocks.some((b) => of(b.part.mix).on) } : now;
  }

  /** `id` is one clip of the montage, otherwise it is for all. */
  setTrack(track: Track, change: { on?: boolean; gain?: number }, id: number | null = null) {
    if (this.reel.montage) this.reel.setTrack(track, change, id);
    else if (this.clip) this.edit({ mix: this.clip.mix.map((m) => (m.track === track ? { ...m, ...change } : m)) });
    if (this.clip) this.#player.setMix(this.clip.mix);
    this.#outdateJob();
  }

  /** Nothing was recorded there, so there is nothing to set. Only CS2 has a lane then. */
  isSilent(track: Track) {
    const silent = (sound?: Sound) => sound?.tracks.find((t) => t.track === track)?.silent ?? false;
    const { blocks } = this.reel;
    return blocks.length ? blocks.every((b) => silent(this.reel.sound(b.clip))) : silent(this.playerState);
  }

  canToggle(track: Track) {
    return this.clip !== null && this.tracks.includes(track) && !this.isSilent(track);
  }

  toggleTrack(track: Track) {
    this.setTrack(track, { on: !this.mixOf(track).on });
  }

  // ---- Montages ----

  /** Begins at a clip and a moment of its file, or at the start. */
  async openMontage(id: string, place?: { partId: number; ms: number }) {
    this.endNaming();
    void this.#saver.flush();
    if (id !== this.reel.openId) void this.reel.flush();
    this.look.forget();
    this.selectedId = null;
    this.picked = new Set();
    this.extending = null;
    if (this.job?.phase === 'done') this.job = null;
    this.reel.open(id);
    if (place) this.reel.partId = place.partId;
    const clip = this.reel.clip;
    if (clip) await this.#show(() => api.openClip(clip.id), false, place?.ms ?? null);
  }

  /** Puts clips into the open montage, or makes one of them and the clip that is open. */
  async add(clips: Clip[], gap?: number) {
    if (!clips.length || this.extending) return;
    if (this.reel.montage) {
      this.reel.add(clips, gap);
      this.#outdateJob();
      return;
    }
    const open = this.clip;
    if (!open || clips.some((c) => c.id === open.id)) return this.newMontage(clips);
    const { timeMs } = this;
    const before = gap === 0;
    await this.newMontage(before ? [...clips, open] : [open, ...clips], { partId: before ? clips.length + 1 : 1, ms: timeMs });
  }

  async newMontage(clips: Clip[], place?: { partId: number; ms: number }) {
    try {
      const { id } = await this.reel.create(clips);
      await this.openMontage(id, place);
    } catch (e) {
      this.fail(e);
    }
  }

  /** After the clips of a montage changed: the one that played may be gone. */
  #rejoin(before: number) {
    const { blocks, block, heading } = this.reel;
    // On the way to a clip that is still loading.
    const goal = heading && blocks.find((b) => b.part.id === heading.id);
    if (goal) return void this.#goTo(heading.id, Math.max(goal.span.startMs, Math.min(goal.span.endMs, heading.ms)));
    this.#going++;
    this.reel.heading = null;
    if (!block) {
      const at = blocks[Math.min(before, blocks.length - 1)];
      if (at) void this.#goTo(at.part.id, at.span.startMs);
      return;
    }
    this.#player.setMix(block.part.mix);
    this.#setRange();
    if (this.timeMs < block.span.startMs || this.timeMs > block.span.endMs) this.seek(block.span.startMs);
  }

  /** Any change to the clips of the open montage. */
  arrange(change: () => void) {
    const before = this.reel.index;
    change();
    this.#outdateJob();
    this.#rejoin(before);
  }

  /** Goes up with each wish to be somewhere else in the montage. */
  #going = 0;

  /** To a moment of a clip in the montage. The picture stays as it is until that clip is ready. */
  async #goTo(id: number, ms: number, play = this.playerState.playing): Promise<void> {
    const going = ++this.#going;
    const { blocks } = this.reel;
    const at = blocks.findIndex((b) => b.part.id === id);
    if (at < 0) return;
    const block = blocks[at];
    // Nothing is left to play there.
    if (play && ms > block.span.endMs - 50 && blocks[at + 1]) return this.#goTo(blocks[at + 1].part.id, blocks[at + 1].span.startMs, true);
    if (id === this.reel.partId && this.playback?.video === block.clip.file) {
      this.reel.heading = null;
      this.#player.seek(ms);
      this.timeMs = this.#player.timeMs;
      this.motion.aim();
      if (play) this.#player.play();
      return;
    }
    this.reel.heading = { id, ms };
    let playback: Playback;
    try {
      playback = await this.#ready(block.clip);
    } catch (e) {
      if (going !== this.#going) return;
      this.#turnTo(id);
      this.#empty(this.#deck);
      this.playback = null;
      this.openError = sentence(e);
      return;
    }
    if (going !== this.#going) return;
    const before = this.#player;
    this.#front = 1 - this.#front;
    this.#turnTo(id);
    this.playback = playback;
    this.openError = '';
    this.#dress(this.#player, this.clip!, playback);
    if (Math.abs(this.#player.timeMs - ms) > 1) this.#player.seek(ms);
    this.#player.replace(before);
    before.pause();
    this.#hear(this.#player.state);
    if (play) this.#player.play();
  }

  #turnTo(id: number) {
    this.reel.partId = id;
    this.reel.heading = null;
    this.look.turn();
  }

  /** Loads a clip into the other player. */
  #ready(clip: Clip): Promise<Playback> {
    const deck = this.#spare;
    if (deck.file === clip.file && deck.loading) return deck.loading;
    deck.file = clip.file;
    const load = async () => {
      const mine = () => {
        if (deck.loading !== loading) throw 'cancelled';
      };
      const playback = await api.openClip(clip.id);
      mine();
      await this.#load(deck.player, playback);
      mine();
      if (deck.player.state.phase === 'failed') throw UNPLAYABLE;
      this.reel.keepSound(clip.file, deck.player.state);
      return playback;
    };
    const loading = load();
    deck.loading = loading;
    loading.catch(() => {
      if (deck.loading === loading) Object.assign(deck, { file: '', loading: null });
    });
    return loading;
  }

  /** Sound, slow motion and end as they are set for this clip. */
  #dress(player: Player, clip: Clip, playback: Playback) {
    const look = this.look.compare || isPlain(clip.effects) ? null : clip.effects;
    player.setMix(clip.mix);
    player.setTime(this.#timeOf(this.#slowOf(clip, playback, look)), look?.slow.sound ?? 'slowed');
    player.setRange(this.#stop(clip.trim, playback.durationMs));
  }

  /** Gets the next clip of the montage ready at its start. */
  #lookAhead() {
    const { next, heading } = this.reel;
    if (!next || heading || this.playerState.phase !== 'ready') return;
    const { compare } = this.look;
    const { clip, part, span } = next;
    untrack(() => {
      const deck = this.#spare;
      this.#ready(clip).then(
        (playback) => {
          if (deck !== this.#spare || deck.file !== clip.file || this.reel.next !== next || compare !== this.look.compare) return;
          this.#dress(deck.player, { ...clip, trim: part.trim, mix: part.mix, effects: part.effects }, playback);
          deck.player.seek(span.startMs);
        },
        // It is said when it is its turn.
        () => {},
      );
    });
  }

  /** The end of a clip was reached. True if the montage goes on. */
  #goOn(): boolean {
    const { next } = this.reel;
    if (!next || this.reel.heading) return false;
    this.#player.pause();
    void this.#goTo(next.part.id, next.span.startMs, true);
    return true;
  }

  #stop(trim: Span | null, durationMs: number): Span {
    const range = trim ?? { startMs: 0, endMs: durationMs };
    return this.reel.montage ? { ...range, endMs: Math.min(range.endMs, durationMs - TAIL_MS) } : range;
  }

  #setRange() {
    this.#player.setRange(this.#stop(this.range, this.playback?.durationMs ?? this.range.endMs));
  }

  // ---- Playing ----

  mount(parent: HTMLElement) {
    for (const { player } of this.#decks) player.mount(parent);
  }

  pause() {
    this.#player.pause();
  }

  togglePlay() {
    if (this.playerState.phase === 'loading') this.#playNext = !this.#playNext;
    else if (this.reel.montage && !this.playerState.playing) this.#playOn();
    else this.#player.toggle();
  }

  /** From the end of a clip on with the next one, and from the end of the montage over again. */
  #playOn() {
    const { block, blocks, next } = this.reel;
    if (block && this.timeMs < block.span.endMs - 50) return this.#player.play();
    const from = next ?? blocks[0];
    if (from) void this.#goTo(from.part.id, from.span.startMs, true);
  }

  /** To a moment of the whole timeline. */
  seekTo(ms: number) {
    if (!this.reel.montage) return this.seek(ms);
    const place = placeAt(this.reel.blocks, ms);
    if (place) void this.#goTo(place.block.part.id, place.ms);
  }

  seek(ms: number) {
    this.#player.seek(ms);
    this.timeMs = this.#player.timeMs;
    this.motion.aim();
  }

  startScrub() {
    for (const { player } of this.#decks) player.startScrub();
  }

  endScrub() {
    for (const { player } of this.#decks) player.endScrub();
  }

  jump(direction: -1 | 1) {
    const { montage, kills } = this.reel;
    const all = montage ? kills.map((k) => k.time) : this.kills;
    const to = direction < 0 ? previousKill(this.now, all) : nextKill(this.now, all);
    if (to !== null) this.seekTo(to);
    else if (direction < 0) this.seekTo(montage ? 0 : this.range.startMs);
  }

  setVolume(volume: number) {
    this.volume = volume;
    this.muted = false;
    localStorage.setItem('volume', String(volume));
    this.#player.setVolume(volume);
  }

  toggleMute() {
    this.muted = !this.muted;
    this.#player.setVolume(this.muted ? 0 : this.volume);
  }

  setFullscreen(on: boolean) {
    if (on === this.fullscreen || (on && !this.playback)) return;
    this.endNaming();
    this.fullscreen = on;
    api.win.setFullscreen(on).catch(() => {});
  }

  #following = false;

  #followTime() {
    // The state changes more than once while playing, but one loop is enough.
    if (this.#following) return;
    this.#following = true;
    const next = () => {
      this.timeMs = this.#player.timeMs;
      this.#following = this.playerState.playing;
      if (this.#following) requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  }

  // ---- Trim and extend ----

  /** Moves the start or the end of a clip in the montage, and shows the picture there. */
  movePart(id: number, end: 'startMs' | 'endMs', toMs: number, more = false) {
    for (const { player } of this.#decks) player.pause();
    const at = this.reel.trim(id, end, toMs, more);
    this.#outdateJob();
    if (at === null) return;
    if (id === this.reel.partId) this.#setRange();
    void this.#goTo(id, at, false);
  }

  /** Moves the start or the end, and shows the picture there. */
  moveRange(end: 'startMs' | 'endMs', toMs: number) {
    if (this.reel.partId !== null) return this.movePart(this.reel.partId, end, toMs);
    if (!this.playback || !this.clip) return;
    const { durationMs } = this.playback;
    this.#player.pause();
    const range = moveEnd(this.range, end, toMs, durationMs, this.extending ? 1000 : 500);
    if (this.extending) {
      this.extending = range;
    } else {
      this.edit({ trim: range.startMs === 0 && range.endMs === durationMs ? null : range });
      this.#outdateJob();
    }
    this.#player.setRange(range);
    this.seek(range[end]);
  }

  resetTrim() {
    if (this.reel.montage) this.reel.edit({ trim: null }, 'untrim');
    else this.edit({ trim: null });
    this.#setRange();
    this.#outdateJob();
  }

  async extend() {
    const clip = this.clip;
    if (!clip?.roundFile || clip.roundStartedAt === null) return;
    this.endNaming();
    const startMs = Math.max(0, clip.startedAt - clip.roundStartedAt);
    this.extending = { startMs, endMs: Math.min(clip.roundDurationMs ?? Infinity, startMs + clip.durationMs) };
    await this.#show(() => api.openRound(clip.id), false);
  }

  async cancelExtend() {
    if (!this.extending || this.savingRange || !this.selectedId) return;
    await this.open(this.selectedId, false);
  }

  async saveRange() {
    const clip = this.clip;
    if (!clip || !this.extending || this.savingRange) return;
    this.savingRange = true;
    this.#player.pause();
    try {
      await this.reel.flush();
      const changed = await api.recutClip(clip.id, this.extending);
      this.#all = replaceClip(this.#all!, changed);
      // Trims in montages moved with it.
      this.reel.read(await api.listMontages());
      if (this.selectedId === clip.id) await this.open(clip.id, false);
    } catch (e) {
      this.fail(e);
    } finally {
      this.savingRange = false;
    }
  }

  // ---- Files ----

  /** Copies at this size, now and from now on. */
  shareAt(limitMb: number) {
    if (this.settings && this.settings.shareLimitMb !== limitMb) {
      this.settings = { ...this.settings, shareLimitMb: limitMb };
      api.setSettings(this.settings).catch((e) => this.fail(e));
    }
    void this.export(limitMb, true);
  }

  async export(limitMb: number | null, copy: boolean) {
    const { clip } = this;
    const { montage } = this.reel;
    if (montage) return this.exportMontage(montage, limitMb, copy);
    if (!clip || !this.playback || this.openError || this.extending) return;
    await this.exportClip(clip, limitMb, copy);
  }

  async exportMontage(montage: Montage, limitMb: number | null, copy: boolean) {
    await this.#export(montage.id, montage.name, true, limitMb, copy, () => api.exportMontage({ montage, limitMb, copy }));
  }

  async exportClip(clip: Clip, limitMb: number | null, copy: boolean) {
    await this.#exportClip(clip, clipTitle(clip), limitMb, copy);
  }

  /** Each into a file of its own, one after another. */
  async exportEach(clips: Clip[]) {
    for (const [i, clip] of clips.entries()) {
      if (!(await this.#exportClip(clip, `${clipTitle(clip)}, ${i + 1} of ${clips.length}`, null, false))) return;
    }
  }

  #exportClip({ id: clipId, mix, trim, effects }: Clip, title: string, limitMb: number | null, copy: boolean) {
    return this.#export(clipId, title, !isPlain(effects), limitMb, copy, async () => {
      // The backend names the file, and may not know a new name yet.
      await this.#saver.flush();
      return api.exportClip({ clipId, limitMb, mix, trim, effects, copy });
    });
  }

  /** True if the file is there. */
  async #export(id: string, title: string, drawn: boolean, limitMb: number | null, copy: boolean, run: () => Promise<ExportResult>): Promise<boolean> {
    if (this.jobRunning) return false;
    this.error = '';
    this.job = { id, title, drawn, limitMb, copy, phase: 'running', progress: 0, file: '', bytes: 0 };
    try {
      const result = await run();
      this.job = { ...this.job, phase: 'done', progress: 1, ...result };
      return true;
    } catch (e) {
      if (this.job.phase !== 'cancelling') this.fail(e);
      this.job = null;
      return false;
    }
  }

  get jobRunning() {
    return this.job !== null && this.job.phase !== 'done';
  }

  cancelExport() {
    if (this.job?.phase !== 'running') return;
    this.job = { ...this.job, phase: 'cancelling' };
    api.cancelExport(this.job.id).catch((e) => this.fail(e));
  }

  /** After an edit: "Copied" would be wrong once the clip looks, sounds or starts differently. */
  #outdateJob() {
    this.#deletedLast = false;
    if (this.job?.phase === 'done') this.job = null;
  }

  /** Several at once are easy to hit by mistake, so they are asked about. */
  askDelete(clips: Clip[]) {
    if (clips.length > 1) this.asking = { clips };
    else void this.delete(clips);
  }

  /** Takes clips away at once, but deletes the files only after a while, so that it can be undone. */
  async delete(clips = this.clip ? [this.clip] : []) {
    if (!clips.length) return;
    void this.#deleteNow();
    const gone = new Set(clips.map((c) => c.id));
    const open = this.selectedId;
    const left = (step: 1 | -1) => {
      for (let i = step; ; i += step) {
        const next = neighbour(this.shown, open, i);
        if (!next || !gone.has(next.id)) return next;
      }
    };
    const next = open !== null && gone.has(open) ? (left(1) ?? left(-1)) : undefined;
    if (open !== null && gone.has(open)) this.close();
    const before = this.reel.index;
    this.#takeAway({ clips });
    this.picked = new Set();
    if (next) await this.open(next.id, false);
    else if (before >= 0) this.#leftOver(before);
  }

  /** The clips in it stay. */
  async deleteMontage(montage: Montage) {
    void this.#deleteNow();
    await this.reel.flush();
    if (montage.id !== this.reel.openId) return this.#takeAway({ clips: [], montage });
    this.close();
    this.#takeAway({ clips: [], montage });
    const first = neighbour(this.shown, null, 0);
    if (first) await this.open(first.id, false);
  }

  #takeAway(deleted: NonNullable<App['deleted']>) {
    this.deleted = deleted;
    this.#deletedLast = true;
    this.#deleteTimer = window.setTimeout(() => void this.#deleteNow(), 10_000);
  }

  /** Clips of the open montage were deleted, perhaps all of them. */
  #leftOver(before: number) {
    if (this.job?.phase === 'done') this.job = null;
    if (this.reel.blocks.length) return this.#rejoin(before);
    this.close();
    const first = neighbour(this.shown, null, 0);
    if (first) void this.open(first.id, false);
  }

  async undoDelete() {
    const { deleted } = this;
    if (!deleted) return;
    clearTimeout(this.#deleteTimer);
    this.deleted = null;
    if (deleted.montage) await this.openMontage(deleted.montage.id);
    else if (!this.reel.montage) await this.open(deleted.clips[0].id, false);
  }

  async #deleteNow() {
    clearTimeout(this.#deleteTimer);
    const { deleted } = this;
    if (!deleted) return;
    const ids = new Set(deleted.clips.map((c) => c.id));
    ids.forEach((id) => this.#saver.forget(id));
    this.#all = withoutClips(this.#all!, ids);
    if (ids.size) this.reel.forgetClips(ids);
    this.deleted = null;
    try {
      if (deleted.montage) await this.reel.delete(deleted.montage.id);
      for (const id of ids) await api.deleteClip(id);
    } catch (e) {
      this.fail(e);
      await this.loadLibrary();
    }
  }

  // ---- Several clips in the list ----

  pickedClips = $derived.by(() => this.shown.flatMap((g) => g.clips).filter((c) => this.picked.has(c.id)));

  /** Ctrl and a click adds a clip or takes it away, Shift takes all up to it. */
  pick(id: string, range: boolean) {
    const from = this.selectedId;
    if (range) {
      this.picked = new Set(between(this.shown, from, id));
      return;
    }
    const picked = new Set(this.picked.size || from === null ? this.picked : [from]);
    if (!picked.delete(id)) picked.add(id);
    this.picked = picked;
  }

  pickAll() {
    this.picked = new Set(this.shown.flatMap((g) => g.clips.map((c) => c.id)));
  }

  /** Runs a command whose only result can be an error. */
  do(work: Promise<void>) {
    work.catch((e) => this.fail(e));
  }

  installUpdate() {
    this.error = '';
    this.do(api.installUpdate());
  }

  async quit() {
    if (await this.#mayClose()) this.do(api.quit());
  }
}

export const app = new App();
