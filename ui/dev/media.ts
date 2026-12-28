// Development only: gives the mock a library in the app's own layout, made by tests/demo_library.py
// (`npm run demo`) or copied from a real one: SKULLTAPE_DEMO_HOME. Footage is private, so files come
// from that folder only, and go only to this computer.
import { execFile } from 'node:child_process';
import { createReadStream, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, statSync } from 'node:fs';
import { dirname, extname, join, resolve, sep } from 'node:path';
import { Transform } from 'node:stream';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import type { Plugin } from 'vite';
import type { Clip } from '../src/lib/bindings/Clip.ts';
import type { Match } from '../src/lib/bindings/Match.ts';
import type { MatchGroup } from '../src/lib/bindings/MatchGroup.ts';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const home = resolve(process.env.SKULLTAPE_DEMO_HOME ?? join(repo, 'out', 'demo-library'));
const library = join(home, 'library');
/** What only the mock needs. */
const extras = join(home, 'mock');

const TYPES: Record<string, string> = {
  '.mp4': 'video/mp4',
  '.wav': 'audio/wav',
  '.jpg': 'image/jpeg',
  '.h264': 'video/h264',
};
const TRACKS = ['game', 'voice', 'mic'];

/** The real path of a file inside `root`, or null for anything else. */
function inside(root: string, path: string): string | null {
  try {
    const base = realpathSync(root);
    const file = realpathSync(resolve(base, path));
    return file.startsWith(base + sep) && statSync(file).isFile() ? file : null;
  } catch {
    return null;
  }
}

const list = (folder: string) => (existsSync(folder) ? readdirSync(folder) : []);

/** As the app reads it. The paths stay relative to the library, which is also how they are served. */
function groups(): MatchGroup[] {
  const read = <T>(...path: string[]) => JSON.parse(readFileSync(join(library, 'clips', ...path), 'utf8')) as T;
  return list(join(library, 'clips'))
    .filter((match) => existsSync(join(library, 'clips', match, 'match.json')))
    .map((match) => ({
      match: read<Match>(match, 'match.json'),
      clips: list(join(library, 'clips', match))
        .filter((file) => file.endsWith('.json') && file !== 'match.json')
        .map((file) => read<Clip>(match, file))
        .sort((a, b) => a.round - b.round),
    }))
    .sort((a, b) => b.match.startedAt - a.match.startedAt);
}

/** Those that come with Skulltape, in the order in which its code names them. */
function presets(): unknown {
  const types = join(repo, 'crates', 'types');
  const read = (code: string) =>
    [...readFileSync(join(types, 'src', code), 'utf8').matchAll(/include_str!\("(?:\.\.\/)+((?:key-)?presets\/[^"]+)"\)/g)]
      .map(([, file]) => JSON.parse(readFileSync(join(types, file), 'utf8')) as unknown);
  return { effects: read('effects.rs'), keys: read('effects/keys.rs') };
}

const made = new Map<string, Promise<unknown>>();

/** Runs FFmpeg once for these files, which get their real names only when they are complete. */
function make(files: string[], args: (parts: string[]) => string[]): Promise<unknown> {
  if (files.every(existsSync)) return Promise.resolve();
  const work =
    made.get(files[0]) ??
    run().catch((e) => {
      made.delete(files[0]);
      throw e;
    });
  made.set(files[0], work);
  return work;

  async function run() {
    mkdirSync(dirname(files[0]), { recursive: true });
    const parts = files.map((file) => file.replace(/(\.\w+)$/, '.part$1'));
    await promisify(execFile)(join(repo, 'runtime', 'ffmpeg.exe'), ['-v', 'error', '-y', ...args(parts)]);
    parts.forEach((part, i) => renameSync(part, files[i]));
  }
}

const PCM = ['-ar', '48000', '-ac', '2', '-c:a', 'pcm_s16le'];

/** Makes `tracks/<clip or round file>/game.wav`, the blurred seconds `motion/<clip file>/<second>-<frames>-<amount>.h264` and the test clip for sync.ts when they are asked for. */
async function prepare(path: string) {
  const [, video, track] = /^tracks\/(.+)\/(\w+)\.wav$/.exec(path) ?? [];
  if (video && TRACKS.includes(track)) {
    const source = inside(library, `${video}.mp4`);
    if (!source) return;
    const files = TRACKS.map((name) => join(extras, 'tracks', video, `${name}.wav`));
    // Stream 0 is the full mix.
    await make(files, (parts) => ['-i', source, ...parts.flatMap((part, i) => ['-map', `0:a:${i + 1}`, ...PCM, part])]);
    return;
  }
  const [, clip, second, frames, amount] = /^motion\/(.+)\/(\d+)-(\d+)-(\d+)\.h264$/.exec(path) ?? [];
  if (clip) {
    const source = inside(library, `${clip}.mp4`);
    if (!source) return;
    // Something like it: a mix of neighbours, more of them for more blur.
    const mix = `tmix=frames=${2 + Math.round(Number(amount) / 12)},scale=-2:540,tpad=stop=-1:stop_mode=clone`;
    await make([join(extras, path)], ([part]) => [
      '-ss', second, '-i', source, '-an', '-vf', mix, '-frames:v', frames,
      '-c:v', 'libx264', '-preset', 'superfast', '-bf', '0', '-g', '15', '-pix_fmt', 'yuv420p', '-x264-params', 'aud=1', '-f', 'h264', part,
    ]);
  } else if (path === 'silence.wav') {
    await make([join(extras, path)], ([part]) => ['-f', 'lavfi', '-i', 'anullsrc=r=48000:cl=stereo', '-t', '30', ...PCM, part]);
  } else if (/^sync\.(mp4|wav)$/.test(path)) {
    // White flashes and beeps at the same, uneven, moments.
    const on = (length: number) => [0.5, 1.3, 2.6, 3.2, 4.4].map((t) => `between(mod(t,5),${t},${t}+${length})`).join('+').replaceAll(',', '\\,');
    await make([join(extras, 'sync.mp4'), join(extras, 'sync.wav')], ([video, sound]) => [
      '-f', 'lavfi', '-i', `color=black:s=1920x1080:r=60:d=360,drawbox=c=white:t=fill:enable=${on(0.1)}`,
      '-f', 'lavfi', '-i', `aevalsrc=0.5*sin(2*PI*1000*t)*(${on(0.05)}):s=48000:d=360`,
      '-map', '0:v', '-c:v', 'libx264', '-preset', 'veryfast', '-g', '60', '-pix_fmt', 'yuv420p', video,
      '-map', '1:a', ...PCM, sound,
    ]);
  }
}

/** Lets through `bytesPerSecond`, to see how the player copes with a slow disk. */
function throttle(bytesPerSecond: number) {
  return new Transform({
    transform(chunk, _, done) {
      setTimeout(() => done(null, chunk), (chunk.length / bytesPerSecond) * 1000);
    },
  });
}

export function demoMedia(): Plugin {
  const roots: Record<string, string> = {
    clips: join(library, 'clips'),
    rounds: join(library, 'rounds'),
    mock: extras,
  };
  return {
    name: 'skulltape-demo-media',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use('/media/', async (req, res) => {
        const refuse = (status: number) => void res.writeHead(status).end();
        try {
          const host = (req.headers.host ?? '').replace(/:\d+$/, '');
          if (!['127.0.0.1', 'localhost'].includes(host)) return refuse(404);
          const url = new URL(req.url ?? '/', 'http://127.0.0.1');
          const [, name, ...rest] = url.pathname.split('/').map(decodeURIComponent);
          const path = rest.join('/');
          const json = (value: unknown) =>
            void res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify(value));
          if (name === 'presets.json') return json(presets());
          if (name === 'library.json') return existsSync(library) ? json(groups()) : refuse(404);

          if (name === 'mock') await prepare(path);
          const file = Object.hasOwn(roots, name) ? inside(roots[name], path) : null;
          if (!file || !TYPES[extname(file)]) return refuse(404);

          const size = statSync(file).size;
          const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
          const start = range ? Number(range[1]) : 0;
          const end = range?.[2] ? Math.min(Number(range[2]), size - 1) : size - 1;
          if (start > end) {
            res.writeHead(416, { 'Content-Range': `bytes */${size}` }).end();
            return;
          }
          res.writeHead(range ? 206 : 200, {
            'Content-Type': TYPES[extname(file)],
            'Content-Length': end - start + 1,
            'Accept-Ranges': 'bytes',
            'Cache-Control': 'no-store',
            ...(range && { 'Content-Range': `bytes ${start}-${end}/${size}` }),
          });
          const stream = createReadStream(file, { start, end });
          res.on('close', () => stream.destroy());
          const kbps = Number(url.searchParams.get('kbps'));
          (kbps ? stream.pipe(throttle(kbps * 125)) : stream).pipe(res);
        } catch (e) {
          server.config.logger.error(`demo media: ${e}`);
          if (!res.headersSent) refuse(500);
        }
      });
    },
  };
}
