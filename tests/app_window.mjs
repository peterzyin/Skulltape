// Drives the real app window with real mouse and key events, on a made-up library of its own.
//
//   node tests/app_window.mjs [--exe <skulltape.exe>] [--switches 60] [--shots <folder>] [--keep]
//
// --switches N opens N clips one after another and watches the memory (300 or more to judge a leak).
// --shots writes screenshots. Needs Node 22, Python, runtime/ and a build with the page inside:
//   npm --prefix ui run build
//   cargo build --release --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
// It never touches your own settings, clips or CS2: SKULLTAPE_HOME and SKULLTAPE_TARGETS point elsewhere.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('..', import.meta.url));
const option = (name, otherwise) => {
  const i = process.argv.indexOf(`--${name}`);
  return i < 0 ? otherwise : process.argv[i + 1];
};
const exe = resolve(option('exe', join(repo, 'src-tauri/target/release/skulltape.exe')));
const switches = Number(option('switches', 60));
const shots = option('shots');
const DEBUG_PORT = 9347;
/** The page has two players, for montages. The one that is not used holds no file. */
const VIDEO = `document.querySelector('video[src]')`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let failed = 0;
function check(ok, text) {
  console.log(ok ? 'ok    ' : 'FAIL  ', text);
  if (!ok) failed++;
}

/** Waits until `ask` gives something true, and returns it; `null` when it never does. */
async function until(ask, ms = 10_000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(60)) {
    const answer = await ask();
    if (answer) return answer;
  }
  return null;
}

const targets = async () => (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`).catch(() => null))?.json() ?? [];

/** One page of the app, over the DevTools protocol. */
class Page {
  static async open(isIt) {
    const target = await until(async () => (await targets()).find((t) => t.type === 'page' && isIt(t.url)), 20_000);
    if (!target) throw new Error('the window did not open');
    const page = new Page();
    page.socket = new WebSocket(target.webSocketDebuggerUrl);
    page.waiting = new Map();
    page.errors = [];
    page.next = 1;
    page.socket.onmessage = ({ data }) => {
      const m = JSON.parse(data);
      if (m.method === 'Runtime.exceptionThrown') page.errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
      if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') page.errors.push(`${m.params.entry.text} ${m.params.entry.url ?? ''}`);
      page.waiting.get(m.id)?.(m);
      page.waiting.delete(m.id);
    };
    await new Promise((ok, no) => ((page.socket.onopen = ok), (page.socket.onerror = no)));
    await page.send('Runtime.enable');
    await page.send('Log.enable');
    return page;
  }

  send(method, params = {}) {
    const id = this.next++;
    this.socket.send(JSON.stringify({ id, method, params }));
    return new Promise((ok, no) => this.waiting.set(id, (m) => (m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result))));
  }

  async run(expression) {
    const { result, exceptionDetails } = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  }

  /** The middle of the first element that fits, or null. `text` also has to be in it. */
  spot(selector, text = '') {
    return this.run(`(() => {
      const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.textContent.includes(${JSON.stringify(text)}) && e.getClientRects().length);
      if (!e) return null;
      e.scrollIntoView({ block: 'nearest' });
      const b = e.getBoundingClientRect();
      return { x: b.x + b.width / 2, y: b.y + b.height / 2, width: b.width, height: b.height };
    })()`);
  }

  async click(selector, text) {
    const at = await until(() => this.spot(selector, text), 5000);
    if (!at) throw new Error(`nothing to click: ${selector} ${text ?? ''}`);
    const { x, y } = at;
    await this.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    await this.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await this.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
    return at;
  }

  async drag(from, to) {
    const mouse = (type, { x, y }) => this.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: 1, clickCount: 1 });
    await mouse('mousePressed', from);
    for (const part of [0.3, 0.6, 1]) await mouse('mouseMoved', { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part });
    await mouse('mouseReleased', to);
  }

  async key(key, code, windowsVirtualKeyCode, modifiers = 0) {
    for (const type of ['rawKeyDown', 'keyUp']) await this.send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode, modifiers });
  }

  async shot(name) {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    const { data } = await this.send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(join(shots, `${name}.png`), Buffer.from(data, 'base64'));
  }
}

/** Private memory in MB of the app and every process below it. */
function memory(pid) {
  const list = JSON.parse(
    execFileSync('powershell', ['-NoProfile', '-Command', 'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,PrivatePageCount | ConvertTo-Json -Compress'], {
      maxBuffer: 2 ** 26,
    }).toString(),
  );
  const ours = new Set([pid]);
  for (let before = 0; before !== ours.size; ) {
    before = ours.size;
    for (const p of list) if (ours.has(p.ParentProcessId)) ours.add(p.ProcessId);
  }
  return Math.round(list.filter((p) => ours.has(p.ProcessId)).reduce((sum, p) => sum + p.PrivatePageCount, 0) / 2 ** 20);
}

const home = mkdtempSync(join(tmpdir(), 'skulltape-window-'));
let app;

async function main() {
  if (!existsSync(exe)) throw new Error(`${exe} is not there; see the top of this file`);
  console.log('making a library, about two minutes at first');
  const demo = join(home, 'demo');
  execFileSync('python', [join(repo, 'tests/demo_library.py'), demo], { stdio: 'inherit' });
  mkdirSync(join(home, 'cfg'));
  app = spawn(exe, [], {
    stdio: 'ignore',
    env: {
      ...process.env,
      SKULLTAPE_HOME: demo,
      SKULLTAPE_TARGETS: JSON.stringify({ game_exe: 'skulltape-no-game.exe', cfg_dir: join(home, 'cfg'), gsi_port: 0 }),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT}`,
    },
  });

  const page = await Page.open((url) => !url.includes('window='));
  const ready = () => until(() => page.run(`document.querySelectorAll('.timeline .playhead').length === 1`), 20_000);
  const videoTime = () => page.run(`${VIDEO}.currentTime`);
  const open = async (title) => {
    await page.click('[role=option]', title);
    await until(() => page.run(`!document.querySelector('.timeline .playhead')`), 1000);
    return ready();
  };

  check(await until(() => page.run(`document.querySelectorAll('[role=option]').length === 11`)), 'the list shows all 11 clips');
  check(await ready(), 'the newest clip opens by itself');

  // ---- Waveforms and markers
  await open('R14');
  const painted = await page.run(`[...document.querySelectorAll('.lanes canvas')].map((c) => {
    const { data } = c.getContext('2d').getImageData(0, 0, c.width, c.height);
    let rows = new Set();
    for (let i = 3; i < data.length; i += 4) if (data[i] > 40) rows.add(Math.floor(i / 4 / c.width));
    return rows.size / c.height;
  })`);
  check(painted.length === 3 && painted.every((p) => p > 0.4), `waveforms fill the lanes: ${painted.map((p) => Math.round(p * 100) + '%').join(', ')} of the height`);
  await page.shot('library');
  const kills = await page.run(`document.querySelectorAll('.kill').length`);
  check(kills === 5, `${kills} kill markers for an Ace`);
  // An opened clip plays; the times below need it to stand still.
  await page.run(`${VIDEO}.paused`) || (await page.key(' ', 'Space', 32));
  check(await until(() => page.run(`${VIDEO}.paused`)), 'space pauses');
  // Kills at 10.0, 15.0 and 23.9 s in a round of which the clip begins at 4 s.
  for (const [i, want] of [[0, 5], [2, 10], [4, 18.9]]) {
    await page.run(`document.querySelectorAll('.kill')[${i}].setAttribute('data-test', '${i}')`);
    const { width, height } = await page.click(`[data-test="${i}"]`);
    await sleep(500);
    const at = await videoTime();
    check(Math.abs(at - want) < 0.05, `marker ${i + 1} jumps to a second before its kill: ${at.toFixed(2)} s, wanted ${want}`);
    if (i === 0) check(width >= 24 && height >= 20, `markers are easy to hit: ${width} x ${height} px`);
  }

  // ---- Trim, tracks
  await page.click('[data-test="2"]');
  await sleep(300);
  await page.key('i', 'KeyI', 73);
  await page.click('[data-test="4"]');
  await sleep(300);
  await page.key('o', 'KeyO', 79);
  await page.click('.heads [role=switch], .heads button, .heads input[type=checkbox]');
  const aceFile = () => {
    const dir = join(demo, 'library/clips');
    for (const match of readdirSync(dir)) if (existsSync(join(dir, match, 'Mirage R14 Ace.json'))) return JSON.parse(readFileSync(join(dir, match, 'Mirage R14 Ace.json'), 'utf8'));
  };
  const saved = await until(() => {
    const clip = aceFile();
    return clip.trim && !clip.mix[0].on ? clip : null;
  });
  check(saved && Math.abs(saved.trim.startMs - 10000) < 50 && Math.abs(saved.trim.endMs - 18900) < 50, `trim and a muted track are saved: ${JSON.stringify(saved?.trim)}`);

  // ---- Keys
  await page.key('k', 'KeyK', 75);
  await page.click('.top [role=switch], .top button, .top input');
  check(await until(() => page.spot('.editor .block')), 'K opens the keys, and the switch puts them on the picture');
  await page.click('.presets button', 'Keycap');
  const from = await page.spot('.editor .block');
  await page.drag(from, { x: from.x - 90, y: from.y - 60 });
  const moved = await until(() => {
    const keys = aceFile().effects?.keys;
    return keys?.on && keys.x < 45 && keys.y < 78 ? keys : null;
  });
  check(moved?.depth > 0 && moved.font === 'inter', `a look and a drag are saved: ${moved?.x}, ${moved?.y}`);
  const fonts = await until(() => page.run(`[...document.fonts].filter((f) => f.family.includes('Keys') && f.status === 'loaded').length`));
  check(fonts > 0, 'the fonts of the keys load');
  await page.shot('keys');

  // ---- Export
  await page.key('e', 'KeyE', 69, 2);
  const exported = await until(() => existsSync(join(demo, 'library/exports')) && readdirSync(join(demo, 'library/exports')).find((f) => /\.mp4$/.test(f) && !/\.tmp/.test(f)), 30_000);
  check(exported === 'Mirage R14 Ace (effects).mp4', `an export lands in the exports folder: ${exported}`);

  // ---- Settings with unsaved changes keep the main window open
  await page.key(',', 'Comma', 188, 2);
  const settings = await Page.open((url) => url.includes('window=settings'));
  await until(() => settings.run(`document.querySelectorAll('nav button').length > 3`));
  await sleep(800);
  await settings.shot('settings-status');
  for (const section of ['Audio', 'Storage', 'Export', 'App']) {
    await settings.click('nav button', section);
    await sleep(200);
    await settings.shot(`settings-${section.toLowerCase()}`);
  }
  await settings.click('nav button', 'Clips');
  await settings.run(`(() => { const s = document.querySelector('#minKills'); s.value = 2; s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  await page.key('w', 'KeyW', 87, 2);
  const asks = await until(() => settings.run(`!!document.querySelector('dialog, [role=dialog]')`), 5000);
  await sleep(1500);
  check(asks && (await targets()).some((t) => !t.url.includes('window=') && t.url.includes('tauri')), 'closing the main window asks about unsaved settings and stays open');
  await settings.shot('settings-question');
  await settings.click('button', "Don't save");
  check(await until(async () => !(await targets()).some((t) => t.url.includes('window=settings'))), 'then the settings close without saving');

  // ---- Memory
  await page.send('Performance.enable');
  const samples = [];
  for (let n = 1; n <= switches; n++) {
    await page.run(`document.querySelectorAll('[role=option]').forEach((e, i) => e.toggleAttribute('data-next', i === ${n % 11}))`);
    await page.click('[data-next]');
    await until(() => page.run(`!document.querySelector('.timeline .playhead')`), 1000);
    if (!(await until(() => page.run(`!!document.querySelector('.timeline .playhead') && ${VIDEO}?.readyState >= 2`), 15_000))) {
      check(false, `clip ${n} did not load`);
      break;
    }
    await sleep(250);
    if (n % 20 === 0) {
      const { metrics } = await page.send('Performance.getMetrics');
      const heap = metrics.find((m) => m.name === 'JSHeapUsedSize').value / 2 ** 20;
      samples.push(memory(app.pid));
      console.log(`       after ${n} clips: ${samples.at(-1)} MB, page heap ${heap.toFixed(0)} MB`);
    }
  }
  if (samples.length >= 10) {
    const mean = (list) => list.reduce((a, b) => a + b) / list.length;
    const quarter = Math.floor(samples.length / 4);
    const second = mean(samples.slice(quarter, 2 * quarter));
    const last = mean(samples.slice(-quarter));
    check(last - second < 100, `memory levels off: ${second.toFixed(0)} MB in the second quarter, ${last.toFixed(0)} MB in the last`);
  }
  check(page.errors.length === 0, `no errors in the page ${page.errors.slice(0, 5).join(' | ')}`);
}

try {
  await main();
} catch (e) {
  check(false, e.stack);
} finally {
  // Only the one we started.
  if (app) execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' });
  await sleep(1500);
  if (process.argv.includes('--keep')) console.log('kept in', home);
  else rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
console.log(`${failed} failed`);
process.exit(failed ? 1 : 0);
