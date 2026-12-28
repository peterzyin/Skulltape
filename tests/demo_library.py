"""Makes a library with made-up matches, for working on the window and for tests/app_window.mjs.

Nothing in it was recorded: the pictures are FFmpeg patterns, and the sounds are noise bursts at each kill
and hummed "speech". The files have the exact layout that the app itself writes.
Needs runtime/ffmpeg.exe (scripts/setup.ps1).
Usage: python tests/demo_library.py [folder]     (default: out/demo-library; that folder is replaced)
"""
import json, pathlib, shutil, subprocess, sys, time

REPO = pathlib.Path(__file__).resolve().parents[1]
FFMPEG = REPO / "runtime" / "ffmpeg.exe"
MARK = "made-by-demo-library"  # only a folder with this file in it is ever replaced
BEFORE, AFTER = 6.0, 4.0  # seconds, as in the default settings
HOUR = 3_600_000

# One full round each: length in seconds, picture, kills as (second, weapon, headshot).
ROUNDS = [
    (34, "gradients=n=4:c0=0x2b3a4a:c1=0x8a6d3b:c2=0x3f5a3c:c3=0x1c2530:speed=0.02", [(12.0, "ak47", True), (14.6, "ak47", False), (19.2, "ak47", True)]),
    (28, "gradients=n=3:c0=0x5b4a32:c1=0xc2a66b:c2=0x3a4b5c:speed=0.03", [(11.5, "awp", False)]),
    (40, "gradients=n=4:c0=0x23303a:c1=0x4d6a72:c2=0x7d5a3c:c3=0x15191d:speed=0.025", [(9.0, "usp_silencer", True), (13.4, "usp_silencer", True), (21.0, "deagle", True), (24.5, "deagle", False)]),
    (36, "gradients=n=3:c0=0x3b2f2f:c1=0x90553a:c2=0x2c3e50:speed=0.02", [(10.0, "m4a1_silencer", False), (10.7, "m4a1_silencer", True), (15.0, "hegrenade", False), (18.2, "m4a1_silencer", True), (23.9, "knife_karambit", False)]),
    (30, "gradients=n=4:c0=0x1f2d24:c1=0x5f7a4a:c2=0xa58b52:c3=0x20262c:speed=0.03", [(14.0, "mac10", False), (16.1, "inferno", False)]),
]
MATCHES = [  # map, mode, own score first, result, kills, deaths, assists and MVPs, (round number, index in ROUNDS)
    ("de_mirage", "premier", (13, 9), "win", (24, 15, 6, 4), [(3, 0), (7, 1), (12, 2), (14, 3), (20, 4)]),
    ("de_inferno", "premier", (8, 13), "loss", (13, 17, 3, 1), [(2, 1), (9, 4), (17, 0)]),
    ("de_dust2", "competitive", (12, 12), "tie", (19, 18, 5, 2), [(5, 2), (11, 1), (23, 3)]),
]


KEYS = dict(forward="W", back="S", left="A", right="D", jump="Space", duck="Ctrl", walk="Shift", use="E", reload="R", fire="Mouse 1", altFire="Mouse 2")


def keys(at, length, kills):
    """Somebody who strafes, jumps now and then, and shoots at each kill."""
    presses = [(t, 0.12, "fire") for t, *_ in kills]
    for second in range(length):
        presses += [(second + 0.1, 0.6, "forward" if second % 3 else "back"), (second + 0.3, 0.5, "left" if second % 2 else "right")]
        if second % 5 == 2:
            presses += [(second + 0.5, 0.1, "jump"), (second + 0.55, 0.4, "duck")]
    events = [dict(at=at + int(t * 1000), action=a, down=down) for start, held, a in presses for t, down in ((start, True), (start + held, False))]
    return dict(labels=[dict(action=a, label=name) for a, name in KEYS.items()], events=sorted(events, key=lambda e: e["at"]))


def ffmpeg(*args):
    subprocess.run([str(FFMPEG), "-v", "error", "-y", *map(str, args)], check=True)


def sounds(kills):
    """Expressions for the game, the voice app and the microphone."""
    shots = "".join(f"+0.75*(random(1)*2-1)*exp(-9*(t-{t}))*gte(t,{t})" for t, _, _ in kills)
    speech = lambda pitch, a, b: f"0.22*sin(2*PI*({pitch}+30*sin(2*PI*0.7*t))*t)*pow(abs(sin(2*PI*2.3*t)),2)*gt(sin(2*PI*{a}*t)+sin(2*PI*{b}*t),0.4)"
    return [f"0.03*(random(0)*2-1){shots}", speech(170, 0.21, 0.13), speech(120, 0.11, 0.17)]


def make_round(to, length, picture, kills):
    inputs = ["-f", "lavfi", "-i", f"{picture}:s=1280x720:r=60:d={length},drawgrid=w=160:h=90:t=1:c=white@0.06"]
    for sound in sounds(kills):
        inputs += ["-f", "lavfi", "-i", f"aevalsrc='{sound}':s=48000:d={length}"]
    ffmpeg(*inputs, "-filter_complex", "[1:a][2:a][3:a]amix=inputs=3:normalize=0[mix]",
           "-map", "0:v", "-map", "[mix]", "-map", "1:a", "-map", "2:a", "-map", "3:a",
           "-c:v", "libx264", "-preset", "veryfast", "-crf", 20, "-g", 60, "-bf", 0, "-pix_fmt", "yuv420p",
           "-c:a", "aac", "-b:a", "128k", "-ac", 2, "-movflags", "+faststart", to)


def title(kills):
    return "Ace" if len(kills) == 5 else f"{len(kills)}K"


def make(folder):
    """Returns the home folder for SKULLTAPE_HOME."""
    folder = pathlib.Path(folder).absolute()
    if folder.exists():
        if any(folder.iterdir()) and not (folder / MARK).exists():
            sys.exit(f"{folder} was not made by this script, so it is left alone")
        shutil.rmtree(folder)
    library = folder / "library"
    library.mkdir(parents=True)
    (folder / MARK).touch()
    made = []
    for i, (length, picture, kills) in enumerate(ROUNDS):
        file = folder / f"round{i}.mp4"
        make_round(file, length, picture, kills)
        start, end = kills[0][0] - BEFORE, kills[-1][0] + AFTER
        clip, thumbnail = folder / f"clip{i}.mp4", folder / f"clip{i}.jpg"
        ffmpeg("-ss", start, "-i", file, "-t", end - start, "-map", 0, "-c", "copy", "-movflags", "+faststart", clip)
        ffmpeg("-ss", kills[0][0], "-i", file, "-frames:v", 1, "-vf", "scale=480:-2,format=yuvj420p", "-update", 1, thumbnail)
        # The cut begins at the keyframe before the wanted start.
        made.append((file, clip, thumbnail, int(start) * 1000, int(round((end - int(start)) * 1000))))

    now = int(time.time() * 1000)
    names = {"de_mirage": "Mirage", "de_inferno": "Inferno", "de_dust2": "Dust II"}
    for n, (map_name, mode, score, result, stats, rounds) in enumerate(MATCHES):
        begun = now - (3 + n * 26) * HOUR
        match = time.strftime("%Y-%m-%d_%H-%M-%S", time.localtime(begun / 1000)) + "_" + map_name[3:]
        clips, full = library / "clips" / match, library / "rounds" / match
        clips.mkdir(parents=True), full.mkdir(parents=True)
        (clips / "match.json").write_text(json.dumps(dict(id=match, map=map_name, mode=mode, startedAt=begun, score=score, result=result,
                                                          stats=dict(zip(("kills", "deaths", "assists", "mvps"), stats)))))
        for number, i in rounds:
            length, _, kills = ROUNDS[i]
            file, clip, thumbnail, offset, duration = made[i]
            at = begun + number * 100_000
            stem = f"{names[map_name]} R{number} {title(kills)}"
            shutil.copy(clip, clips / f"{stem}.mp4"), shutil.copy(thumbnail, clips / f"{stem}.jpg"), shutil.copy(file, full / f"R{number}.mp4")
            (clips / f"{stem}.keys").write_text(json.dumps(keys(at, length, kills)))
            (clips / f"{stem}.json").write_text(json.dumps(dict(
                id=f"{match}_r{number}", matchId=match, map=map_name, round=number,
                kills=[dict(at=at + int(t * 1000), weapon=w, headshot=h) for t, w, h in kills], lateKills=0,
                startedAt=at + offset, durationMs=duration, bytes=clip.stat().st_size,
                file=f"clips/{match}/{stem}.mp4", thumbnail=f"clips/{match}/{stem}.jpg",
                roundFile=f"rounds/{match}/R{number}.mp4", roundStartedAt=at, roundDurationMs=length * 1000,
                favourite=len(kills) == 5, kept=False, trim=None, keys=f"clips/{match}/{stem}.keys",
                mix=[dict(track=t, on=True, gain=1.0) for t in ("game", "voice", "mic")])))
    for file, clip, thumbnail, *_ in made:
        file.unlink(), clip.unlink(), thumbnail.unlink()
    (folder / "settings.json").write_text(json.dumps(dict(onboarded=True, folder=str(library), startWithWindows=False)))
    return folder


if __name__ == "__main__":
    print("ready:", make(sys.argv[1] if len(sys.argv) > 1 else REPO / "out" / "demo-library"))
