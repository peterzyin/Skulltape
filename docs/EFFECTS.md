# Effects

What an export can look like, and how each effect is drawn. For contributors; the switches explain themselves
in the app.

Effects are drawn by the player and **on export**. A clip's own file never changes: `Clip::effects` holds the values, in the
JSON file beside it.

## Who does what

| Part | Does |
|---|---|
| `crates/types/src/effects.rs` | Every value once: field, default, limits, name, hint (`TABLE`), those of the keys in `effects/keys.rs`. The panel, the check of presets and the agent interface all read it |
| `crates/effects` | Draws. No files and no FFmpeg: pictures and samples in, pictures and samples out |
| `crates/media` | Decodes with FFmpeg, sends each frame through `crates/effects`, encodes |
| `ui/src/lib/effects` | The live picture in the player: the same formulas in TypeScript, drawn by the browser |
| `crates/types/presets`, `crates/types/key-presets` | The presets that come with Skulltape, one JSON file each |

The formulas exist twice, so a test pins them: `cargo test -p skulltape-effects` writes sample values to
`ui/src/lib/effects/samples.json`, and `npm --prefix ui test` checks the TypeScript against them.

## In the player

| What | How |
|---|---|
| Slow motion | Live. The video runs slower at the kills, and the tracks are made longer beforehand (`time.ts`, `player/retime.ts`). The player and the timeline stay in the time of the recording |
| Motion blur, and the frames in between of slow motion | Made in the background, and drawn over the video once they are there |
| Everything else | Live, on top. Glow and sharpening only come close to the export |

The background work is `crates/media/src/motion.rs`. A clip falls into parts of one second of the recording, 540
high, without sound and without any other effect. The name of a part's file is a hash of everything that decides how
it looks, so a change makes only the parts that it touches, and an undo finds the old ones. They are kept in
`cache/motion`, 1 GB at most.

`effects/motion.svelte.ts` asks for the missing parts, from the playhead on and inside the trim; a jump changes where
it goes on. Only one job runs, on the lowest priority. An export ends it, and it does not run beside CS2.
`player/strip.ts` decodes the parts with WebCodecs and shows the frame that belongs to the time of the video. Where a
part is missing, the video itself shows.

## Order

Always on `Effects::effective()`, which limits the values and works in the strength.

1. Time: slow motion, motion blur
2. Place: zoom, shake, shape
3. RGB split
4. Sharpen
5. Glow
6. Colour
7. Vignette
8. Flash
9. Black bars
10. Key overlay

## Formulas

`t` is the time in the finished video, in ms. `H` is the height of the finished picture; `px = H / 1080`.
Colours run from 0 to 1 as stored in the video (sRGB-like, not linear). `clamp` is to 0..1.
`smooth(x) = x*x*(3 - 2*x)` with `x` clamped.

**Kills.** `timing.onKills` picks them: all, only headshots, or only the last one. Each is moved by
`timing.offsetMs`, then by the slow motion to its place in the finished video: `k`. With `d = t - k`:

```
hold(d, in, hold, out) = 0                                  d < 0
                         1 - (1 - d/in)^3                   d < in
                         1                                  d < in + hold
                         1 - smooth((d - in - hold) / out)  d < in + hold + out
                         0                                  after that
fall(d, length)        = (1 - d/length)^2 for 0 <= d < length, else 0
```

Where several kills overlap, the largest value counts.

**Slow motion.** In the time of the recording `u`, with a kill at `q`: speed is `speed / 100` from `q - beforeMs`
to `q + holdMs`, and returns to 1 over `easeMs` on each side with `smooth`. Where kills overlap, the slowest
counts. The finished time is the integral of `1 / speed(u)`.

**Motion blur.** The shutter is open for `amount` percent of a frame of the finished video, centred on the frame.
With `x` from 0 (opens) to 1 (closes), the weight of a moment is 1 (*Even*), `exp(-((x - 0.5) / 0.25)^2 / 2)`
(*Soft*) or `0.1 + 0.9 * x` (*Trail*).

**Zoom.** `scale = 1 + amount/100 * hold(d, inMs, holdMs, outMs)`, around the centre, where the crosshair is.

**Shake.** With `s = amount * px * fall(d, lengthMs)` and `p = 2*pi * speed * t/1000`:

```
x = s * (0.6 * sin(p)           + 0.4 * sin(1.7 * p + 1.3))
y = s * (0.6 * sin(1.2 * p + 2.1) + 0.4 * sin(2.1 * p + 0.7))
scale is also multiplied by 1 + 2*s/H, so that no edge shows
```

**RGB split.** `s = amount * px * (always ? 1 : fall(d, lengthMs))`: red moves right by `s`, blue left.

**Sharpen.** `c + 1.5 * amount/100 * (c - average of the 3 x 3 pixels around it)`

**Glow.** `b = blur(max(0, c - T) / (1 - T))` with `T = threshold/100` (at most 0.99) and a Gaussian of
`sigma = size/100 * H`. Then `1 - (1 - c) * (1 - amount/100 * b)`.

**Colour.** Per channel, then across them:

```
c = c * 2^(exposure / 2.2) * white     white = 1 + 0.2*temperature/100 (red)
                                               1 - 0.1*tint/100        (green)
                                               1 - 0.2*temperature/100 (blue)
c = (c - 0.5) * (1 + contrast/100) + 0.5
c = clamp(lift + c * (1 - lift))       lift = 0.25 * fade/100
L = 0.2126 R + 0.7152 G + 0.0722 B
c = clamp(L + saturation/100 * (c - L))
```

**Vignette.** `r` is the distance from the centre, 1 in the corners of the picture (an ellipse, like CSS
`farthest-corner`). `inner = 0.95 * (1 - size/100)`. The picture is multiplied by
`1 - amount/100 * smooth((r - inner) / (1 - inner))`.

**Flash.** Mixes in the colour by `amount/100 * fall(d, lengthMs)`.

**Frame.** Shapes keep the full height and cut the sides, to an even width: 9:16, 4:5 or 1:1. Bars cover
`bars/2` percent of the height above and below.

**Key overlay.** It has a tab of its own. Its values are in `effects/keys.rs`, and lengths there are percent of a
key: one unit is the height of a key, `size/100 * H`. The export draws it in `crates/effects/src/overlay`, the
player in `ui/src/components/keys` with `ui/src/lib/effects/keys.ts` and `keycap.ts`.

- *Where the keys are* (`boxes`): as on a keyboard. `topOffset` and `bottomOffset` push the first and the last row
  sideways against the middle one, and `moved` holds single keys that were moved or made wider. The mouse stands
  0.45 units right of the last key and is moved as one, by the left button.
- *Where the block is* (`block`): its middle is at `x`, `y` percent of the picture, turned by `turn`. It always stays inside
  the picture: it shrinks when it is too large, and is pushed back in at an edge. It lies above the bars, and zoom and
  shake do not move it.
- *One key* (`paints`), from the lowest: glow, side (`depth`), face, outline inside the edge, writing. `corners` is a share of
  the key's height, so 50 is a circle. `slant` leans each key, the mouse as one. A pressed key grows by `grow`, and
  sinks by 80% of `depth`.
- *Writing*: `textSize` for one letter, `wordSize` for more, made smaller where they do not fit. The fonts are in
  `crates/effects/assets`, without kerning tables, so that the browser and the export set the same text; `spacing` is
  added between letters. Inter has the letters that another font lacks. With *Auto*, a pressed key has black letters on a
  light colour (`L > 0.45`), white ones otherwise.
- *Without fill and outline* the letters glow instead of the key, the mouse becomes M1 and M2, and the space bar a line.
- *Light*: a key is lit from its press to its release, at least 90 ms, then goes dark over `fadeMs`, linearly. Pressed and
  not pressed fade into each other. `offsetMs` moves the keys later. Keys follow the slow motion.
- `opacity` and the shadow work on the whole block as one.

## Add a value or an effect

1. A field with its default and a line in `TABLE`, `crates/types/src/effects.rs`. `cargo test -p skulltape-types`
   checks that they fit and tells the window. The panel shows it by itself.
2. Draw it in `crates/effects`.
3. If it can be shown live, the same formula in `ui/src/lib/effects`.
4. Write the formula here.

## Presets

A preset is a JSON file: `{ "name": "Clean", "effects": { "zoom": { "on": true, "amount": 8 } } }`. What it
leaves out is the default. Yours are in `%APPDATA%\Skulltape\presets`; put one that you were given there, or use
**Import** in the panel. Values are limited when they are read, so a preset can do no harm.

Looks of the key overlay are a list of their own: `crates/types/key-presets`, and yours in the folder `keys` beside your
effect presets. Neither kind changes what the other is about. Ours change only the look; which keys there are, their
rows, place and size (`KEY_LAYOUT`) stay as you have them. One that you saved brings all of it back.
