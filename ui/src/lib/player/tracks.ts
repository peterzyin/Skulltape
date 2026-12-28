// The sound of a clip: one file per source, decoded into memory.
import type { Track } from '../bindings/Track';
import { isSilent, peaks } from './logic';

/** What the timeline draws of a track. */
export type TrackAudio = { track: Track; peaks: Float32Array; silent: boolean };
export type TrackFile = { track: Track; url: string };

/** More than a maximized window on a 4K screen has columns. */
const PEAKS = 8000;

export async function readTrack(audio: BaseAudioContext, { track, url }: TrackFile, signal?: AbortSignal): Promise<{ buffer: AudioBuffer; look: TrackAudio }> {
  const answer = await fetch(url, { signal });
  if (!answer.ok) throw new Error(`${answer.status} for ${url}`);
  const file = await answer.arrayBuffer();
  // Decoding cannot be cancelled, and takes twice the memory of the file.
  signal?.throwIfAborted();
  const buffer = await audio.decodeAudioData(file);
  const channels = Array.from({ length: buffer.numberOfChannels }, (_, i) => buffer.getChannelData(i));
  const loudest = peaks(channels, PEAKS);
  return { buffer, look: { track, peaks: loudest, silent: isSilent(loudest) } };
}
