"""Drives the real skulltape-rec.exe with a fake game and a fake voice app, and checks what it recorded.

Opens small windows and plays quiet tones for about a minute. Needs numpy, a filled runtime folder
(scripts/setup.ps1) and the stand-in: cargo build --release -p skulltape-recorder --example standin
Usage: python live.py [case ...]     (default: all)
"""
import concurrent.futures as cf, ctypes, json, msvcrt, os, pathlib, shutil, subprocess, sys, tempfile, threading, time
import numpy as np

REPO = pathlib.Path(__file__).resolve().parents[3]
RUNTIME = REPO / "runtime"
TARGET = REPO / os.environ.get("CARGO_TARGET_DIR", "target")
FPS, RATE = 60, 48000
NO_WINDOW = subprocess.CREATE_NO_WINDOW
failures = []


def say(text):
    print(f"{threading.current_thread().name:8} {text}", flush=True)


def check(ok, text):
    say(("ok    " if ok else "FAIL  ") + text)
    if not ok:
        failures.append(text)


def now():
    return time.time() * 1000


def launch(stderr, runtime=RUNTIME):
    # Started from a folder that is not its own, as the app does.
    return subprocess.Popen([runtime / "skulltape-rec.exe"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr,
                            creationflags=NO_WINDOW, cwd=os.environ["SYSTEMROOT"])


def start_line(out, game, **config):
    return json.dumps(dict(cmd="start", out_dir=str(out), window=f"{game}:Window Class:{game}.exe", game_exe=f"{game}.exe",
                           voice_exes=[f"{game}-voice.exe"], mic_device=None, width=1920, height=1080, fps=FPS,
                           bitrate_kbps=30000, max_bitrate_kbps=50000, encoder="auto", stretch=False) | config)


class Recorder:
    """One recorder process, and every event it sent so far with the time it arrived."""

    def __init__(self, *first_lines, **options):
        self.events, self.asked = [], now()
        self.stderr = tempfile.TemporaryFile()
        self.p = launch(self.stderr, **options)
        self.changed = threading.Condition()
        self.reader = threading.Thread(target=self._read)
        self.reader.start()
        self.write(*first_lines)

    def _read(self):
        for line in self.p.stdout:
            with self.changed:
                self.events.append((now(), json.loads(line)))  # anything but an event is an error
                self.changed.notify_all()

    def write(self, *lines):
        self.p.stdin.write("".join(l + "\n" for l in lines).encode())
        self.p.stdin.flush()

    def send(self, *commands):
        self.write(*(json.dumps(dict(cmd=c)) for c in commands))

    def all(self, kind):
        return [e for _, e in self.events if e["event"] == kind]

    def wait(self, kind, timeout=15, **want):
        """The time and content of the first such event, or (None, None)."""
        match = lambda: next(((t, e) for t, e in self.events if e["event"] == kind and want.items() <= e.items()), None)
        with self.changed:
            self.changed.wait_for(match, timeout)
        return match() or (None, None)

    def health(self, after, timeout=6, **want):
        """How many ms after `after` health first said this, or None."""
        match = lambda: next((round(t - after) for t, e in self.events if t > after and want.items() <= e.items()), None)
        with self.changed:
            self.changed.wait_for(lambda: match() is not None, timeout)
        return match()

    def exit_code(self, timeout=15):
        try:
            code = self.p.wait(timeout)
        except subprocess.TimeoutExpired:
            self.p.kill()
            code = "none, it hung"
        self.reader.join()
        return code

    def log(self):
        self.stderr.seek(0)
        return self.stderr.read().decode(errors="replace")

    def files(self):
        """(path, started_at) of every file it told us about."""
        start = self.all("started")
        return [(e["file"], e["started_at"]) for e in start] + [(e["next"], e["next_started_at"]) for e in self.all("file_closed")]


def standin(tmp, name, freq, secs, *more):
    """The recorder finds apps by exe name, so each stand-in is a copy with its own name."""
    exe = tmp / f"{name}.exe"
    if not exe.exists():
        shutil.copyfile(TARGET / "release/examples/standin.exe", exe)
    return subprocess.Popen([exe, "--title", name, "--freq", str(freq), "--secs", str(secs), *map(str, more)], stdout=subprocess.PIPE, creationflags=NO_WINDOW)


def end(p):
    p.kill()
    p.wait()


# --- reading recordings ---

def tool(name, *args):
    r = subprocess.run([RUNTIME / name, "-v", "error", *map(str, args)], capture_output=True, creationflags=NO_WINDOW)
    return r.stdout, r.stderr.decode(errors="replace").strip()


def probe(f):
    out, _ = tool("ffprobe.exe", "-show_entries", "stream=codec_type:format=duration", "-of", "json", f)
    d = json.loads(out or "{}")
    return [s["codec_type"] for s in d.get("streams", [])], float(d.get("format", {}).get("duration", 0))


def clock(f):
    """Per frame: the wall clock shown (low 32 bits of ms), whether it is readable, whether the flash is on."""
    out, err = tool("ffmpeg.exe", "-i", f, "-map", "0:v", "-vf", "crop=1440:540:240:0,scale=32:4:flags=area,format=gray",
                    "-fps_mode", "passthrough", "-f", "rawvideo", "-")
    a = np.frombuffer(out, np.uint8).reshape(-1, 4, 32)
    bits, inverted = a[:, 0] > 128, a[:, 1] > 128
    ms = (bits * (1 << np.arange(31, -1, -1, dtype=np.uint64))).sum(axis=1).astype(np.int64)
    return ms, (bits != inverted).all(axis=1), a[:, 2:].mean(axis=(1, 2)) > 128, err


def audio(f, track):
    out, _ = tool("ffmpeg.exe", "-i", f, "-map", f"0:a:{track}", "-ac", "1", "-ar", RATE, "-f", "f32le", "-")
    return np.frombuffer(out, np.float32)


def level(x, hz):
    """Loudness of one tone in dB."""
    if len(x) == 0:
        return -180.0
    w = np.hanning(len(x))
    return float(20 * np.log10(abs((x * w * np.exp(-2j * np.pi * hz * np.arange(len(x)) / RATE)).sum()) * 2 / w.sum() + 1e-9))


def tone_spans(files, tracks, hz):
    """When a tone was heard, as [from, to] in wall-clock ms."""
    step, spans = RATE // 20, []
    for (_, start), x in zip(files, tracks):
        for i in range(0, len(x) - step + 1, step):
            t = start + i * 1000 / RATE
            if level(x[i:i + step], hz) > -60:
                if spans and t - spans[-1][1] < 300:
                    spans[-1][1] = t + 50
                else:
                    spans.append([t, t + 50])
    return spans


def onsets(x):
    """Seconds at which sound starts after at least 50 ms of silence."""
    on = np.sqrt(np.convolve(x * x, np.ones(96) / 96, "same")) > 0.0025
    i = np.flatnonzero(on[1:] & ~on[:-1]) + 1
    return [k / RATE for k in i if k > 4800 and not on[k - 2400:k - 48].any()]


# --- cases ---

def session(tmp):
    """A whole session: the voice app comes and goes, splits at awkward moments, stop while a split is pending."""
    game = standin(tmp, "game", 440, 90, "--burst")
    time.sleep(1.5)
    r = Recorder(start_line(tmp / "session", "game"))
    t0, _ = r.wait("started", 30)
    if t0 is None:
        end(game)
        return check(False, f"session: did not start: {r.events} {r.log()}")
    r.send("split", "split")  # right after the start, and twice at once
    until = lambda s: time.sleep(max(0, t0 / 1000 + s - time.time()))
    until(3)
    hidden = now(), standin(tmp, "game-voice", 1000, 5, "--show-after", 999).wait(), now()
    until(10)
    r.send("split", "split", "split")
    until(13)
    memory = working_set(r.p)
    shown = now(), standin(tmp, "game-voice", 1000, 4).wait(), now()
    until(18.5)
    r.send("split", "stop", "split")  # the last one comes too late and must be ignored
    code = r.exit_code()
    end(game)

    files = r.files()
    closed, stopped, health = r.all("file_closed"), r.all("stopped"), r.all("health")
    say(f"start to started {t0 - r.asked:.0f} ms, memory {memory:.0f} MB, encoder {r.all('started')[0]['encoder']}")
    check(code == 0 and len(stopped) == 1, f"exit code {code} after Stopped")
    check(len(closed) == 6, f"6 splits asked, {len(closed)} files closed")
    names = [f for f, _ in files]
    check([e["file"] for e in closed + stopped] == names and len(set(names)) == len(names), "closed in order, each file once")
    check(sorted(os.path.basename(n) for n in names) == sorted(p.name for p in (tmp / "session").glob("*.mp4")), "no other files in the folder")

    with cf.ThreadPoolExecutor(6) as pool:
        clocks, probes = pool.map(clock, names), pool.map(probe, names)
        tracks = [list(pool.map(audio, names, [t] * len(names))) for t in range(4)]
        clocks, probes = list(clocks), list(probes)
    check(all(not c[3] and len(c[0]) for c in clocks), "every file decodes without an error")
    check(all(p[0] == ["video"] + ["audio"] * 4 for p in probes), "4 audio tracks in every file")
    check(all(c[1].mean() > 0.99 for c in clocks), "the picture is the game's window")
    off = [int((start & 0xFFFFFFFF) - c[0][0]) for (_, start), c in zip(files, clocks)]
    check(all(abs(o) <= 50 for o in off), f"started_at against the clock on the first frame: {off} ms")
    gaps = [int(b[0][0] - a[0][-1]) for a, b in zip(clocks, clocks[1:])]
    # A split loses one frame (17 ms), and the window itself is up to 50 ms late, also inside a file.
    check(all(g <= 70 for g in gaps), f"clock step from file to file: {gaps} ms (2 frames are 33)")
    frames = sum(len(c[0]) for c in clocks)
    expected = (clocks[-1][0][-1] - clocks[0][0][0]) * FPS / 1000 + 1 - len(closed)
    check(abs(frames - expected) <= 3, f"{frames} frames in the files, {expected:.1f} expected by the clock")
    last = health[-1]
    check(last["late_frames"] + last["skipped_frames"] <= 0.005 * last["frames"],
          f"late {last['late_frames']}, skipped {last['skipped_frames']} of {last['frames']} frames")

    lengths = [len(x) / RATE - len(c[0]) / FPS for x, c in zip(tracks[3], clocks)]
    check(all(abs(d) < 0.1 for d in lengths), f"sound as long as the picture, within {max(map(abs, lengths)) * 1000:.0f} ms")
    whole = [np.concatenate(t) for t in tracks]
    db = [[level(x, hz) for hz in (440, 1000)] for x in whole]
    check(abs(db[0][0] - db[1][0]) < 1 and abs(db[0][1] - db[2][1]) < 1, "full mix has both tones, as loud as on their own tracks")
    check(db[1][1] < db[2][1] - 50, f"the voice app's tone is {db[2][1] - db[1][1]:.0f} dB quieter on the CS2 track")
    check(db[2][0] < db[1][0] - 30, f"the game's tone is {db[1][0] - db[2][0]:.0f} dB quieter on the voice track")
    check(not whole[3].any(), "mic off: its track is digital silence")
    flashes = [[i / FPS for i in range(1, len(c[2])) if c[2][i] and not c[2][i - 1]] for c in clocks]
    late = [min(((a - v) * 1000 for v in fl), key=abs) for x, fl in zip(tracks[1], flashes) for a in onsets(x) if fl]
    late = [d for d in late if abs(d) < 300]
    # The stand-in's own sound comes 45 ms later than it thinks on a laptop, so this is not a recorder error of 100 ms.
    check(late and -50 < min(late) and max(late) < 100, f"sound against picture: {min(late, default=0):.0f} to {max(late, default=0):.0f} ms, {len(late)} marks")

    spans = tone_spans(files, tracks[2], 1000)
    check(len(spans) == 2, f"voice app heard {len(spans)} times")
    for (a, _, b), (x, y), secs, how in zip((hidden, shown), spans, (5, 4), ("in the tray", "restarted")):
        check(x - a < 2500 and y - x > secs * 1000 - 200, f"voice app {how}: heard {x - a:.0f} ms after its start, for {y - x:.0f} of {secs * 1000} ms")
        check(r.health(a, voice="ok") is not None and r.health(b, voice="missing") is not None, f"voice app {how}: reported ok, then missing")
    check(health[0]["voice"] == "missing" and health[0]["mic"] == "off", "voice app missing at first, mic off")
    check(all(h["picture"] == "ok" and h["game"] == "ok" and h["window"] == [1280, 960] for h in health[1:]), "picture and game ok throughout")
    check(np.median([h["peaks"][0] for h in health]) > 0.005, "game peaks reported")


def working_set(p):
    class Counters(ctypes.Structure):
        _fields_ = [("cb", ctypes.c_ulong), ("faults", ctypes.c_ulong)] + [(n, ctypes.c_size_t) for n in "peak ws a b c d e f".split()]
    c = Counters()
    ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(int(p._handle)), ctypes.byref(c), ctypes.sizeof(c))
    return c.ws / 2**20


def window(tmp):
    """Picture warnings, lines that make no sense, and stdin closing."""
    game = standin(tmp, "win", 500, 18, "--minimise-after", 9, "--restore-after", 10, "--freeze-after", 11)
    r = Recorder(start_line(tmp / "window", "win"))
    if r.wait("started", 30)[0] is None:
        return check(False, f"window: did not start: {r.events} {r.log()}")
    r.write("not json", "", '{"cmd":"dance"}', '{"cmd":"start"}')
    check(r.health(0, picture="ok", window=[1280, 960]) is not None, "window: ok at first")
    did = lambda: int(game.stdout.readline())  # the stand-in says when it does something
    ms = r.health(did(), picture="failed", window=[0, 0])
    check(ms is not None and ms < 1000, f"minimised: reported after {ms} ms")
    ms = r.health(did(), picture="ok", window=[1280, 960])
    check(ms is not None and ms < 1000, f"restored: ok again after {ms} ms")
    ms = r.health(did(), timeout=8, picture="failed", window=[1280, 960])
    check(ms is not None and 2500 < ms < 7000, f"picture stands still: reported after {ms} ms")
    game.wait()
    ms = r.health(did(), picture="missing", window=[0, 0])
    check(ms is not None and ms < 1000, f"window closed: reported after {ms} ms")
    check(r.health(now() - 2000, game="missing") is not None, "window closed: the game's audio is reported missing")
    check(r.log().count("unreadable command") == 3, "bad lines are logged and skipped")
    r.p.stdin.close()
    code = r.exit_code()
    file = r.files()[0][0]
    check(code == 0 and r.all("stopped") == [dict(event="stopped", file=file)], "stdin closed: Stopped, exit code 0")
    kinds, seconds = probe(file)
    check(len(kinds) == 5 and seconds > 10 and not tool("ffmpeg.exe", "-i", file, "-f", "null", "-")[1], "stdin closed: the file is whole")


def early(tmp):
    """No window, a mic that is not there, and all commands sent before OBS is up."""
    r = Recorder(start_line(tmp / "early", "nothing", mic_device="{0.0.1.00000000}.{" + "0" * 8 + "-0000-0000-0000-" + "0" * 12 + "}"))
    r.send("split", "split")
    check(r.wait("started", 30)[0] is not None, "started without a window")
    check(r.health(0, picture="missing", game="missing", mic="missing") is not None, "window, game and mic reported missing")
    r.send("stop")
    check(r.exit_code() == 0 and len(r.all("file_closed")) == 2, "commands sent before the start are carried out after it")
    check(all(len(probe(f)[0]) == 5 for f, _ in r.files()), "mic missing: the files still have 4 audio tracks")


def orphan(tmp):
    """The app dies: stdin closes, and nobody reads the recorder's output any more. Uses the real mic."""
    p = launch(subprocess.PIPE)
    p.stdin.write((start_line(tmp / "orphan", "nothing", mic_device="default") + "\n").encode())
    p.stdin.flush()
    started = json.loads(p.stdout.readline())
    health = [json.loads(p.stdout.readline()) for _ in range(3)][-1]
    say(f"the default mic is {health['mic']}, peak {health['peaks'][2]:.5f}")
    check(health["mic"] in ("ok", "missing"), "mic: delivers, or is not there")
    for pipe in p.stdout, p.stderr, p.stdin:
        pipe.close()
    code = p.wait(15)
    check(code == 0 and len(probe(started["file"])[0]) == 5, f"exit code {code}, and the file is whole")


def anywhere(tmp):
    """Installed and recording in folders with spaces and foreign letters, on a tall monitor, without a GPU encoder."""
    install = tmp / "Zoë Müller" / "録画 клип"
    skip = shutil.ignore_patterns("*.pdb", "ff*.exe")
    shutil.copytree(RUNTIME, install, copy_function=link_or_copy, ignore=skip)
    look = lambda: {p: p.stat().st_mtime_ns for p in install.rglob("*") if p.is_file()}
    before = look()
    began = now()
    probe_run = subprocess.run([install / "skulltape-rec.exe", "--probe"], stdin=subprocess.DEVNULL, capture_output=True, creationflags=NO_WINDOW)
    encoders = json.loads(probe_run.stdout)["encoders"]
    check(probe_run.returncode == 0 and encoders[-1] == "x264", f"--probe: {encoders} in {now() - began:.0f} ms")
    r = Recorder(start_line(tmp / "Zoë Müller" / "видео 1", "nothing", encoder="x264", width=1080, height=1920), runtime=install)
    check(r.wait("started", 30)[0] is not None, "started")
    r.send("split", "stop")
    check(r.exit_code() == 0 and all(len(probe(f)[0]) == 5 for f, _ in r.files()), "both files can be read")
    check(look() == before, "nothing was written beside the exe")


def link_or_copy(a, b):
    try:
        os.link(a, b)
    except OSError:
        shutil.copy2(a, b)


def fails(name, r, timeout=20):
    """One Failed event with a sentence in it, not a crash or a hang."""
    code = r.exit_code(timeout)
    messages = [e["message"] for e in r.all("failed")]
    check(code == 1 and len(messages) == 1 and messages[0].endswith("."), f"{name}: exit code {code}, {messages or r.log()}")


def refused(tmp):
    fails("no settings", Recorder('{"cmd":"split"}'))
    fails("odd size", Recorder(start_line(tmp / "refused", "err", width=1921)))
    fails("bad folder", Recorder(start_line("Q:/nowhere", "err")))
    fails("unknown encoder", Recorder(start_line(tmp / "refused", "err", encoder="nope")))


def broken(tmp):
    game = standin(tmp, "err", 600, 60)
    time.sleep(1.5)
    # Fails once the sources run, so this also takes a source apart whose audio thread is busy.
    r = Recorder(start_line(tmp / "too-big", "err", width=8192, height=8192))
    fails("size the encoder refuses", r)
    check("recording the audio of process" in r.log(), "the audio thread was running at that time")
    # A locked range makes writing fail, as a full or unplugged disk would.
    r = Recorder(start_line(tmp / "locked", "err"))
    r.wait("started", 30)
    with open(r.files()[0][0], "rb") as f:
        f.seek(12 << 20)
        msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1 << 20)
        fails("cannot write", r, 40)
    end(game)


def run(case, tmp):
    threading.current_thread().name = case.__name__
    try:
        case(tmp)
    except Exception as e:
        check(False, f"{type(e).__name__}: {e}")


def main():
    # `session` counts frames, so it runs alone. The others look at one thing each and share no app.
    alone, together = [session], [window, early, orphan, anywhere, refused, broken]
    wanted = sys.argv[1:] or [c.__name__ for c in alone + together]
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="skulltape-live-"))
    began = time.time()
    try:
        for group in [alone, together]:
            threads = [threading.Thread(target=run, args=(c, tmp)) for c in group if c.__name__ in wanted]
            for t in threads:
                t.start()
            for t in threads:
                t.join()
    finally:
        for _ in range(20):  # Windows keeps an exe locked for a moment after it ended
            shutil.rmtree(tmp, ignore_errors=True)
            if not tmp.exists():
                break
            time.sleep(0.25)
        check(not tmp.exists(), "the recordings are deleted")
    print(f"{len(failures)} failed, {time.time() - began:.0f} s")
    sys.exit(bool(failures))


main()
