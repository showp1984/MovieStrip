# MovieStrip

Turn any video into a horizontal color barcode: **one pixel column per second**, colored with that second’s **prominent** (not average) frame color. A mostly-blue strip might be *Avatar: The Way of Water*; a warm orange strip might be *Dune* or a sunset-heavy film.

## Goals

- Support **most/all codecs** FFmpeg can decode (H.264, HEVC, AV1, VP9, ProRes, DNxHD, MPEG-2, MPEG-4, Theora, …).
- High throughput on long features (2–3 hour files in well under the film’s runtime; typically minutes).
- One column per sampled second; default sample rate is **1 Hz**.
- Prominent color: “if the frame is mostly orange → orange,” not a muddy average of orange + black letterbox.
- Cross-platform CLI. macOS is the development target.

## Non-goals

- Scene detection, OCR, audio, or ML movie identification.
- A GUI.
- Linking libav/ffmpeg-next (fragile ABI, worse codec story than a system binary).
- Frame-accurate color (keyframe-seek error of ~0.5 s is acceptable).

## Locked tech stack

| Layer | Choice | Why |
|---|---|---|
| Language | **Rust** (edition 2021, `rustc` 1.76+) | Fast histogram + PNG encode; easy OS-thread fan-out; single static-ish binary |
| Decode | **System `ffmpeg` subprocess** (not libav bindings) | Whatever the user’s FFmpeg can decode, we can read. No link hell. `ffprobe` is not required; probe via `ffmpeg -i` stderr. |
| Pixel pipe | `fps=1,scale=32:32:flags=fast_bilinear` → raw `rgb24` on stdout | Decode is 99% of runtime. 32×32 is enough for a mode color and is ~3 KiB/s of pipe. |
| Parallelism | Time-sliced FFmpeg workers (`-ss` before `-i`, `-t`, `-frames:v`) | Multiple decoders on long files. Sequential fallback when duration is unknown. |
| HW accel | `-hwaccel videotoolbox` on macOS, auto-fallback to software | Large win on H.264/HEVC. Must retry the worker without it on failure. |
| Color | 5-bit/channel histogram **mode**, letterbox-aware | Prominent color. Average is opt-in only (`--average`). |
| Naming | Nearest neighbour in **CIE Lab (D65)** against a fixed 24-color palette | “orange”, “blue”, not `#1D4E89`. |
| Image | `image` crate, PNG only (plus optional SVG writer we own) | 7200×160 PNG is tiny. |
| CLI | `clap` derive | |
| Errors | `anyhow` | |
| JSON | `serde` / `serde_json` | Optional sidecar. |

**Do not add** rayon, ffmpeg-next, opencv, nokhwa, tokio, or a color-quant crate. Use `std::thread::scope` and a 32³ `u32` histogram on the stack/heap.

## Pipeline

```
input video
    │
    ├─ probe (ffmpeg -hide_banner -i FILE) → duration, WxH, codec, fps
    │
    ├─ split [0, duration) into N workers
    │
    └─ per worker:
           ffmpeg -ss START -t DUR -i FILE
                  -an -sn -dn
                  -vf fps=FPS:round=down,scale=THUMB:THUMB:flags=fast_bilinear
                  -frames:v COUNT -pix_fmt rgb24 -f rawvideo pipe:1
           │
           └─ each THUMB²×3 bytes → dominant_color() → Rgb
                    │
                    └─ stitch in timeline order
                            │
                            ├─ PNG: width = n_samples, height = --height
                            ├─ optional SVG
                            └─ optional JSON (per-second rgb + name)
```

Default `FPS = 1`, `THUMB = 32`, `height = 160`, `workers = min(8, ncpu)` (4 on 4K). HD skips B-frames; 4K decodes keyframes only.

If duration cannot be parsed, run **one** FFmpeg from t=0 until EOF and collect whatever frames arrive.

## Public Rust API

These signatures are the crate’s public contract. Change them only with a version bump and a note in the changelog.

### `src/color.rs`

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub fn from_rgb24(p: [u8; 3]) -> Self;
    pub fn to_hex(self) -> String;          // "#E85D04"
    pub fn to_rgb24(self) -> [u8; 3];
}

#[derive(Clone, Copy, Debug)]
pub struct ColorOpts {
    pub ignore_letterbox: bool,             // default true
    pub average: bool,                      // default false (prominent mode)
}

impl Default for ColorOpts { /* ignore_letterbox=true, average=false */ }

/// `raw` is packed RGB24, `width*height` pixels.
pub fn dominant_color(raw: &[u8], width: u32, height: u32, opts: ColorOpts) -> Rgb;

/// Nearest named color in CIE Lab. Returns a lowercase kebab name from the palette below.
pub fn name_color(c: Rgb) -> &'static str;
```

**Prominent algorithm (must follow):**

1. Iterate pixels. If `raw.len()` is not a multiple of 3, ignore a trailing remainder.
2. Quantize each channel `c >> 3` (5 bits) into a `32*32*32` histogram.
3. Letterbox / flash filter, only when `ignore_letterbox` and enough pixels remain:
   - A pixel is *near-black* if `max(r,g,b) < 18`.
   - A pixel is *near-white* if `min(r,g,b) > 245`.
   - First count all pixels. Then count non-black-non-white.
   - If the kept set is **≥ 35%** of pixels, histogram **only the kept set**. Otherwise use all pixels (dark scene, e.g. space / night / Avatar deep water).
4. If `average` is true: return the mean of the (possibly filtered) pixels, not the mode.
5. Otherwise the bin with the highest count wins. Ties → lowest index.
6. Dequantize a winning bin `(R,G,B)` as `((v << 3) + 4)` per channel (bin center).
7. Empty input → `Rgb::BLACK`.

**Palette for `name_color`** (sRGB → Lab, D65, nearest Euclidean Lab). Keep this exact table:

| RGB | name |
|---|---|
| 0,0,0 | `black` |
| 128,128,128 | `gray` |
| 192,192,192 | `silver` |
| 255,255,255 | `white` |
| 139,0,0 | `dark-red` |
| 224,27,36 | `red` |
| 232,93,4 | `orange` |
| 244,162,97 | `peach` |
| 244,211,94 | `yellow` |
| 201,162,39 | `gold` |
| 139,90,43 | `brown` |
| 92,64,51 | `dark-brown` |
| 45,106,79 | `green` |
| 64,154,22 | `lime` |
| 0,128,128 | `teal` |
| 0,188,212 | `cyan` |
| 0,122,165 | `ocean` |
| 29,78,137 | `blue` |
| 11,29,54 | `navy` |
| 135,206,235 | `sky` |
| 106,13,173 | `purple` |
| 199,21,133 | `magenta` |
| 255,143,163 | `pink` |
| 230,213,184 | `beige` |

Lab conversion: sRGB IEC 61966-2-1 (gamma 2.4), D65, CIE 1976. No extra crates.

### `src/probe.rs`

```rust
#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub duration_secs: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
}

/// Run `ffmpeg -hide_banner -i <path>` (no output). Non-zero exit is normal.
/// Parse stderr for Duration, first Video: stream (codec, WxH, fps/tbr).
pub fn probe(path: &std::path::Path, ffmpeg: &std::path::Path) -> anyhow::Result<MediaInfo>;
```

Duration line: `Duration: HH:MM:SS.xx` or `Duration: N/A` → `None`.
Video: first `Video:` after a `Stream #`. Codec is the token after `Video:`. Size is the first `\d+x\d+` that is not a chroma or SAR field. Prefer `fps` then `tbr`.

### `src/extract.rs`

```rust
#[derive(Clone, Debug)]
pub struct ExtractOpts {
    pub sample_fps: f64,          // default 1.0, must be > 0
    pub thumb_size: u32,          // default 32, must be >= 2
    pub workers: usize,           // default min(8, available_parallelism)
    pub ffmpeg: std::path::PathBuf,
    pub hwaccel: HwAccel,         // Auto on macOS → VideoToolbox then software
    pub color: crate::color::ColorOpts,
    pub decode_skip: DecodeSkip,  // Auto: noref; 4K+ → nokey
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HwAccel { Auto, None, VideoToolbox }

pub fn extract_colors(
    path: &std::path::Path,
    opts: &ExtractOpts,
) -> anyhow::Result<Vec<crate::color::Rgb>>;
```

Worker FFmpeg arguments (order matters; `-ss` **before** `-i`):

```
<ffmpeg> -hide_banner -loglevel error -nostdin -threads 0
         [-hwaccel videotoolbox]
         [-skip_frame noref|nokey]
         [-lowres 1|2]                    # h264/mpeg HD+ only
         -ss <start>                      # omit if start == 0
         -t <dur>
         -i <path>
         -map 0:v:0 -an -sn -dn
         -vf fps=<sample_fps>:round=down,scale=<thumb>:<thumb>:flags=fast_bilinear
         -frames:v <count>
         -pix_fmt rgb24 -f rawvideo pipe:1
```

Stdin must be null. Read stdout to EOF. Each frame is `thumb*thumb*3` bytes. Run `dominant_color` per frame. If a VideoToolbox worker fails (non-zero and no/short stdout), **retry that worker in software**. If software fails, return the error including ffmpeg stderr (truncate to 4 KiB).

Expected count: `n = floor(duration * sample_fps)` when duration is known. Last partial second is dropped (a 10.4 s file at 1 Hz → 10 colors).

Progress: if stderr is a TTY, workers may stay quiet; the CLI prints totals.

### `src/barcode.rs`

```rust
pub fn render_png(colors: &[crate::color::Rgb], height: u32) -> image::RgbImage;
pub fn save_png(path: &std::path::Path, colors: &[crate::color::Rgb], height: u32) -> anyhow::Result<()>;
pub fn save_svg(path: &std::path::Path, colors: &[crate::color::Rgb], height: u32) -> anyhow::Result<()>;

#[derive(serde::Serialize)]
pub struct StripJson {
    pub source: String,
    pub duration_secs: Option<f64>,
    pub sample_fps: f64,
    pub codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frames: Vec<FrameJson>,
}

#[derive(serde::Serialize)]
pub struct FrameJson {
    pub t: f64,          // seconds
    pub rgb: String,     // "#RRGGBB"
    pub name: String,
}

pub fn save_json(path: &std::path::Path, doc: &StripJson) -> anyhow::Result<()>;
```

PNG: width = `colors.len()` (minimum 1; empty input is an error), height = `height` (minimum 1). Column `x` is solid `colors[x]`.

SVG: `viewBox="0 0 N H"`, one `<rect x="{i}" y="0" width="1" height="{H}" fill="#rrggbb"/>` per column. No extra groups.

### CLI (`src/main.rs`)

```
moviestrip <INPUT>
    -o, --output <PATH>     default: <input-stem>.strip.png
    --height <px>           default 160
    --fps <f64>             default 1.0
    --workers <n>           default min(8, ncpu); 4K default min(4, ncpu)
    --thumb <n>             default 32
    --json                  also write <output-stem>.json
    --svg                   also write <output-stem>.svg
    --ffmpeg <path>         default: ffmpeg on PATH
    --no-hwaccel
    --fast                  keyframes only (4K is this by default)
    --full-decode           every frame, including B-frames
    --average               mean color instead of prominent
    --no-ignore-letterbox
    -v, --verbose
```

Exit 2 if ffmpeg is missing. Exit 1 for other errors. Print the output path on success.

## Tests

See [docs/testing.md](docs/testing.md). The suite must keep:

1. Solid orange / blue naming, letterbox ignored, PNG column pixels.
2. Integration (skip if FFmpeg is missing): 3 s `#E85D04` + 3 s `#1D4E89` names warm then cool; PNG width equals sample count.

## Performance budget

- 32×32 histogram is microseconds; do not SIMD it.
- Never decode at full resolution.
- Never write temp frame files; stdout pipe only.
- Default workers ≤ 8 so VideoToolbox is not oversubscribed.
- Release profile: `lto = true`, `codegen-units = 1`, `opt-level = 3`.
