use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use clap::Parser;
use moviestrip::{
    decode_plan, default_workers, extract_colors, name_color, probe, save_json, save_png, save_svg,
    ColorOpts, DecodeSkip, ExtractOpts, FrameJson, HwAccel, StripJson,
};

#[derive(Debug, Parser)]
#[command(
    name = "moviestrip",
    author,
    version,
    about = "Turn any video into a 1px-per-second prominent-color barcode",
    help_template = "\
{before-help}{name} {version}
{author-with-newline}{about-with-newline}
{usage-heading} {usage}

{all-args}{after-help}"
)]
struct Cli {
    /// Video file (any container/codec FFmpeg can decode)
    input: PathBuf,

    /// Output PNG path [default: <input-stem>.strip.png]
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Bar height in pixels
    #[arg(long, default_value_t = 160)]
    height: u32,

    /// Samples per second of timeline
    #[arg(long, default_value_t = 1.0)]
    fps: f64,

    /// Parallel FFmpeg workers [default: min(8, ncpu), or 4 for 4K]
    #[arg(long)]
    workers: Option<usize>,

    /// Analysis thumbnail size (square)
    #[arg(long, default_value_t = 32)]
    thumb: u32,

    /// Also write <output-stem>.json
    #[arg(long)]
    json: bool,

    /// Also write <output-stem>.svg
    #[arg(long)]
    svg: bool,

    /// FFmpeg binary
    #[arg(long, default_value = "ffmpeg")]
    ffmpeg: PathBuf,

    /// Disable hardware decode (VideoToolbox on macOS)
    #[arg(long)]
    no_hwaccel: bool,

    /// Decode keyframes only (much faster on 4K). Width stays 1 column/sec.
    #[arg(long, conflicts_with = "full_decode")]
    fast: bool,

    /// Decode every frame, including B-frames (slowest)
    #[arg(long)]
    full_decode: bool,

    /// Use mean color instead of prominent (mode) color
    #[arg(long)]
    average: bool,

    /// Keep letterbox / near-white pixels in the histogram
    #[arg(long)]
    no_ignore_letterbox: bool,

    /// Print probe info and timing
    #[arg(short, long)]
    verbose: bool,
}

fn resolve_ffmpeg(cli: &Path) -> Result<PathBuf> {
    if cli.components().count() > 1 || cli.is_absolute() {
        if cli.is_file() {
            return Ok(cli.to_path_buf());
        }
        bail!("ffmpeg not found at {}", cli.display());
    }
    match which_ffmpeg(cli) {
        Some(p) => Ok(p),
        None => {
            eprintln!(
                "error: ffmpeg not found on PATH (looked for `{}`)",
                cli.display()
            );
            eprintln!("install FFmpeg or pass --ffmpeg /path/to/ffmpeg");
            std::process::exit(2);
        }
    }
}

fn which_ffmpeg(name: &Path) -> Option<PathBuf> {
    let name = name.as_os_str();
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn run() -> Result<PathBuf> {
    let cli = Cli::parse();
    if cli.fps <= 0.0 {
        bail!("--fps must be > 0");
    }
    if cli.height == 0 {
        bail!("--height must be >= 1");
    }
    if cli.thumb < 2 {
        bail!("--thumb must be >= 2");
    }
    if !cli.input.is_file() {
        bail!("input is not a file: {}", cli.input.display());
    }

    let ffmpeg = resolve_ffmpeg(&cli.ffmpeg)?;
    let hwaccel = if cli.no_hwaccel {
        HwAccel::None
    } else {
        HwAccel::Auto
    };
    let decode_skip = if cli.full_decode {
        DecodeSkip::None
    } else if cli.fast {
        DecodeSkip::Keyframes
    } else {
        DecodeSkip::Auto
    };
    let color = ColorOpts {
        ignore_letterbox: !cli.no_ignore_letterbox,
        average: cli.average,
    };

    let t0 = Instant::now();
    let info = probe(&cli.input, &ffmpeg).context("probing video")?;
    let workers = cli
        .workers
        .unwrap_or_else(|| default_workers(info.width))
        .max(1);
    let plan = decode_plan(&info, decode_skip);
    if cli.verbose {
        eprintln!(
            "probe: codec={:?} {}x{} duration={:?}s fps={:?}  ({:.0} ms)",
            info.video_codec,
            info.width.unwrap_or(0),
            info.height.unwrap_or(0),
            info.duration_secs,
            info.fps,
            t0.elapsed().as_secs_f64() * 1000.0
        );
        eprintln!(
            "decode: {} workers, skip={}, lowres={}, hw={}",
            workers,
            plan.skip_frame.unwrap_or("none"),
            plan.lowres
                .map(|n| n.to_string())
                .unwrap_or_else(|| "off".into()),
            match hwaccel {
                HwAccel::None => "off",
                HwAccel::VideoToolbox | HwAccel::Auto => "videotoolbox",
            }
        );
    }

    let opts = ExtractOpts {
        sample_fps: cli.fps,
        thumb_size: cli.thumb,
        workers,
        ffmpeg,
        hwaccel,
        color,
        decode_skip,
    };

    if io::stderr().is_terminal() {
        eprint!(
            "analyzing {} ({}×{}, {}, {} workers, skip={}) …",
            cli.input.display(),
            info.width.unwrap_or(0),
            info.height.unwrap_or(0),
            info.video_codec.as_deref().unwrap_or("video"),
            workers,
            plan.skip_frame.unwrap_or("none")
        );
        let _ = io::stderr().flush();
    }

    let t1 = Instant::now();
    let colors = extract_colors(&cli.input, &opts).context("extracting colors")?;
    if colors.is_empty() {
        bail!("no samples extracted (video too short or no video stream)");
    }

    if io::stderr().is_terminal() {
        eprintln!(
            " {} samples in {:.2}s",
            colors.len(),
            t1.elapsed().as_secs_f64()
        );
    } else if cli.verbose {
        eprintln!(
            "extracted {} samples in {:.2}s",
            colors.len(),
            t1.elapsed().as_secs_f64()
        );
    }

    let output = cli.output.unwrap_or_else(|| {
        let stem = cli.input.file_stem().unwrap_or_default().to_string_lossy();
        cli.input
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("{stem}.strip.png"))
    });

    save_png(&output, &colors, cli.height)
        .with_context(|| format!("writing {}", output.display()))?;

    if cli.svg {
        let svg = output.with_extension("svg");
        save_svg(&svg, &colors, cli.height)
            .with_context(|| format!("writing {}", svg.display()))?;
        if cli.verbose {
            eprintln!("wrote {}", svg.display());
        }
    }

    if cli.json {
        let json_path = output.with_extension("json");
        let frames = colors
            .iter()
            .enumerate()
            .map(|(i, c)| FrameJson {
                t: i as f64 / cli.fps,
                rgb: c.to_hex(),
                name: name_color(*c).to_string(),
            })
            .collect();
        let doc = StripJson {
            source: cli.input.display().to_string(),
            duration_secs: info.duration_secs,
            sample_fps: cli.fps,
            codec: info.video_codec,
            width: info.width,
            height: info.height,
            frames,
        };
        save_json(&json_path, &doc).with_context(|| format!("writing {}", json_path.display()))?;
        if cli.verbose {
            eprintln!("wrote {}", json_path.display());
        }
    }

    if cli.verbose {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for c in &colors {
            let n = name_color(*c);
            if let Some(slot) = counts.iter_mut().find(|(k, _)| *k == n) {
                slot.1 += 1;
            } else {
                counts.push((n, 1));
            }
        }
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        eprint!("palette:");
        for (name, n) in counts.into_iter().take(8) {
            eprint!(" {name}={n}");
        }
        eprintln!();
    }

    Ok(output)
}

fn main() -> ExitCode {
    match run() {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}
