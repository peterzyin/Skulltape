# Using Skulltape from other programs and AI agents

You can tell an AI agent "pull up my latest clip, trim it to the last two kills and give me a copy for
sharing", and it can do that. A script can do the same.

There is one set of operations and three ways to reach it:

```
AI agent  --MCP over stdio-->  skulltape-cli mcp  --.
script or you  ------------->  skulltape-cli  ------+--named pipe-->  skulltape.exe
your own program  ----------------------------------'
```

The app does and checks everything. `skulltape-cli.exe` only passes requests on. It is installed beside
`skulltape.exe`, and starts the app in the tray if it is not running.

## Switch it on

It is off until you switch it on in Skulltape, in **Settings > App**. The switch counts at once, in both
directions. While it is off, every request is answered with a sentence that says so.

What an agent reads (maps, times, kills, file paths, and pictures if it asks for them) goes to the AI
service that you use with it.

## Connect an agent

Settings > App has buttons that copy these with the right path for your PC. The path below is an example.

**Claude Code**

```
claude mcp add --scope user skulltape -- "C:\path\to\skulltape-cli.exe" mcp
```

Without `--scope user` it is only there in the folder where you ran it.

**Claude Desktop**: Settings > Developer > Edit Config opens `claude_desktop_config.json`. Add this and
restart Claude Desktop:

```json
{
  "mcpServers": {
    "skulltape": { "command": "C:\\path\\to\\skulltape-cli.exe", "args": ["mcp"] }
  }
}
```

**Any other MCP client** that starts local servers takes the same command and argument. The server speaks
MCP 2026-07-28, and 2025-11-25, 2025-06-18 and 2024-11-05 for clients that open with `initialize`.

## Operations

| MCP tool | Command | Does |
|---|---|---|
| `status` | `status` | Recording state, map, warnings, number of clips, disk space |
| `list_clips` | `list` | Clips, newest first; by name, map, kills, headshots, weapon, favourites, date |
| `get_clip` | `get` | Kills with their second, match, trim, tracks, how far it can be extended, file |
| `clip_frame` | `frame` | A picture at a given second |
| `trim_clip` | `trim` | Sets the trim by kills or by seconds, or clears it |
| `extend_clip` | `extend` | Makes the clip longer from the full round, while that is kept |
| `set_tracks` | `tracks` | Game, voice and microphone on or off, and their volume |
| `rename_clip` | `rename` | Names a clip in the app and its exports, or takes the name away. Answers with the name from before |
| `set_favourite` | `favourite` | Marks a favourite, or not |
| `list_effects` | `presets` | The presets of effects and of the key overlay, and every effect with its values and limits |
| `set_effects` | `effects` | Sets the effects of a clip: a preset, a look for the key overlay, single values, or none |
| `export_clip` | `export` | Writes a new file with trim, tracks and effects, under a size limit or in original quality; can put it on the clipboard |
| `list_montages` | `montages` | Montages, newest first, with the ids of their clips |
| `make_montage` | `montage` | Puts clips one after another into a new montage, each with the trim, tracks and effects it has then |
| `export_montage` | `export-montage` | Writes a montage as one new file; size and clipboard as for `export_clip` |
| `show_clip` | `show` | Opens the window on a clip |
| `set_recording` | `recording` | Pauses or resumes recording |
| `recent_sessions` | `sessions` | Length, rounds, clips and lost frames of recent sessions |

A clip is named by its id or by `latest`, and so is a montage. Times are seconds from the start of the clip, dates are local.

## Command line

```
skulltape-cli list --map mirage --min-kills 3
skulltape-cli get latest
skulltape-cli trim latest --first-kill -2 --before 2
skulltape-cli tracks latest --voice off --mic-volume 60
skulltape-cli rename latest --name "The 1v3"
skulltape-cli list --name 1v3
skulltape-cli frame latest --at 6.5 --out still.jpg
skulltape-cli presets --effect zoom
skulltape-cli effects latest --preset Impact --set "zoom.amount=20, flash=off"
skulltape-cli effects latest --keys Slant --set "keys.topOffset=-12.5, keys.x=14"
skulltape-cli export latest --limit-mb 10 --copy
skulltape-cli montage 2026-12-23_19-05-12_mirage_r14 latest --name "Best of today"
skulltape-cli export-montage latest --original
skulltape-cli help trim
```

`--json` prints the answer as JSON; an error is then `{"error": "..."}`. Exit codes:

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Refused: it cannot be done, and the message says why |
| 2 | Wrong use: unknown command, missing or impossible value |
| 3 | Skulltape was not reached |
| 4 | Not allowed: the switch in Settings > App is off |

```powershell
# Export every ace of today in original quality.
$aces = skulltape-cli list --since today --min-kills 5 --json | ConvertFrom-Json
foreach ($clip in $aces.clips) { skulltape-cli export $clip.id --original }
```

## What it cannot do, and why

- **Delete clips or montages, or change a montage.** A wrong guess by a model must not cost a recording or your work.
- **Change settings**, including its own switch.
- **Update Skulltape.** That ends the app, and is for you to decide.
- **Read the recorded keys.** It is only told whether a clip has some.
- **Upload or send anything.** An export is a file on this PC, and at most on the clipboard.
- **Read or write a path of the caller's choice.** Exports go to the export folder from the settings.
  (`frame --out` is written by `skulltape-cli`, with the rights of whoever runs it.)

Pausing the recording is possible, because people ask for it, and it does cost clips while it lasts.

## The protocol

For a program that wants neither the command line nor MCP. The pipe is `\\.\pipe\skulltape-<hash>`, where the
hash is the FNV-1a (64 bit, hex) of the lower-case full path of the settings folder: `%APPDATA%\Skulltape`,
or `SKULLTAPE_HOME`. It accepts only the current user, on this PC.

Each message is one line of JSON in UTF-8. Send a request; read lines until one that is not progress. Then
the next request may follow. Closing the pipe cancels a running export.

```
> {"op":"export_clip","args":{"clip":"latest"}}
< {"progress":0.41}
< {"ok":{"data":{"id":"2026-12-23_19-05-12_mirage_r14","file":"C:\\...\\Mirage R14 3K (10 MB).mp4","size_mb":9.2}}}

> {"op":"get_clip","args":{"clip":"x"}}
< {"error":{"code":"refused","message":"There is no clip \"x\". Use an id from list_clips, or `latest`."}}
```

`code` is `off`, `bad_request` or `refused`. A picture comes beside `data` as
`"image":{"mime":"image/jpeg","base64":"..."}`. Fields may be added; ignore those you do not know.

## Add an operation

1. Add an entry to `OPS` in `crates/control/src/ops.rs`: name, command, description, arguments and the
   function that does it. The checks of the arguments, the MCP schema, the command, its help and its output
   all come from that entry.
2. If it needs something new from the app, add a method to `Host` (`crates/control/src/host.rs`), and
   implement it in `src-tauri/src/control.rs` and in `crates/control/src/fake.rs`.
3. Test it in `crates/control/tests/control.rs`, which needs no window: `cargo test -p skulltape-control -p skulltape-cli`.
4. Add it to the table above.

Write descriptions for a model that has never seen the app: short, with units and defaults. Write errors as
sentences that say what to do next. Keep answers small, because a model pays for every word. `Effect::Read`
must be true: agents run such tools without asking.
