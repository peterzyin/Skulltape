// Plays a silent video together with one audio track per source. A video element cannot switch
// between the tracks of an MP4, so each track is decoded into memory and played by Web Audio, and a
// toggle is only a change of volume.
//
// The audio runs undisturbed at normal speed; the video follows it (see `correction`). Audio plays
// only while the picture really moves, so a stall silences it instead of letting it run ahead.
//
// In slow motion the tracks are made longer beforehand (retime.ts), so the audio still runs at normal speed.
// The video, and every time that this class takes or gives, stays in the time of the file.
//
// Nothing outside this class touches the video element.
import type { SlowSound } from '../bindings/SlowSound';
import type { Span } from '../bindings/Span';
import type { Track } from '../bindings/Track';
import type { TrackMix } from '../bindings/TrackMix';
import type { TimeMap } from '../effects/time';
import { SoundCard } from './card';
import { correction, playFrom, reachesEnd } from './logic';
import { retime } from './retime';
import { readTrack, type TrackAudio, type TrackFile } from './tracks';

type Source = { video: string; durationMs: number; tracks: TrackFile[] };

export type PlayerState = {
  phase: 'empty' | 'loading' | 'ready' | 'failed';
  playing: boolean;
  /** Playing, but the picture is waiting for data. */
  stalled: boolean;
  /** Of the picture, in its own pixels. */
  width: number;
  height: number;
  tracks: TrackAudio[];
  /** Tracks that could not be loaded. The rest still plays. */
  missing: Track[];
};

/** Audio that was started together. `origin` is the audio-clock time of the first sample. */
type Run = { origin: number; sources: { node: AudioBufferSourceNode; fade: GainNode }[] };

const TICK_MS = 20;
const STALL_MS = 120;
/** Play waits this long for a sound card that is still starting; then the picture goes first. */
const SOUND_CARD_MS = 500;
/** Time constant: a fade is over after about five of these. */
const FADE_S = 0.003;
/** The audio thread works one block of 10 ms ahead: a fade that starts now would begin with a jump. */
const SOON_S = 0.012;
/** Longer than the fade at the end of a run. */
const FREE_MS = 100;
/** The slowest that Chromium plays. */
const SLOWEST = 0.0625;
export const EMPTY: PlayerState = { phase: 'empty', playing: false, stalled: false, width: 0, height: 0, tracks: [], missing: [] };

export class Player {
  #video = document.createElement('video');
  #card: SoundCard;
  #audio: AudioContext;
  #gains: Record<Track, GainNode>;
  /** As in the files. */
  #recorded = new Map<Track, AudioBuffer>();
  /** As played: the same, or longer in slow motion. */
  #buffers = new Map<Track, AudioBuffer>();
  #time: TimeMap | null = null;
  #slowSound: SlowSound = 'slowed';
  #run: Run | null = null;

  #state = EMPTY;
  #onState: (state: PlayerState) => void;
  #onEnd: () => boolean;
  #load: AbortController | null = null;
  #durationMs = 0;
  #range: Span = { startMs: 0, endMs: 0 };

  /** Wanted position in seconds while a seek is under way. */
  #target: number | null = null;
  #seekingTo: number | null = null;
  #scrubbing = false;

  #timer = 0;
  /** When Play was asked for, until the picture is set moving. */
  #waitingSince: number | null = null;
  #lastTime = 0;
  #movedAt = 0;
  #driftMs = 0;

  /** `onEnd` is asked at the end of the range. If it says true, another player has gone on. */
  constructor(onState: (state: PlayerState) => void, card = new SoundCard(), onEnd = () => false) {
    this.#onState = onState;
    this.#onEnd = onEnd;
    this.#card = card;
    this.#audio = card.audio;
    card.join(() => this.#state.playing);
    const gain = () => {
      const node = this.#audio.createGain();
      node.connect(card.out);
      return node;
    };
    this.#gains = { game: gain(), voice: gain(), mic: gain() };

    this.#video.muted = true;
    this.#video.preload = 'auto';
    this.#video.disablePictureInPicture = true;
    this.#video.addEventListener('seeked', () => this.#seeked());
    this.#video.addEventListener('ended', () => this.#state.playing && !this.#onEnd() && this.pause());
    // Something else paused it, for example a media key. The event comes late: by then our own pause
    // may have been followed by a play. At the end of the file `ended` comes right after it.
    this.#video.addEventListener('pause', () => {
      if (this.#video.paused && !this.#video.ended && !this.#scrubbing && this.#waitingSince === null) this.pause();
    });
    this.#video.addEventListener('error', () => {
      if (this.#state.phase === 'ready') this.#fail();
    });
  }

  mount(parent: HTMLElement) {
    parent.prepend(this.#video);
  }

  /** Comes in front of the other one, which goes once the picture here is on the screen. */
  replace(other: Player) {
    const [front, back] = [this.#video.style, other.#video.style];
    Object.assign(front, { zIndex: '1', visibility: 'visible' });
    back.zIndex = '0';
    const hide = () => back.zIndex === '0' && (back.visibility = 'hidden');
    requestAnimationFrame(() => requestAnimationFrame(hide));
  }

  get state(): PlayerState {
    return this.#state;
  }

  get timeMs(): number {
    return (this.#target ?? this.#video.currentTime) * 1000;
  }

  /** Replaces what is loaded. Resolves when it can play, has failed, or was itself replaced. */
  async load(source: Source, poster: string | null): Promise<void> {
    this.unload();
    const load = (this.#load = new AbortController());
    this.#durationMs = source.durationMs;
    this.#range = { startMs: 0, endMs: source.durationMs };
    this.#set({ phase: 'loading' });

    if (poster) this.#video.poster = poster;
    this.#video.src = source.video;
    const video = this.#firstFrame(load.signal);
    const tracks: TrackAudio[] = [];
    const missing: Track[] = [];
    const audio = source.tracks.map(async (file) => {
      try {
        const { buffer, look } = await readTrack(this.#audio, file, load.signal);
        if (load.signal.aborted) return;
        this.#recorded.set(file.track, buffer);
        tracks.push(look);
      } catch {
        missing.push(file.track);
      }
    });
    const [ok] = await Promise.all([video, ...audio]);
    if (load.signal.aborted) return;
    if (!ok) return this.#fail();
    // The poster would cover the first frame until something plays.
    this.#video.removeAttribute('poster');
    this.#retime();
    this.#set({ phase: 'ready', width: this.#video.videoWidth, height: this.#video.videoHeight, tracks, missing });
  }

  /** Stops, cancels a load under way and frees the memory. */
  unload() {
    this.#load?.abort();
    this.#load = null;
    this.#silence();
    this.#stopClock();
    this.#forgetSound();
    this.#time = null;
    this.#target = this.#seekingTo = null;
    this.#scrubbing = false;
    this.#video.removeAttribute('src');
    this.#video.removeAttribute('poster');
    this.#video.load();
    this.#set(EMPTY);
  }

  play() {
    if (this.#state.phase !== 'ready' || this.#state.playing) return;
    const from = playFrom(this.timeMs, this.#range, this.#durationMs);
    if (from !== this.timeMs) this.seek(from);
    this.#set({ playing: true });
    if (!this.#scrubbing) this.#roll();
  }

  pause() {
    if (!this.#state.playing) return;
    this.#set({ playing: false, stalled: false });
    this.#halt();
  }

  toggle() {
    if (this.#state.playing) this.pause();
    else this.play();
  }

  seek(ms: number) {
    if (this.#state.phase !== 'ready') return;
    this.#target = Math.max(0, Math.min(ms, this.#durationMs)) / 1000;
    this.#silence();
    // While scrubbing, wishes arrive faster than frames: finish one seek, then go to the latest wish.
    if (this.#seekingTo === null) this.#applySeek();
  }

  /** Holds playback while the playhead is dragged. */
  startScrub() {
    this.#scrubbing = true;
    this.#halt();
  }

  endScrub() {
    this.#scrubbing = false;
    if (this.#state.playing) this.#roll();
  }

  /** Playback stops at its end; Play at the end starts over at its start. */
  setRange(range: Span | null) {
    this.#range = range ?? { startMs: 0, endMs: this.#durationMs };
  }

  /** Slow motion, until another file is loaded. Playing goes on from the same picture. */
  setTime(time: TimeMap | null, sound: SlowSound) {
    if (time === this.#time && (!time || sound === this.#slowSound)) return;
    this.#time = time;
    this.#slowSound = sound;
    this.#silence();
    this.#retime();
  }

  #retime() {
    const [time, sound] = [this.#time, this.#slowSound];
    this.#buffers = new Map(this.#recorded);
    if (!time) return;
    for (const [track, from] of this.#recorded) {
      const channels = retime(Array.from({ length: from.numberOfChannels }, (_, i) => from.getChannelData(i)), time, sound);
      if (!channels[0]?.length) continue;
      const buffer = this.#audio.createBuffer(channels.length, channels[0].length, from.sampleRate);
      channels.forEach((c, i) => buffer.copyToChannel(c, i));
      this.#buffers.set(track, buffer);
    }
  }

  setMix(mix: TrackMix[]) {
    for (const { track, on, gain } of mix) this.#ramp(this.#gains[track], on ? gain : 0);
  }

  /** 0 to 1, as the slider stands. Squared, because that is closer to how loud it sounds. */
  setVolume(volume: number) {
    this.#ramp(this.#card.out, volume * volume);
  }

  #set(change: Partial<PlayerState>) {
    this.#state = { ...this.#state, ...change };
    this.#onState(this.#state);
  }

  #fail() {
    this.#silence();
    this.#stopClock();
    this.#forgetSound();
    this.#set({ ...EMPTY, phase: 'failed' });
  }

  #forgetSound() {
    this.#recorded.clear();
    this.#buffers.clear();
  }

  #firstFrame(signal: AbortSignal): Promise<boolean> {
    return new Promise((resolve) => {
      this.#video.addEventListener('loadeddata', () => resolve(true), { once: true, signal });
      this.#video.addEventListener('error', () => resolve(false), { once: true, signal });
      signal.addEventListener('abort', () => resolve(false), { once: true });
    });
  }

  #applySeek() {
    this.#seekingTo = this.#target;
    this.#video.currentTime = this.#target!;
  }

  #seeked() {
    if (this.#seekingTo === null) return;
    if (this.#target !== this.#seekingTo) return this.#applySeek();
    this.#target = this.#seekingTo = null;
    this.#lastTime = this.#video.currentTime;
  }

  #roll() {
    this.#card.wake();
    this.#waitingSince = performance.now();
    clearInterval(this.#timer);
    this.#timer = window.setInterval(() => this.#tick(), TICK_MS);
    this.#tick();
  }

  /**
   * Sets the picture moving once the sound card runs: it needs a moment after a rest, and the first
   * sounds would be lost. The audio joins at the first tick that sees the picture move.
   */
  #startPicture(now: number) {
    if (this.#heardAt(now) === null && now - this.#waitingSince! < SOUND_CARD_MS) return;
    this.#waitingSince = null;
    this.#video.playbackRate = this.#speed();
    // Rejects when paused again before it began, which is fine.
    this.#video.play().catch(() => {});
    this.#lastTime = this.#video.currentTime;
    this.#movedAt = now;
  }

  #halt() {
    this.#silence();
    this.#stopClock();
    this.#video.pause();
  }

  #stopClock() {
    this.#waitingSince = null;
    clearInterval(this.#timer);
    this.#card.rest();
  }

  #tick() {
    if (this.#seekingTo !== null) return;
    const now = performance.now();
    if (this.#waitingSince !== null) return this.#startPicture(now);
    const time = this.#video.currentTime;
    const before = this.#lastTime;
    if (reachesEnd(before * 1000, time * 1000, this.#range, this.#durationMs)) {
      if (this.#onEnd()) return;
      this.seek(this.#range.endMs);
      this.pause();
      return;
    }
    if (time !== before) {
      this.#lastTime = time;
      this.#movedAt = now;
      if (this.#state.stalled) this.#set({ stalled: false });
      if (this.#run) this.#follow(time, now);
      else {
        this.#sound(time, now);
        this.#setRate(1);
      }
    } else if (now - this.#movedAt > STALL_MS) {
      this.#silence();
      if (!this.#state.stalled) this.#set({ stalled: true });
    }
  }

  /** The audio-clock time of the sample that leaves the speakers at `now`, or null if not known. */
  #heardAt(now: number): number | null {
    const { contextTime = 0, performanceTime = 0 } = this.#audio.getOutputTimestamp();
    // For the first 0.1 s after a resume it still reports the state before, or nothing.
    if (now - performanceTime > 100) return null;
    return contextTime + (now - performanceTime) / 1000;
  }

  /** How fast the picture should run until the next tick. */
  #speed() {
    return this.#time ? Math.max(SLOWEST, this.#time.speedFrom(this.#video.currentTime * 1000, TICK_MS)) : 1;
  }

  /** Starts all tracks so that what is heard matches the picture at `time`. */
  #sound(time: number, now: number) {
    const heard = this.#heardAt(now);
    if (heard === null) return;
    const origin = heard - (this.#time ? this.#time.toOutput(time * 1000) / 1000 : time);
    const start = this.#audio.currentTime + SOON_S;
    const offset = Math.max(0, start - origin);
    const sources = [...this.#buffers].map(([track, buffer]) => {
      const node = this.#audio.createBufferSource();
      const fade = this.#audio.createGain();
      node.buffer = buffer;
      node.connect(fade).connect(this.#gains[track]);
      fade.gain.value = 0;
      fade.gain.setTargetAtTime(1, start, FADE_S);
      node.start(start, offset);
      return { node, fade };
    });
    this.#run = { origin: start - offset, sources };
    this.#driftMs = 0;
  }

  #silence() {
    if (!this.#run) return;
    const from = this.#audio.currentTime + SOON_S;
    for (const { node, fade } of this.#run.sources) {
      fade.gain.setTargetAtTime(0, from, FADE_S);
      node.stop(from + 8 * FADE_S);
    }
    // Not on `ended`: that never comes while the sound card rests, and until then the graph would
    // hold on to the whole decoded track.
    const { sources } = this.#run;
    setTimeout(() => {
      for (const { node, fade } of sources) {
        node.disconnect();
        fade.disconnect();
        node.buffer = null;
      }
    }, FREE_MS);
    this.#run = null;
    this.#setRate(1);
  }

  #follow(time: number, now: number) {
    const heard = this.#heardAt(now);
    if (heard === null) return;
    const played = (heard - this.#run!.origin) * 1000;
    const drift = (this.#time ? this.#time.toSource(played) : played) - time * 1000;
    // Single readings jitter by a few ms.
    this.#driftMs += (drift - this.#driftMs) * 0.1;
    const { restart, videoRate } = correction(this.#driftMs);
    if (restart) {
      this.#silence();
      this.#sound(time, now);
    } else {
      this.#setRate(videoRate);
    }
  }

  /** `rate` is 1 but for a correction. */
  #setRate(rate: number) {
    const speed = this.#speed();
    // In steps, so that it is not set on every tick of a slow part.
    const wanted = Math.abs(speed - 1) < 1e-6 ? rate : Math.max(SLOWEST, Math.round((speed + rate - 1) * 200) / 200);
    if (this.#video.playbackRate !== wanted) this.#video.playbackRate = wanted;
  }

  #ramp(node: GainNode, value: number) {
    node.gain.setTargetAtTime(value, this.#audio.currentTime + SOON_S, FADE_S);
  }
}
