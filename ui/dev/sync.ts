// Measures what a viewer gets, not what the player believes: when each beep of the test clip leaves
// the audio device, which part of the video is on the display? Its white flash should begin just
// then. The dev server makes the clip. A click is a jump between two samples that the 1 kHz test
// tone cannot make.
import { DEFAULTS } from '../src/lib/effects/table';
import { TimeMap } from '../src/lib/effects/time';
import { Player, type PlayerState } from '../src/lib/player/player';

const FLASHES = Array.from({ length: 72 }, (_, i) => [0.5, 1.3, 2.6, 3.2, 4.4].map((t) => i * 5 + t)).flat();
const MAX_STEP = 0.5 * 2 * Math.PI * (1000 / 48000) * 1.1;

const TAP = `registerProcessor('tap', class extends AudioWorkletProcessor {
  constructor() { super(); this.quiet = 1e9; this.start = 0; this.on = false; this.last = 0; }
  process([input]) {
    const x = input[0]; if (!x) return true;
    for (let i = 0; i < x.length; i++) {
      const step = Math.abs(x[i] - this.last); this.last = x[i];
      if (step > ${MAX_STEP}) this.port.postMessage({ click: step });
      if (Math.abs(x[i]) > 0.002) {
        if (!this.on) { this.on = true; this.start = currentFrame + i; }
        this.quiet = 0;
      } else if (++this.quiet > 240 && this.on) {
        this.on = false;
        this.port.postMessage({ start: this.start / sampleRate, length: (currentFrame + i - 240 - this.start) / sampleRate });
      }
    }
    return true;
  }
})`;

let offsets: number[] = [];
let clicks = 0;
let partial = 0;
/** The latest frames: when each appeared, and its place in the video. */
let frames: { shown: number; media: number }[] = [];
let wrong = 0;
let state: PlayerState;
let speedAt = (_: number) => 1;

// The player keeps its audio graph to itself, so listen at the only way out.
const connect = AudioNode.prototype.connect as (this: AudioNode, to: AudioNode) => AudioNode;
let tapped: Promise<void> | undefined;
AudioNode.prototype.connect = function (this: AudioNode, to: AudioNode) {
  if (to instanceof AudioDestinationNode) tapped = tap(this);
  return connect.call(this, to);
} as typeof AudioNode.prototype.connect;

async function tap(source: AudioNode) {
  const audio = source.context as AudioContext;
  await audio.audioWorklet.addModule(URL.createObjectURL(new Blob([TAP], { type: 'text/javascript' })));
  const node = new AudioWorkletNode(audio, 'tap');
  source.connect(node);
  node.port.onmessage = ({ data }) => {
    if (data.click) return void clicks++;
    if (data.length < 0.045) return void partial++; // Playback began or ended inside this beep.
    const out = audio.getOutputTimestamp();
    const heard = out.performanceTime! + (data.start - out.contextTime!) * 1000;
    // The frame that belongs to it may still be on its way to the screen.
    setTimeout(() => {
      const frame = frames.findLast((f) => f.shown <= heard);
      if (!frame || heard - frame.shown > 100) return void partial++;
      // The video has just jumped: this is the last sound from before, already on its way out.
      const before = frames.findLast((f) => f.shown < frame.shown);
      if (before && Math.abs(frame.media - before.media) > 0.1) return void partial++;
      const at = frame.media + ((heard - frame.shown) / 1000) * speedAt(frame.media);
      const nearest = FLASHES.map((t) => (at - t) * 1000).sort((a, b) => Math.abs(a) - Math.abs(b))[0];
      offsets.push(nearest);
      if (Math.abs(nearest) > 50) console.log(`beep heard at ${at.toFixed(3)} of the video`);
    }, 300);
  };
}

const stage = document.querySelector<HTMLElement>('#stage')!;
const out = document.querySelector('#out')!;
const player = new Player((s) => (state = s));
player.mount(stage);
const video = stage.querySelector('video')!;
const canvas = new OffscreenCanvas(2, 2).getContext('2d', { willReadFrequently: true })!;

function frame(_: number, { mediaTime, expectedDisplayTime }: VideoFrameCallbackMetadata) {
  frames = [...frames.slice(-60), { shown: expectedDisplayTime, media: mediaTime }];
  // The frame must show what its time stamp says.
  canvas.drawImage(video, 0, 0, 2, 2);
  const white = canvas.getImageData(0, 0, 1, 1).data[0] > 128;
  if (white !== FLASHES.some((t) => mediaTime > t - 0.001 && mediaTime < t + 0.101)) wrong++;
  video.requestVideoFrameCallback(frame);
}
video.requestVideoFrameCallback(frame);

const wait = (s: number) => new Promise((r) => setTimeout(r, s * 1000));

/** `?only=slow` runs those with this in their name. */
const only = new URLSearchParams(location.search).get('only') ?? '';

async function scenario(name: string, run: () => Promise<void>) {
  if (!name.includes(only)) return;
  offsets = [];
  clicks = partial = wrong = 0;
  const { droppedVideoFrames: dropped } = video.getVideoPlaybackQuality();
  await run();
  await wait(0.5);
  const sorted = [...offsets].sort((a, b) => a - b);
  const ms = (v: number) => (v === undefined ? '-' : v.toFixed(1)).padStart(6);
  const lost = video.getVideoPlaybackQuality().droppedVideoFrames - dropped;
  out.textContent += `${name.padEnd(34)} beeps ${String(sorted.length).padStart(3)} (+${partial} cut)   offset ms: min ${ms(sorted[0])}  median ${ms(sorted[sorted.length >> 1])}  max ${ms(sorted.at(-1)!)}   clicks ${clicks}   frames dropped ${lost}, wrong ${wrong}\n`;
}

async function open(query = '', url = '/media/mock/sync.wav') {
  const video = `/media/mock/sync.mp4${query}`;
  await player.load({ video, durationMs: 360_000, tracks: [{ track: 'game', url }] }, null);
}

/** A minute of the test tone without a pause: any gap or jump the player causes is then heard. */
function toneUrl(): string {
  const samples = 48_000 * 60;
  const view = new DataView(new ArrayBuffer(44 + samples * 2));
  const header = [0x52494646, 36 + samples * 2, 0x57415645, 0x666d7420, 16, 0x00010001, 48_000, 96_000, 0x00100002, 0x64617461, samples * 2];
  header.forEach((word, i) => view.setUint32(i * 4, word, ![0, 2, 3, 9].includes(i)));
  for (let i = 0; i < samples; i++) view.setInt16(44 + i * 2, 16_383 * Math.sin((2 * Math.PI * 1000 * i) / 48_000), true);
  return URL.createObjectURL(new Blob([view.buffer], { type: 'audio/wav' }));
}

document.querySelector('#run')!.addEventListener('click', async () => {
  const long = Number(new URLSearchParams(location.search).get('long') ?? 60);
  out.textContent = 'positive: sound after picture\n';
  await open();
  await tapped;
  await scenario('play from the start', async () => {
    player.play();
    await wait(10);
  });
  await scenario('play after a rest, 5 times', async () => {
    for (let i = 0; i < 5; i++) {
      player.pause();
      player.seek(0);
      await wait(2);
      player.play();
      await wait(1.8);
    }
  });
  await scenario('pause and play, 12 times', async () => {
    for (let i = 0; i < 12; i++) {
      player.pause();
      await wait(0.3);
      player.play();
      await wait(1.7);
    }
  });
  await scenario('seek while playing, 12 times', async () => {
    for (let i = 0; i < 12; i++) {
      player.seek(((i * 37) % 300) * 1000 + 900);
      await wait(2);
    }
  });
  await scenario('scrub, 6 times', async () => {
    for (let i = 0; i < 6; i++) {
      player.startScrub();
      for (let k = 0; k < 40; k++) {
        player.seek(20_000 + i * 5000 + k * 130);
        await wait(0.016);
      }
      player.endScrub();
      await wait(2.5);
    }
  });
  await scenario('busy page: 80 ms of work, often', async () => {
    const busy = setInterval(() => {
      const end = performance.now() + 80;
      while (performance.now() < end);
    }, 200);
    await wait(10);
    clearInterval(busy);
  });
  await scenario(`${long} s without a break`, async () => {
    player.seek(900);
    await wait(long);
  });
  // Every flash falls into one of these, at a fifth of the speed or on the way there.
  const slow = new TimeMap({ ...DEFAULTS.slow, speed: 20, beforeMs: 300, holdMs: 300, easeMs: 400 }, FLASHES.map((t) => t * 1000), 360_000);
  speedAt = (s) => slow.speedFrom(s * 1000, 5);
  player.setTime(slow, 'slowed');
  await scenario('slow motion', async () => {
    player.seek(10_000);
    player.play();
    await wait(20);
  });
  await scenario('slow motion: seek, 8 times', async () => {
    player.play();
    for (let i = 0; i < 8; i++) {
      player.seek(20_000 + i * 5000 + 900);
      await wait(3);
    }
  });
  player.setTime(null, 'slowed');
  speedAt = () => 1;
  await open('', toneUrl());
  await scenario('steady tone: toggles and volume', async () => {
    player.play();
    await wait(1);
    for (let i = 0; i < 200; i++) {
      player.setMix([{ track: 'game', on: i % 2 === 0, gain: 1 }]);
      await wait(0.031);
    }
    for (let i = 0; i < 200; i++) {
      player.setMix([{ track: 'game', on: true, gain: (i % 20) / 20 }]);
      await wait(0.016);
    }
    player.setMix([{ track: 'game', on: true, gain: 1 }]);
  });
  await scenario('steady tone: pause, seek, scrub', async () => {
    for (let i = 0; i < 40; i++) {
      player.pause();
      await wait(0.137);
      player.play();
      await wait(0.311);
      player.seek(1000 + i * 1000);
      await wait(0.273);
      player.startScrub();
      player.seek(3000 + i * 1000);
      player.endScrub();
      await wait(0.351);
    }
  });
  // The clip is small, so the server hands it out more slowly than it plays.
  await open('?kbps=30');
  let stalls = 0;
  await scenario('stalls: a slow disk', async () => {
    player.play();
    let stalled = false;
    for (let i = 0; i < 1000; i++) {
      if (state.stalled && !stalled) stalls++;
      stalled = state.stalled;
      await wait(0.02);
    }
  });
  out.textContent += `${stalls} stalls seen\n`;
  player.unload();
  out.textContent += 'done\n';
});
