// Draws the frames of motion blur over the player's video. It has no clock of its own: it is told the time of the
// video, and shows the frame that belongs there. Frames are decoded a little ahead, from the last keyframe
// after a jump.
import type { MotionPart } from '../bindings/MotionPart';
import { codec, frameAt, frames, lastBefore, partAt, type Coded } from './parts';

/** Frames decoded before they are needed. */
const AHEAD = 6;
/** A decoder that fails this often will not work at all. */
const PATIENCE = 3;
/** A gap this long means a jump, not playing on. */
const FAR = 30;

type File = { codec: string; frames: Coded[] };

export class Strip {
  #canvas: HTMLCanvasElement;
  #draw: CanvasRenderingContext2D;
  #url: (path: string) => string;
  #parts: MotionPart[] = [];
  /** Number of the first frame of each part. Frames are counted through the whole clip. */
  #first: number[] = [];
  #files = new Map<string, File | 'loading' | 'broken'>();

  #decoder: VideoDecoder | null = null;
  #codec = '';
  #failures = 0;
  /** What the decoder got since it last began: from here up to `#fed`. */
  #from = 0;
  #fed = 0;
  #frames = new Map<number, VideoFrame>();
  /** The last one that came out and is gone again. */
  #passed = -1;

  #wanted: number | null = null;
  #shown: number | null = null;

  constructor(canvas: HTMLCanvasElement, url: (path: string) => string) {
    this.#canvas = canvas;
    this.#draw = canvas.getContext('2d', { alpha: false })!;
    this.#url = url;
    canvas.hidden = true;
  }

  setParts(parts: MotionPart[]) {
    if (parts === this.#parts) return;
    this.#parts = parts;
    let count = 0;
    this.#first = parts.map((p) => (count += p.times.length) - p.times.length);
    const files = new Set(parts.map((p) => p.file));
    for (const file of this.#files.keys()) if (!files.has(file)) this.#files.delete(file);
    // The numbers mean other frames now.
    this.#reset();
    this.#wanted = this.#shown = null;
  }

  /** Shows what belongs to this moment, or nothing where the video itself is right or the part is missing. */
  show(ms: number, playing: boolean, ready: ReadonlySet<string>) {
    const at = partAt(this.#parts, ms);
    const file = this.#parts[at]?.file;
    if (!file || !ready.has(file) || this.#files.get(file) === 'broken' || this.#failures >= PATIENCE) return this.hide();
    const first = this.#first[at];
    const before = playing && this.#shown !== null ? this.#shown - first : null;
    this.#wanted = first + frameAt(this.#parts[at], ms, before);
    this.#go(ready);
  }

  hide() {
    this.#wanted = this.#shown = null;
    this.#canvas.hidden = true;
  }

  close() {
    this.hide();
    this.#reset();
    if (this.#decoder?.state !== 'closed') this.#decoder?.close();
    this.#decoder = null;
    this.#files.clear();
  }

  #ready: ReadonlySet<string> = new Set();

  #go(ready = this.#ready) {
    this.#ready = ready;
    const wanted = this.#wanted;
    if (wanted === null) return;
    // The next one is asked for in time.
    this.#file(this.#partOf(wanted) + 1);
    const frame = this.#frames.get(wanted);
    if (frame) this.#paint(wanted, frame);
    if (wanted === this.#shown || this.#restart(wanted)) this.#feed(wanted + AHEAD);
  }

  #paint(number: number, frame: VideoFrame) {
    if (number !== this.#shown) {
      const { displayWidth: width, displayHeight: height } = frame;
      if (this.#canvas.width !== width || this.#canvas.height !== height) Object.assign(this.#canvas, { width, height });
      this.#draw.drawImage(frame, 0, 0);
      this.#shown = number;
    }
    this.#canvas.hidden = false;
    this.#passed = Math.max(this.#passed, number - 1);
    for (const [old, frame] of this.#frames) {
      if (old < number) {
        frame.close();
        this.#frames.delete(old);
      }
    }
  }

  #partOf(number: number): number {
    return lastBefore(this.#first, number, (first) => first);
  }

  /** What is in the file of a part, as soon as it is loaded. */
  #file(index: number): File | null {
    const path = this.#parts[index]?.file;
    if (!path || !this.#ready.has(path)) return null;
    const known = this.#files.get(path);
    if (known) return typeof known === 'string' ? null : known;
    this.#files.set(path, 'loading');
    void this.#load(path, this.#parts[index].times.length).then((file) => {
      if (this.#files.get(path) !== 'loading') return;
      this.#files.set(path, file);
      this.#go();
    });
    return null;
  }

  async #load(path: string, count: number): Promise<File | 'broken'> {
    try {
      const answer = await fetch(this.#url(path));
      if (!answer.ok) throw new Error(String(answer.status));
      const bytes = new Uint8Array(await answer.arrayBuffer());
      const file = { codec: codec(bytes) ?? '', frames: frames(bytes) };
      if (file.frames.length !== count || !file.frames[0]?.key) throw new Error(`${file.frames.length} frames instead of ${count}`);
      return file;
    } catch (e) {
      console.warn(`motion blur: ${path}: ${e}`);
      return 'broken';
    }
  }

  /** Makes sure that `wanted` comes out of the decoder. False if its file is not there yet. */
  #restart(wanted: number): boolean {
    const decoding = this.#decoder?.state === 'configured' && wanted >= this.#from && wanted < this.#fed + FAR;
    if (decoding && (wanted > this.#passed || this.#frames.has(wanted))) return true;
    const part = this.#partOf(wanted);
    const file = this.#file(part);
    if (!file) return false;
    let key = wanted - this.#first[part];
    while (key > 0 && !file.frames[key].key) key--;
    this.#reset();
    this.#from = this.#fed = this.#first[part] + key;
    return this.#configure(file.codec);
  }

  #configure(name: string): boolean {
    try {
      if (!this.#decoder || this.#decoder.state === 'closed') {
        const decoder: VideoDecoder = new VideoDecoder({
          output: (frame) => this.#decoded(frame, decoder),
          error: (e) => this.#fail(e),
        });
        this.#decoder = decoder;
      }
      // Small enough for the processor. The graphics card would only lend a few frames at a time.
      this.#decoder.configure({ codec: name, optimizeForLatency: true, hardwareAcceleration: 'prefer-software' });
      this.#codec = name;
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  #fail(e: unknown) {
    this.#failures++;
    console.warn(`motion blur: ${e}`);
    this.#reset();
    this.#decoder = null;
    this.hide();
  }

  #feed(until: number) {
    while (this.#fed <= until && this.#decoder?.state === 'configured') {
      const part = this.#partOf(this.#fed);
      const file = this.#file(part);
      const next = file?.frames[this.#fed - this.#first[part]];
      if (!file || !next) return;
      if (file.codec !== this.#codec && !this.#configure(file.codec)) return;
      this.#decoder.decode(new EncodedVideoChunk({ type: next.key ? 'key' : 'delta', timestamp: this.#fed, data: next.data }));
      this.#fed++;
    }
  }

  #decoded(frame: VideoFrame, decoder: VideoDecoder) {
    const number = frame.timestamp;
    if (decoder !== this.#decoder) return frame.close();
    if (this.#wanted === null || number < this.#wanted) {
      this.#passed = Math.max(this.#passed, number);
      return frame.close();
    }
    this.#failures = 0;
    this.#frames.get(number)?.close();
    this.#frames.set(number, frame);
    if (number === this.#wanted) this.#paint(number, frame);
  }

  /** The decoder and its frames. The picture on the screen stays. */
  #reset() {
    if (this.#decoder?.state === 'configured') this.#decoder.reset();
    for (const frame of this.#frames.values()) frame.close();
    this.#frames.clear();
    this.#from = this.#fed = 0;
    this.#passed = -1;
  }
}
