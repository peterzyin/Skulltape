"""What recording costs in FPS: CS2 replays the same piece of a demo, with Skulltape paused and recording in turn.

    python tests/fps_cost.py run [pairs=6] [seconds per block=20]
    python tests/fps_cost.py report <blocks.json>

Needs the real game, a demo to play, numpy, and Skulltape running with "Allow AI agents and other apps"
(Settings, App) switched on. Writes one config, skulltape_fps.cfg, into CS2's cfg folder and removes it
at the end. CS2 drives the test: `exec_async` runs that config, which jumps back to the same demo tick before
every block and writes the console to a file, and this script pauses or resumes Skulltape when it sees
the file. The FPS come from CS2's own profiler.

Why a demo: in normal play, blocks differ by more than the cost that is to be measured.
Set SKULLTAPE_CLI or SKULLTAPE_CSGO if skulltape-cli.exe or the game/csgo folder is somewhere unusual.
"""
import json, os, pathlib, re, subprocess, sys, time
import numpy as np

REPO = pathlib.Path(__file__).resolve().parents[1]
CFG = "skulltape_fps.cfg"
LEAD, SETTLE, TAIL = 8, 3, 6  # seconds: recorder starts, demo settles after the jump, recorder closes its file
TARGETS = [("average FPS", 5), ("1% low", 10)]  # highest cost in percent
T95 = {3: 4.30, 4: 3.18, 5: 2.78, 6: 2.57, 7: 2.45, 8: 2.36, 9: 2.31, 10: 2.26}  # Student's t for n pairs


def order(pairs):
    """Swapped in each pair, so that a slow drift cancels out."""
    return [on for i in range(pairs) for on in ([1, 0] if i % 2 else [0, 1])]


def config(pairs, seconds):
    mark = lambda text: f"echoln skulltape_fps {text}\ncondump\n"
    out = ["// written by tests/fps_cost.py. While a demo plays:  exec_async skulltape_fps\n"
           "push_var_values\nengine_no_focus_sleep 0\nvprof_lite_auto 0\nspec_lock_to_current_player\ndemo_marktick 2\nhideconsole\nsleep 1000\n"]
    for i, on in enumerate(order(pairs)):
        out.append(mark(f"prepare {i} {'on' if on else 'off'}")
                   + f"sleep {LEAD * 1000}\ndemo_gotomark 1\ndemo_resume\nsleep {SETTLE * 1000}\n"
                   + mark(f"begin {i}")
                   + f"sleep 1000\nvprof_lite_start\nsleep {seconds * 1000}\nengine_frametime_print_report\nvprof_lite_stop\n"
                   + mark(f"done {i}") + f"sleep {TAIL * 1000}\n")
    return "".join(out) + mark("finished") + "pop_var_values\nspec_lock_to_accountid 0\ndemo_pause\n"


def cli(*command):
    places = [os.environ.get("SKULLTAPE_CLI"), REPO / "out/app/skulltape-cli.exe", pathlib.Path(os.environ["LOCALAPPDATA"], "Programs/Skulltape/skulltape-cli.exe")]
    exe = next((p for p in places if p and pathlib.Path(p).exists()), "skulltape-cli.exe")
    done = subprocess.run([str(exe), *command, "--json"], capture_output=True, text=True, encoding="utf-8")
    if done.returncode:
        sys.exit(f"skulltape-cli {' '.join(command)}: {done.stderr or done.stdout}")
    return json.loads(done.stdout)


def csgo():
    if os.environ.get("SKULLTAPE_CSGO"):
        return pathlib.Path(os.environ["SKULLTAPE_CSGO"])
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Valve\Steam") as key:
        steam = pathlib.Path(winreg.QueryValueEx(key, "SteamPath")[0])
    listed = re.findall(r'"path"\s+"([^"]+)"', (steam / "steamapps/libraryfolders.vdf").read_text("utf-8", "replace"))
    for library in [steam, *(pathlib.Path(p.replace("\\\\", "\\")) for p in listed)]:
        folder = library / "steamapps/common/Counter-Strike Global Offensive/game/csgo"
        if folder.is_dir():
            return folder
    sys.exit("CS2 was not found; set SKULLTAPE_CSGO to its game/csgo folder")


def run(args):
    pairs, seconds = ([int(a) for a in args] + [6, 20][len(args):])[:2]
    game = csgo()
    dumps = lambda: {p for folder in (game, game.parent) for p in folder.glob("condump*.txt")}
    paused_before = cli("status")["state"] == "paused"
    out = REPO / "out" / f"fps_{int(time.time())}.json"
    out.parent.mkdir(exist_ok=True)
    cfg, old = game / "cfg" / CFG, dumps()
    cfg.write_text(config(pairs, seconds))
    print(f"""{pairs} pairs of {seconds} s, about {(LEAD + SETTLE + 1 + seconds + TAIL) * 2 * pairs / 60:.0f} minutes. In CS2:
  1. Play a demo (Watch, Your Matches), go to a busy round and pick a player to follow.
  2. Open the console and type:  exec_async skulltape_fps
Then leave the PC alone until this says that it is finished.""", flush=True)
    blocks, last, want = {}, None, order(pairs)
    try:
        while True:
            if last and time.time() - last > seconds + 90:
                print("CS2 stopped answering; using what there is")
                break
            fresh = sorted(dumps() - old, key=lambda p: p.stat().st_mtime)
            if not fresh:
                time.sleep(0.05)
                continue
            time.sleep(0.1)  # CS2 is still writing it
            text = fresh[0].read_text("utf-8", "replace")
            old.add(fresh[0])
            marks = re.findall(r"skulltape_fps (prepare|begin|done|finished) ?(\d*) ?(on|off)?", text)
            if not marks:
                continue  # somebody else's
            fresh[0].unlink()
            last = time.time()
            what, i, mode = marks[-1]
            if what == "finished":
                break
            i = int(i)
            if what == "prepare":
                if (mode == "on") != bool(want[i]):
                    sys.exit("CS2 runs an older config. Start this script again, then type the command again.")
                blocks[i] = {"recording": mode == "on"}
                cli("recording", mode)
                continue
            block = blocks[i]
            state = cli("status")["state"]
            if state != ("recording" if block["recording"] else "paused"):
                block["problem"] = f"Skulltape was {state} at the {'start' if what == 'begin' else 'end'} of the block"
            if what == "done":
                numbers = re.findall(r"FPS: Avg=([\d.]+), P1=([\d.]+)", text.rsplit(f"begin {i}", 1)[-1])
                if numbers:
                    block["average"], block["low"] = map(float, numbers[-1])
                else:
                    block["problem"] = "CS2 printed no FPS report"
                out.write_text(json.dumps(list(blocks.values()), indent=1))
                print(f"  block {i + 1}/{2 * pairs}  {'recording' if block['recording'] else 'paused   '}  {block.get('average', 0):6.1f} fps, "
                      f"1% low {block.get('low', 0):6.1f}  {block.get('problem', '')}", flush=True)
    except KeyboardInterrupt:
        print("stopped")
    finally:
        cfg.unlink(missing_ok=True)
        cli("recording", "off" if paused_before else "on")
    if out.exists():
        print(f"\nfinished: {out}")
        report([out])
    else:
        print("no block was measured")


def report(args):
    blocks = json.loads(pathlib.Path(args[0]).read_text())
    for i, b in enumerate(blocks):
        if "problem" in b:
            print(f"  block {i + 1} is not used: {b['problem']}")
    pairs = [(b, a) if a["recording"] else (a, b) for a, b in zip(blocks[::2], blocks[1::2]) if all("average" in x and "problem" not in x for x in (a, b))]
    if len(pairs) < 3:
        return print("too few usable pairs:", len(pairs))
    paused = np.array([[off["average"], off["low"]] for off, _ in pairs])
    print(f"{len(pairs)} pairs. Paused: {paused[:, 0].mean():.0f} fps on average, 1% low {paused[:, 1].mean():.0f}; "
          f"the same piece varied by {paused[:, 0].std(ddof=1) / paused[:, 0].mean() * 100:.1f}%")
    cost = np.array([[(1 - on[k] / off[k]) * 100 for k in ("average", "low")] for off, on in pairs])
    half = T95.get(len(cost), 2.2) * cost.std(axis=0, ddof=1) / np.sqrt(len(cost))
    for (name, limit), c, h in zip(TARGETS, cost.mean(axis=0), half):
        verdict = "PASS" if c + h <= limit else "FAIL" if c - h > limit else "UNCLEAR, needs more pairs"
        print(f"  cost in {name}: {c:+.1f}%  (95% range {c - h:+.1f}% to {c + h:+.1f}%, target {limit}% or less)  {verdict}")


if __name__ == "__main__":
    todo = {"run": run, "report": report}.get(sys.argv[1] if len(sys.argv) > 1 else "")
    if not todo or (todo is report and len(sys.argv) < 3):
        sys.exit(__doc__)
    todo(sys.argv[2:])
