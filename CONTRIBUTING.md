# Contributing

Thanks for working on MovieStrip. The contract for behavior and public Rust APIs is [DESIGN.md](DESIGN.md). If a change disagrees with that file, update the design in the same PR and say why.

## Setup

```bash
git clone <your-fork-or-this-repo>
cd MovieStrip
# Rust 1.76+ and ffmpeg on PATH — see docs/running.md
cargo test
```

## Project map

| Path | Role |
| --- | --- |
| `src/main.rs` | CLI (`clap`), exit codes, default output path |
| `src/lib.rs` | Public re-exports |
| `src/probe.rs` | `ffmpeg -i` stderr → duration / codec / size / fps |
| `src/extract.rs` | Time-sliced FFmpeg workers, raw RGB24 pipe |
| `src/color.rs` | Prominent (mode) / average color, Lab names |
| `src/barcode.rs` | PNG / SVG / JSON writers |
| `tests/` | Integration + CLI (need FFmpeg; skip cleanly if missing) |
| `docs/` | Running and testing guides |

Do not add crates unless the change cannot be done with `std` plus what is already in `Cargo.toml` (`anyhow`, `clap`, `image`, `serde`, `serde_json`). In particular: no `ffmpeg-next` / libav, no `rayon`, no `tokio`, no color-quant crate. Parallelism is `std::thread::scope`. Decode is a system `ffmpeg` subprocess.

## How to change things

1. Branch from `main`.
2. Match the locked signatures in `DESIGN.md` unless the PR explicitly revises them.
3. Keep comments short and factual. Do not narrate the change in comments.
4. Format and test:

   ```bash
   cargo fmt
   cargo test
   cargo build --release
   ```

   `cargo clippy --all-targets -- -D warnings` is appreciated if you have clippy.

5. Open a PR with:
   - what user-visible behavior changed
   - how you tested it (`cargo test`, plus a real file if you touched extract/CLI)
   - any `DESIGN.md` amendment

## Style

- Errors: `anyhow` with context; no `unwrap()` on user input or FFmpeg output.
- Paths go through as `OsStr` (spaces in filenames).
- Prominent color is histogram **mode**, not mean, unless `ColorOpts.average` / `--average`.
- Never write temp frame files; stdout pipe only.
- Default workers stay `min(8, ncpu)`, or 4 when the source is 4K. Sequential extract when duration is unknown or `n < 30`.
- Decode skip is `Auto` (B-frames off; keyframes-only at 4K) unless `--full-decode`.

## What “good” looks like

- New behavior has a test. Pure logic lives in `#[cfg(test)]` next to the module. Anything that needs FFmpeg lives under `tests/` and **skips** (does not fail) when `ffmpeg` is missing.
- CLI help, flags, and README / `docs/running.md` stay in sync.
- A 6-second orange→blue fixture still names the first half warm and the last half blue-ish.

More on the suite: [docs/testing.md](docs/testing.md). How to run the binary: [docs/running.md](docs/running.md).
