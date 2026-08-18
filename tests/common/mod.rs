//! Shared helpers for integration tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const ORANGE: [u8; 3] = [0xE8, 0x5D, 0x04];
pub const BLUE: [u8; 3] = [0x1D, 0x4E, 0x89];

pub fn find_ffmpeg() -> Option<PathBuf> {
    let name = std::ffi::OsStr::new("ffmpeg");
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn encode_two_tone(
    ffmpeg: &Path,
    dest: &Path,
    codec: &str,
    pix_fmt: &str,
    half_secs: u32,
) -> Result<(), String> {
    let color_a = format!("color=c=0xE85D04:s=320x180:d={half_secs}");
    let color_b = format!("color=c=0x1D4E89:s=320x180:d={half_secs}");
    let total = (half_secs * 2).to_string();
    let output = Command::new(ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            &color_a,
            "-f",
            "lavfi",
            "-i",
            &color_b,
            "-filter_complex",
            "concat=n=2:v=1:a=0",
            "-pix_fmt",
            pix_fmt,
            "-c:v",
            codec,
            "-g",
            "1",
            "-bf",
            "0",
            "-t",
            &total,
        ])
        .arg(dest)
        .output()
        .map_err(|e| format!("failed to spawn ffmpeg ({codec}/{pix_fmt}): {e}"))?;

    if output.status.success()
        && dest.is_file()
        && dest.metadata().map(|m| m.len() > 0).unwrap_or(false)
    {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "ffmpeg -c:v {codec} -pix_fmt {pix_fmt} failed ({}): {stderr}",
            output.status
        ))
    }
}

fn encode_two_tone_fallback(ffmpeg: &Path, dest: &Path, half_secs: u32) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("mkdir: {e}"))?;
    }
    let attempts = [
        ("libx264", "yuv444p"),
        ("libx264", "yuv420p"),
        ("mpeg4", "yuv444p"),
        ("mpeg4", "yuv420p"),
    ];
    let mut errors = Vec::new();
    for (codec, pix) in attempts {
        match encode_two_tone(ffmpeg, dest, codec, pix, half_secs) {
            Ok(()) => return Ok(()),
            Err(e) => errors.push(e),
        }
    }
    Err(format!(
        "could not encode test clip:\n  {}",
        errors.join("\n  ")
    ))
}

fn temp_clip(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("moviestrip-{label}-{}.mp4", std::process::id()))
}

/// 3s orange + 3s blue (6s). One file per test process (cli vs extract_synth).
pub fn ensure_orange_blue(ffmpeg: &Path) -> PathBuf {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let dest = temp_clip("orange-blue");
        encode_two_tone_fallback(ffmpeg, &dest, 3).unwrap_or_else(|e| panic!("{e}"));
        dest
    })
    .clone()
}

/// 16s orange + 16s blue so `n >= 30` and multiple workers actually run.
pub fn ensure_long_two_tone(ffmpeg: &Path) -> PathBuf {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let dest = temp_clip("orange-blue-32s");
        encode_two_tone_fallback(ffmpeg, &dest, 16).unwrap_or_else(|e| panic!("{e}"));
        dest
    })
    .clone()
}

pub fn warm(name: &str) -> bool {
    matches!(name, "orange" | "peach" | "gold" | "red" | "brown")
}

pub fn cool(name: &str) -> bool {
    matches!(name, "blue" | "navy" | "ocean" | "teal" | "cyan" | "sky")
}
