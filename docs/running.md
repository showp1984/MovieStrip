# Running MovieStrip

MovieStrip turns any video FFmpeg can decode into a horizontal color barcode: one pixel column per sample, painted with that sample’s prominent color. There is no `--width`. At the default `--fps 1`, width equals `floor(duration_seconds)`.

## Requirements

- **Rust 1.76+** (`rustc`, `cargo`) — [rustup](https://rustup.rs/)
- **FFmpeg on `PATH`** — MovieStrip shells out to it. `ffprobe` is not used.

macOS (Homebrew):

```bash
brew install ffmpeg rustup
rustup default stable
```

Confirm:

```bash
ffmpeg -version
rustc --version
```

## Build

From the repository root:

```bash
# debug (faster compile)
cargo build

# release (use this for real films — LTO, stripped)
cargo build --release
```

Binaries:

- debug: `target/debug/moviestrip`
- release: `target/release/moviestrip`

Install into `~/.cargo/bin`:

```bash
cargo install --path .
```

## Run

```bash
# next to the input: avatar.strip.png  (width = seconds at --fps 1)
moviestrip avatar.mkv

# explicit output, sidecars, probe chatter
moviestrip avatar.mkv -o avatar.strip.png --json --svg -v

# from the repo without installing
cargo run --release -- /path/to/movie.mkv --json
```

On success the PNG path is printed to stdout. Progress and `--verbose` go to stderr.

### CLI

```
moviestrip <INPUT>
    -o, --output <PATH>     default: <input-stem>.strip.png
    --height <px>           bar height (default 160)
    --fps <f64>             samples per second of timeline (default 1)
    --workers <n>           parallel FFmpeg decoders (default min(8, ncpu); 4 on 4K)
    --fast                  keyframes only (4K already does this)
    --full-decode           decode every frame, including B-frames
    --thumb <n>             analysis thumbnail, square (default 32)
    --json                  also write <output-stem>.json
    --svg                   also write <output-stem>.svg
    --ffmpeg <PATH>         FFmpeg binary (default: ffmpeg on PATH)
    --no-hwaccel            disable VideoToolbox (macOS)
    --average               mean color instead of prominent (mode)
    --no-ignore-letterbox   keep near-black / near-white pixels
    -v, --verbose           probe info, timing, top named colors
    -h, --help              print help (includes author)
    -V, --version           print version
```

Author (also on `-h`): `Dennis Rassmann <showp1984@gmail.com>`

| Exit | Meaning |
| --- | --- |
| 0 | PNG written; path on stdout |
| 1 | bad args, missing input, decode/write error |
| 2 | `ffmpeg` not found on `PATH` |

### Width and sample rate

- Default `--fps 1` → one column per second → width ≈ duration in seconds.
- `--fps 2` doubles width. `--fps 0.5` is one column every two seconds.
- A 2h 22m film at 1 Hz is about 8520×160. A 6-second clip is 6 pixels wide.

### 4K and large files

A 20 GB 4K film is slow because FFmpeg would otherwise decode every 4K frame (~24× more work than 1/sec). MovieStrip now:

- runs **several FFmpeg workers in parallel** (time-sliced; default 4 on 4K, 8 on HD)
- **skips B-frames** on HD, and **keyframes only** on 4K (`--fast` forces this at any resolution)
- uses **`-lowres`** on H.264 HD/4K so the decoder never builds a full-res frame
- tries **VideoToolbox** on macOS

The barcode is still one column per second: the `fps` filter holds the last decoded frame. Re-run a long 4K job with the new binary (`cargo build --release`). Use `--full-decode` only if you need every frame.

### Hardware decode

On macOS, workers try `-hwaccel videotoolbox` and retry that slice in software if it produces no frame. Use `--no-hwaccel` if VideoToolbox misbehaves. On short clips, software is often *faster* (init cost). On long H.264/HEVC features, VideoToolbox usually wins.

### Examples

A checked-in strip of [Big Buck Bunny](https://peach.blender.org/) (CC BY 3.0) is in [`examples/big-buck-bunny.strip.png`](../examples/big-buck-bunny.strip.png).

```bash
# typical film
moviestrip ~/Movies/Avatar-TheWayOfWater.mkv --json -v

# taller bar, half-second sampling (2× width)
moviestrip clip.mp4 --height 240 --fps 2 -o clip.strip.png

# mean color instead of mode (muddier, sometimes useful)
moviestrip clip.mp4 --average -o clip.average.png

# FFmpeg not on PATH
moviestrip clip.mp4 --ffmpeg /opt/homebrew/bin/ffmpeg
```

JSON sidecar (one object per sample):

```json
{
  "source": "clip.mp4",
  "duration_secs": 6.0,
  "sample_fps": 1.0,
  "codec": "h264",
  "width": 320,
  "height": 180,
  "frames": [
    { "t": 0.0, "rgb": "#E45C04", "name": "orange" },
    { "t": 1.0, "rgb": "#E45C04", "name": "orange" }
  ]
}
```

`width` / `height` in JSON are the **source video** frame size, not the barcode.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| `ffmpeg not found` (exit 2) | Install FFmpeg or pass `--ffmpeg /full/path/to/ffmpeg` |
| `input is not a file` | Path must be a real file, not a directory or URL |
| `no samples extracted` | File has no video stream, or duration &lt; 1 / `--fps` second |
| Garbled / black strip | Try `--no-hwaccel`. Check `-v` codec line. Exotic still-image “videos” may not decode. |
| Very narrow PNG | That is correct: width = sample count. A 10s clip is 10px wide. |
| Slow on a 3-hour / 4K file | Rebuild `--release`. 4K already uses keyframe-only decode + 4 workers. Force with `--fast`. Do not raise `--workers` above 4 on 4K — extra 4K decoders thrash RAM. `--full-decode` is the slow path. |

See [testing.md](testing.md) for how the suite synthesizes clips, and [CONTRIBUTING.md](../CONTRIBUTING.md) to change the tool.
