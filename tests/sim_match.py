"""Plays a made-up match against the real engine, recorder and FFmpeg, and checks every clip frame by frame.

Opens a small window that shows the time as a barcode and plays quiet tones, for about a minute.
Needs numpy and a filled runtime folder (scripts/setup.ps1), and builds what it runs.
Never touches the real CS2, voice app, settings or library.
Usage: python sim_match.py [--keep]     (--keep leaves the library in out/sim, for trying the app on it)
"""
import json, os, pathlib, re, shutil, socket, subprocess, sys, tempfile, threading, time, urllib.request
import numpy as np

REPO = pathlib.Path(__file__).resolve().parents[1]
FFMPEG = REPO / "runtime" / "ffmpeg.exe"
TARGET = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", REPO / "target" / "sim")).absolute()
BEFORE, AFTER = 3000, 2000
with socket.socket() as s:
    # A free one: the user's own Skulltape may be running on the usual port.
    s.bind(("127.0.0.1", 0))
    PORT = s.getsockname()[1]
failures = []


def check(ok, text):
    print("ok    " if ok else "FAIL  ", text, flush=True)
    if not ok:
        failures.append(text)


def now():
    return int(time.time() * 1000)


def run(*args):
    return subprocess.run(list(map(str, args)), capture_output=True, check=True).stdout


def clock(file):
    """The wall clock shown in each frame, and which frames are readable."""
    raw = run(FFMPEG, "-v", "error", "-i", file, "-map", "0:v", "-vf", "crop=1440:540:240:0,scale=32:4:flags=area,format=gray",
              "-fps_mode", "passthrough", "-f", "rawvideo", "-")
    a = np.frombuffer(raw, np.uint8).reshape(-1, 4, 32)
    bits, inverse = a[:, 0] > 128, a[:, 1] > 128
    low = (bits * (1 << np.arange(31, -1, -1, dtype=np.uint64))).sum(axis=1).astype(np.int64)
    base = now() & ~0xFFFFFFFF
    return low + base, (bits != inverse).all(axis=1)


def loudness(file, track, hz):
    x = np.frombuffer(run(FFMPEG, "-v", "error", "-i", file, "-map", f"0:a:{track}", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"), np.float32)
    w = np.hanning(len(x))
    return 20 * np.log10(abs((x * w * np.exp(-2j * np.pi * hz * np.arange(len(x)) / 48000)).sum()) * 2 / w.sum() + 1e-9)


class Cs2:
    """Sends game state as CS2 does: at every change, and at least every 2 s."""

    def __init__(self, token):
        self.token, self.kills, self.round, self.lock = token, 0, 0, threading.Lock()
        self.phase, self.map_phase, self.me, self.score = "live", "warmup", True, [0, 0]
        self.stop = threading.Event()
        threading.Thread(target=self._beat, daemon=True).start()

    def _beat(self):
        while not self.stop.wait(2):
            self.send()

    def send(self, **changes):
        with self.lock:
            self.__dict__.update(changes)
            body = {"auth": {"token": self.token}, "provider": {"steamid": "1", "appid": 730},
                    "map": {"mode": "competitive", "name": "de_mirage", "phase": self.map_phase, "round": self.round,
                            "team_ct": {"score": self.score[0]}, "team_t": {"score": self.score[1]}},
                    "round": {"phase": self.phase},
                    "player": {"steamid": "1" if self.me else "2", "team": "CT", "state": {"round_killhs": 0},
                               "match_stats": {"kills": self.kills if self.me else 77},
                               "weapons": {"weapon_1": {"name": "weapon_ak47", "state": "active"}}}}
            request = urllib.request.Request(f"http://127.0.0.1:{PORT}/", json.dumps(body).encode())
            urllib.request.urlopen(request, timeout=5).read()

    def kill(self):
        at = now()
        self.send(kills=self.kills + 1)
        return at


def play(cs2):
    """Seven rounds. Returns the time of each kill per round; None is a kill nobody can time."""
    #      seconds after the round went live; "late" is a grenade kill after death
    plan = [[1.0], [], [0.5, 2.0], [2.5], ["late"], [], [0.5, 1.0, 1.5]]
    truth = []
    cs2.send(kills=3)
    time.sleep(0.5)
    cs2.send(kills=0, map_phase="live", phase="freezetime")
    for number, kills in enumerate(plan):
        time.sleep(1.5)
        cs2.send(phase="live")
        start, times = time.time(), []
        for k in kills:
            if k == "late":
                cs2.send(me=False)
                time.sleep(0.5)
                cs2.kills += 1
                times.append(None)
            else:
                time.sleep(max(0, start + k - time.time()))
                times.append(cs2.kill())
        time.sleep(max(0, start + 3 - time.time()))
        cs2.send(round=number + 1, phase="over", score=[number + 1, 0])
        time.sleep(1.5)
        if number == len(plan) - 1:
            cs2.send(map_phase="gameover")
        else:
            cs2.send(phase="freezetime")
            cs2.send(me=True)
        truth.append(times)
    time.sleep(3)
    cs2.stop.set()
    return truth


def main():
    keep = "--keep" in sys.argv
    env = os.environ | {"CARGO_TARGET_DIR": str(TARGET)}
    for args in (["-p", "skulltape-engine", "--bin", "headless"], ["-p", "skulltape-recorder", "--example", "standin"]):
        subprocess.run(["cargo", "build", "--release", "-q", "-j", "6", *args], cwd=REPO, env=env, check=True)
    home = REPO / "out" / "sim" if keep else pathlib.Path(tempfile.mkdtemp(prefix="skulltape-sim-"))
    if home.exists() and keep:
        shutil.rmtree(home)  # made by an earlier run of this script
    cfg, apps = home / "cfg", home / "apps"
    cfg.mkdir(parents=True), apps.mkdir()
    folder = home / "Clips and more"
    (home / "settings.json").write_text(json.dumps(dict(onboarded=True, folder=str(folder), beforeMs=BEFORE, afterMs=AFTER, recordMic=False)))
    for name in ("simgame", "simvoice"):
        shutil.copy(TARGET / "release" / "examples" / "standin.exe", apps / f"{name}.exe")
    targets = dict(game_exe="simgame.exe", window="simgame:Window Class:simgame.exe", voice_exe="simvoice.exe", cfg_dir=str(cfg), gsi_port=PORT)
    with open(home / "events.jsonl", "w") as events, open(home / "engine.txt", "w") as errors:
        engine = subprocess.Popen([TARGET / "release" / "headless.exe"], stdin=subprocess.PIPE, stdout=events, stderr=errors,
                                  env=env | {"SKULLTAPE_HOME": str(home), "SKULLTAPE_TARGETS": json.dumps(targets)})
        config = cfg / "gamestate_integration_skulltape.cfg"
        deadline = time.time() + 10
        while not config.exists() and time.time() < deadline:
            time.sleep(0.1)
        token = re.search(r'"token"\s+"(\w+)"', config.read_text())[1]
        game = subprocess.Popen([apps / "simgame.exe", "--title", "simgame", "--freq", "440"])
        voice = subprocess.Popen([apps / "simvoice.exe", "--title", "simvoice", "--freq", "1000"])
        try:
            says = lambda: [json.loads(l)["status"] for l in open(home / "events.jsonl") if l.endswith("\n") and '"status"' in l]
            deadline = time.time() + 30
            while not (says() and says()[-1]["state"] == "recording") and time.time() < deadline:
                time.sleep(0.2)
            check(says()[-1]["state"] == "recording", "recording starts by itself")
            truth = play(Cs2(token))
        finally:
            game.terminate(), voice.terminate()
        closed = time.time()
        while says()[-1]["state"] != "waiting" and time.time() < closed + 15:
            time.sleep(0.2)
        check(says()[-1]["state"] == "waiting", "recording stops when the game closes")
        engine.stdin.close()
        check(engine.wait(timeout=30) == 0, "the engine ends cleanly")
    check_library(folder, truth)
    warnings = {w["code"] for s in says() for w in s["warnings"]}
    check(not warnings, f"no warnings {warnings or ''}")
    if keep:
        print("kept in", home)
    else:
        shutil.rmtree(home)
    print(f"{len(failures)} failed")
    sys.exit(bool(failures))


def check_library(folder, truth):
    clips = {c["round"]: (p, c) for p in folder.glob("clips/*/*.json") if p.name != "match.json" for c in [json.loads(p.read_text("utf-8"))]}
    want = {n + 1 for n, kills in enumerate(truth) if kills}
    check(set(clips) == want, f"clips of rounds {sorted(clips)}, expected {sorted(want)}")
    match = [json.loads(p.read_text("utf-8")) for p in folder.glob("clips/*/match.json")]
    check(len(match) == 1 and match[0]["score"] == [7, 0] and match[0]["result"] == "win", f"one match, won 7:0: {[(m['score'], m['result']) for m in match]}")
    check(not list(folder.glob("work/*/")), "nothing is left in the work folder")
    check(len(list(folder.glob("rounds/*/*.mp4"))) == len(want), "one full round is kept for each clip")
    every = [t for kills in truth for t in kills if t]
    shown = wanted_frames = 0
    for number, (path, clip) in sorted(clips.items()):
        file, kills = path.with_suffix(".mp4"), truth[number - 1]
        ms, readable = clock(file)
        timed = [t for t in kills if t]
        name = f"{file.stem}: "
        check(readable.all(), name + f"all {len(ms)} frames readable")
        check(abs(int(ms[0]) - clip["startedAt"]) <= 50, name + f"startedAt is {clip['startedAt'] - int(ms[0]):+} ms from the first frame")
        raw = run(FFMPEG, "-v", "error", "-i", file, "-map", "0:v", "-vf", "scale=4:108:flags=area,format=gray", "-f", "rawvideo", "-")
        rows = np.frombuffer(raw, np.uint8).reshape(-1, 108, 4)[:, 100:, 1:3]
        check(rows.min() > 40, name + "the picture reaches the bottom edge")
        # Single steps are skipped and repeated, as the window and the recorder each keep their own 60 Hz.
        # Lost frames make the count too low, and a freeze makes one long step.
        expected = (ms[-1] - ms[0]) * 60 / 1000 + 1
        shown, wanted_frames = shown + len(ms), wanted_frames + expected
        check(np.diff(ms).max() <= 100, name + f"no freeze (longest step {np.diff(ms).max()} ms)")
        check(len(clip["kills"]) == len(timed) and clip["lateKills"] == len(kills) - len(timed), name + "right number of kills")
        inside = [t for t in every if ms[0] <= t <= ms[-1]]
        check(inside == timed, name + "holds its own kills and no others")
        if timed:
            lead, tail = timed[0] - int(ms[0]), int(ms[-1]) - timed[-1]
            # These rounds are so short that the recording can begin after the wanted start.
            wanted = min(BEFORE, timed[0] - clip["roundStartedAt"])
            check(wanted - 50 <= lead <= wanted + 1050, name + f"starts {lead / 1000:.2f} s before the first kill, wanted {wanted / 1000:.2f}")
            check(abs(tail - AFTER) <= 100, name + f"ends {tail / 1000:.2f} s after the last")
            off = max(abs(k["at"] - t) for k, t in zip(clip["kills"], timed))
            check(off <= 50, name + f"kill times within {off} ms")
        own, other = loudness(file, 1, 440), loudness(file, 1, 1000)
        check(own - other > 40, name + f"game track: game {own:.0f} dB, voice {other:.0f} dB")
        own, other = loudness(file, 2, 1000), loudness(file, 2, 440)
        check(own - other > 40, name + f"voice track: voice {own:.0f} dB, game {other:.0f} dB")
        check(path.with_suffix(".jpg").exists(), name + "has a thumbnail")
    check(abs(shown - wanted_frames) <= wanted_frames * 0.005, f"{shown} frames, {wanted_frames:.1f} expected by the clock")


main()
