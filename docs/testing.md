# Testing

The suite is split so color/barcode/probe logic can run without FFmpeg, and decode/CLI tests skip when FFmpeg is not installed.

## Commands

```bash
# everything
cargo test

# library unit tests only (no FFmpeg, no binary)
cargo test --lib

# one integration crate
cargo test --test extract_synth
cargo test --test cli

# quieter
cargo test -- --nocapture
```

Release performance is not what `cargo test` measures (it uses the test profile). After extract changes, also:

```bash
cargo build --release
./target/release/moviestrip tests/fixtures/orange_blue.mp4 -o /tmp/ob.strip.png --json -v --no-hwaccel
```

Integration tests synthesize clips under the process temp directory (not `tests/fixtures/`) so the `cli` and `extract_synth` crates cannot clobber each other. Encoding tries libx264 then mpeg4.

## Layout

| Test | Kind | FFmpeg? | What it covers |
| --- | --- | --- | --- |
| `src/color.rs` | unit | no | mode vs average, letterbox / dark-scene, Lab names, hex |
| `src/barcode.rs` | unit | no | PNG pixels, SVG/JSON writers, empty/zero-height errors |
| `src/probe.rs` | unit | no | `ffmpeg -i` stderr parser (duration, codec tags, fps/tbr) |
| `src/extract.rs` | unit | no | sample count, worker split, hwaccel, 4K skip/lowres plan |
| `tests/extract_synth.rs` | integration | yes | 6s orange→blue extract, `--fps 2`, bad opts, missing file, workers |
| `tests/cli.rs` | CLI | yes | `-h`/`--help` (flags + author), barcode on disk, `--json`/`--svg`, validation exits |
| `tests/common/mod.rs` | helper | — | find FFmpeg, encode lavfi clips |

## Skip policy

If `ffmpeg` is not on `PATH`, integration and CLI tests that need a clip print a skip line and **return**. They must not `panic` or `assert` in that case. Unit tests (`cargo test --lib`) must always pass.

## Adding a test

**Pure function** (histogram, Lab, parser, range split): put it in the module’s `#[cfg(test)]` module. No I/O.

**Needs a video:**

1. Reuse `tests/common/mod.rs` (`find_ffmpeg`, `ensure_orange_blue`, `ensure_long_two_tone`).
2. If FFmpeg is missing, return early.
3. Assert names with a small allow-list (`orange|peach|gold`, `blue|navy|ocean`) — yuv420p is not bit-exact sRGB.
4. Do not commit `.mp4` or `*.strip.*` fixtures.

**Needs the binary:** use `env!("CARGO_BIN_EXE_moviestrip")`. Write outputs under `std::env::temp_dir()`, not into the crate.

## What the orange→blue clip guarantees

`color=c=0xE85D04` for 3s, then `color=c=0x1D4E89` for 3s, 320×180, yuv420p.

At `--fps 1` we expect ≥5 samples. The first three names are warm (`orange` / `peach` / `gold`); the last three are cool (`blue` / `navy` / `ocean`). PNG width equals the sample count — that is the “width = seconds” contract.

## CI sketch

GitHub Actions (`.github/workflows/ci.yml`) runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` with FFmpeg installed. Do not require `ffprobe`.
