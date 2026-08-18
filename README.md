# MovieStrip

Turn any video into a horizontal **color barcode** — one pixel column per second, painted with that second’s prominent color. A strip of deep ocean blues might be *Avatar: The Way of Water*; a run of sun-baked oranges might be *Dune*. You can often guess the film from the filmstrip alone.

## Requirements

- **Rust 1.76+** (to build from source)
- **FFmpeg on your `PATH`** — MovieStrip does not bundle FFmpeg and does not need `ffprobe`

Codec support is whatever your local `ffmpeg` can decode (H.264, HEVC, AV1, VP9, ProRes, DNxHD, MPEG-2, and so on).

## Documentation

- **[Running](docs/running.md)** — build, install, CLI, width = seconds, troubleshooting
- **[Contributing](CONTRIBUTING.md)** — setup, project map, PR checklist
- **[Testing](docs/testing.md)** — `cargo test`, fixtures, how to add coverage
- **[Changelog](CHANGELOG.md)**

## Install

```bash
cargo install --path .
```

From a clone, without installing:

```bash
cargo build --release
./target/release/moviestrip movie.mkv
```

## Usage

```
moviestrip <INPUT> [-o out.png] [--height 160] [--fps 1] [--workers N] [--thumb 32] [--json] [--svg] [--ffmpeg PATH] [--no-hwaccel] [--fast] [--full-decode] [--average] [--no-ignore-letterbox] [-v] [-h] [-V]
```

| Option | Default | Meaning |
| --- | --- | --- |
| `-o`, `--output <PATH>` | `<input-stem>.strip.png` | Output PNG path |
| `--height <px>` | `160` | Bar height in pixels |
| `--fps <f64>` | `1` | Samples per second of timeline |
| `--workers <n>` | `min(8, ncpu)` (4 on 4K) | Parallel FFmpeg workers |
| `--thumb <n>` | `32` | Analysis thumbnail size (square) |
| `--json` | off | Also write `<output-stem>.json` |
| `--svg` | off | Also write `<output-stem>.svg` |
| `--ffmpeg <PATH>` | `ffmpeg` on `PATH` | FFmpeg binary |
| `--no-hwaccel` | off | Disable hardware decode |
| `--fast` | auto on 4K | Keyframes only (much faster; still 1 column/sec) |
| `--full-decode` | off | Decode every frame, including B-frames |
| `--average` | off | Mean color instead of prominent (mode) |
| `--no-ignore-letterbox` | off | Keep letterbox / near-white pixels |
| `-v`, `--verbose` | off | Print probe info and timing |
| `-h`, `--help` | | Help, including author |
| `-V`, `--version` | | `moviestrip 0.1.0` |

## Example

[Big Buck Bunny](https://peach.blender.org/) (Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)) — one column per second, 9:56 → 596×80:

![MovieStrip of Big Buck Bunny](examples/big-buck-bunny.strip.png)

Sky and meadow greens, then the forest night, then the closing sky. Generated with:

```bash
moviestrip --fast --height 80 -o examples/big-buck-bunny.strip.png BigBuckBunny_320x180.mp4
```

On your own files:

```bash
moviestrip movie.mkv --json --svg
```

Writes `movie.strip.png` next to the input (plus `.svg` / `.json` if requested). The PNG path is printed to stdout.

## How it works

- Samples the timeline at **1 frame per second** by default (`--fps`)
- Each sample is downscaled to a **32×32** thumbnail (`--thumb`) so decode stays cheap
- The column color is the **histogram mode** — the most frequent (prominent) color, not a muddy average
- Near-black / near-white **letterbox and flash** pixels are ignored when enough picture remains
- Long files are split across **parallel FFmpeg workers** (default `min(8, ncpu)`, or 4 on 4K)
- B-frames are skipped; **4K uses keyframes only** (pass `--full-decode` for every frame)
- On macOS, workers try **VideoToolbox** hardware decode first and fall back to software
- Optional `--average` uses the mean color instead; `--json` / `--svg` write sidecar files

## Output

- **PNG** — width equals the number of samples (≈ duration in seconds at 1 Hz); height is `--height` (default 160). Each column is a solid color. A two-hour film is a 7200×160 barcode; a 6-second clip is only 6 pixels wide.
- **SVG** (`--svg`) — one 1 px-wide rectangle per sample
- **JSON** (`--json`) — per-second `#RRGGBB` plus a named color (`orange`, `navy`, …)

## Author

`Dennis Rassmann <showp1984@gmail.com>`

## License

MIT
