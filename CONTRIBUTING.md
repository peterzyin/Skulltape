# Contributing

Small, focused changes are easiest to review. For something large, open an issue first.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says how the parts meet.

## Modules

| Path | Owns |
|---|---|
| `crates/types` | The shared types, settings and voice app table. The UI's TypeScript types are generated from it |
| `crates/engine` | Watching CS2, reading GSI, the round logic, warnings |
| `crates/recorder` | `skulltape-rec.exe`: OBS, capture, encoders, audio tracks, and the player's keys if they are recorded |
| `crates/media` | Everything FFmpeg does: cut, tracks, thumbnails, export |
| `crates/effects` | Draws the effects of an export: pictures and samples in, pictures and samples out |
| `crates/library` | Clips on disk, settings file, storage limit |
| `crates/control` | What other programs may ask Skulltape to do |
| `crates/cli` | `skulltape-cli.exe`: the command line and the MCP server |
| `src-tauri` | The app: tray, windows, hotkey, clipboard, notifications, commands |
| `ui` | The window (Svelte and TypeScript) |
| `scripts` | Setup, packaging, installer, signing. A tag `v*` makes a draft release, see `.github/workflows/release.yml` |
| `tests` | Tests that play a whole match, and helpers for working on the window |

## Where to start

| To add or change | Start here |
|---|---|
| A voice app | One line in `VOICE_APPS`, `crates/types/src/lib.rs` |
| A share size | `ExportRequest::limit_mb` and `Settings::share_limit_mb` in `crates/types`; the choices are in `ui/`, the encoding in `crates/media/src/export.rs` |
| An effect | [docs/EFFECTS.md](docs/EFFECTS.md) says how. Its values go into `TABLE` in `crates/types/src/effects.rs`, and the panel, presets and agents follow |
| A preset | One file in `crates/types/presets` and its line in `effects::built_in`, or for the key overlay in `key-presets` and `effects::built_in_keys`. The app saves the same files |
| A theme | One line in `THEMES`, `crates/types/src/theme.rs`: a background and an accent. `ui/src/lib/theme.ts` works out the other colours |
| A colour in the window | A name in `:root` of `ui/src/app.css` and how it follows from a theme in `themeVars`. A test checks that both know it |
| A weapon | Its name in `ui/src/lib/weapons.ts` and its icon in `ui/src/assets/cs2`, which a test checks |
| An agent operation | Add an entry to `ops::OPS` in `crates/control`, which both the command line and the MCP server show; describe it in [docs/AGENTS-INTERFACE.md](docs/AGENTS-INTERFACE.md). It must not delete, change settings, update Skulltape or send anything |
| A setting | `Settings` and its `Default` in `crates/types`, `cargo test -p skulltape-types`, then the settings window and `ui/src/lib/settings.ts` |
| A warning | `crates/engine/src/run/warnings.rs`: a stable code and one plain sentence that says what to do |
| A tab in the sidebar | An entry in `ui/src/lib/panels.ts`, a command in `ui/src/lib/commands.ts`, and its component in `ui/src/components/Sidebar.svelte` |
| A button, panel or bar | A drawing of where it goes, with nothing there yet, one item and many. It stands beside what it acts on |
| A UI command | `src-tauri/src/commands.rs` and `ui/src/lib/api.ts`; list it in the architecture document |

## Setup

Windows 10 or 11, 64-bit, with Rust, Node.js, Visual Studio's C++ tools and Python (with `numpy`) for the
Python tests.

```powershell
scripts\setup.ps1        # OBS and FFmpeg into runtime\, NSIS into target\tools\; run again after changing the recorder
npm --prefix ui ci
```

To build the program into `out\app\` and the installer into `out\`: `scripts\package.ps1`.

To work on the window alone, with made-up data, in a browser: `npm --prefix ui run dev`.

To run the app, keep that running and, in a second terminal:

```powershell
$env:SKULLTAPE_HOME = "$PWD\out\dev"     # keeps your own settings and clips out of it
cargo run --manifest-path src-tauri\Cargo.toml
```

`SKULLTAPE_HOME` does not change which CS2 folder is used. To keep away from the real game, also set
`SKULLTAPE_TARGETS` (see the architecture document).

## Tests

| Command | Covers |
|---|---|
| `cargo test --workspace` | The crates: round logic, replayed game data, library and retention, media (needs `runtime\`). Also rewrites `ui/src/lib/bindings/` |
| `cargo test --manifest-path src-tauri\Cargo.toml` | The app's own logic (needs `ui\dist`, so build the UI first) |
| `npm --prefix ui run check` | Types and Svelte warnings |
| `npm --prefix ui test` | UI logic |
| `python tests\sim_match.py` | A made-up match through the real engine, recorder and FFmpeg, checked frame by frame |
| `cargo build --release -p skulltape-recorder --example standin`, then `python crates\recorder\tests\live.py` | The recorder with a stand-in game and voice app |
| `node tests\app_window.mjs` | The real app window on a made-up library: waveforms, markers, trim, keys, export, unsaved settings, memory. How to build for it is at the top of the file |
| `python tests\demo_library.py` | Not a test: makes a library of made-up matches to work with |
| `python tests\fps_cost.py` | FPS cost with the real game |

The stand-in tests open small windows and play quiet tones for about a minute each. Never let a test write
into the real CS2 folder.

Before a pull request:

```powershell
cargo fmt --all
cargo fmt --manifest-path src-tauri\Cargo.toml
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --manifest-path src-tauri\Cargo.toml --all-targets -- -D warnings
```

Commit changes to `ui/src/lib/bindings/` together with the type change that caused them.

## Style

- Short plain comments that say why.
- Errors and warnings are plain sentences that a user can act on. British spelling.
- Text in the app is for players: short labels, no reasons or internals. What a setting does goes in its hover
  `hint`. Only what can cost clips, FPS or privacy stays visible.
- Small files. No new dependency without a real reason.
- Assume nothing about one PC: drives, folders, graphics card, microphone, voice app.
- Do not copy or translate code from projects whose licence does not allow it here. One is
  [Segra](https://github.com/Segergren/Segra) (GPL 2), another recorder: we studied how it behaves and used none of its code.

## Reporting a bug

Use **Copy diagnostics** (Help menu, or Settings) and paste it into a
[bug report](https://github.com/peterzyin/skulltape/issues/new/choose), with what you did, what you expected and
what happened. It leaves out user and PC names, Steam IDs and tokens, but read it before you post it. Do not
attach recordings or game data logs that hold other people's voices, names or Steam IDs.

## Licence of contributions

Contributions are under GPL-3.0-only; sign your commits off with `git commit -s` to say you may give them
under it.
