<img src="ui/src/assets/logo.svg" alt="" width="96">

# Skulltape

Play CS2. Skulltape saves a clip of every round in which you get a kill.

![An ace in the clip library](docs/images/library.png)

**[Download for Windows](https://github.com/peterzyin/skulltape/releases)** · free and open source

## What it does

- **Clips by themselves.** Sorted by match, with the score, your K/D/A and a marker on every kill. A hotkey also keeps a
  round without a kill.
- **Sound you can change later.** The game, your voice app and your microphone are separate tracks.
- **Ready to share.** Trim, then copy a clip in original quality or under a size limit you choose.
- **Montages.** Drag clips into one timeline and export one video.
- **Effects.** Slow motion, zoom, shake, motion blur and more, on your kills or the whole clip. Your pressed keys can be
  shown too.
- **Themes.** Six to choose from, or your own two colours.

![Four clips in one montage, with effects beside it](docs/images/montage.png)

## Start

1. Install Skulltape and follow the setup. Windows will warn you, because the installer has no Windows signature.
   Each release lists checksums (`SHA256SUMS`) to compare.
2. Set CS2 to **Fullscreen Windowed**, and restart it if it was running.
3. Play. Your clips are in Skulltape afterwards.

Needs Windows 10 or 11, 64-bit.

## What it changes on your PC

- **One config file in the CS2 folder**, so that CS2 reports rounds and kills. The uninstaller removes it.
- **Nothing inside the game.** It records the CS2 window and does not read the game's memory.
- **Your clips stay on your PC.** No account, no uploads, no telemetry.
- **It asks GitHub for updates**, never while CS2 runs, and installs one only when you press Update. You can turn this off.
- **Recording your keys is off** until you switch it on. No anti-cheat has approved it, so ask your league first.
  [Details](docs/FAQ.md#what-does-record-keys-save)

Skulltape is young and has not been through long everyday use yet. [Known limits](docs/FAQ.md#known-limits)

## More

- [Questions and answers](docs/FAQ.md)
- [Use it with an AI agent](docs/AGENTS-INTERFACE.md): off until you switch it on
- [Build it or help](CONTRIBUTING.md), [how it works](docs/ARCHITECTURE.md)

## Licence

[GPL-3.0-only](LICENSE). It uses OBS Studio and FFmpeg, see [third-party software](docs/THIRD-PARTY.md).

Skulltape is not affiliated with or endorsed by Valve. CS2's weapon and kill icons are © Valve Corporation and are not
covered by Skulltape's licence: [ui/src/assets/cs2](ui/src/assets/cs2/README.md).
