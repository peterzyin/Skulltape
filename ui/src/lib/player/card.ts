// The sound card, once for all players: one clock, one volume.

export class SoundCard {
  // The tracks are 48 kHz: at the same rate, decoding does not resample.
  readonly audio = new AudioContext({ sampleRate: 48000 });
  readonly out = this.audio.createGain();
  #idle = 0;
  #players: (() => boolean)[] = [];

  constructor() {
    this.out.connect(this.audio.destination);
    // A sound card at rest can need two seconds to start, so it is woken before Play is pressed.
    for (const sign of ['focus', 'pointerdown']) addEventListener(sign, () => void this.audio.resume());
    addEventListener('blur', () => this.rest());
  }

  /** `isPlaying` keeps it awake. */
  join(isPlaying: () => boolean) {
    this.#players.push(isPlaying);
  }

  wake() {
    clearTimeout(this.#idle);
    void this.audio.resume();
  }

  /** Lets go of it soon, unless it is needed: it must not be kept busy during a match. */
  rest() {
    clearTimeout(this.#idle);
    this.#idle = window.setTimeout(() => {
      if (!document.hasFocus() && !this.#players.some((isPlaying) => isPlaying())) void this.audio.suspend();
    }, 1000);
  }
}
