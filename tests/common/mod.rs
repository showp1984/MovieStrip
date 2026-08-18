//! Shared helpers for integration tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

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

pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn encode_two_tone(ffmpeg: &Path, dest: &Path, codec: &str, half_secs: u32) -> Result<(), String> {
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
            "yuv420p",
            "-c:v",
            codec,
            "-t",
            &total,
        ])
        .arg(dest)
        .output()
        .map_err(|e| format!("failed to spawn ffmpeg ({codec}): {e}"))?;

    if output.status.success() && dest.is_file() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "ffmpeg -c:v {codec} failed ({}): {stderr}",
            output.status
        ))
    }
}

fn encode_two_tone_fallback(ffmpeg: &Path, dest: &Path, half_secs: u32) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("mkdir fixtures: {e}"))?;
    }
    match encode_two_tone(ffmpeg, dest, "libx264", half_secs) {
        Ok(()) => Ok(()),
        Err(first) => encode_two_tone(ffmpeg, dest, "mpeg4", half_secs).map_err(|second| {
            format!("could not encode test clip\n  libx264: {first}\n  mpeg4: {second}")
        }),
    }
}

/// 3s orange + 3s blue (6s). Reused by extract and CLI tests.
pub fn ensure_orange_blue(ffmpeg: &Path) -> PathBuf {
    let dest = fixtures_dir().join("orange_blue.mp4");
    encode_two_tone_fallback(ffmpeg, &dest, 3).unwrap_or_else(|e| panic!("{e}"));
    dest
}

/// 16s orange + 16s blue so `n >= 30` and multiple workers actually run.
pub fn ensure_long_two_tone(ffmpeg: &Path) -> PathBuf {
    let dest = fixtures_dir().join("orange_blue_32s.mp4");
    encode_two_tone_fallback(ffmpeg, &dest, 16).unwrap_or_else(|e| panic!("{e}"));
    dest
}

pub fn warm(name: &str) -> bool {
    matches!(name, "orange" | "peach" | "gold")
}

pub fn cool(name: &str) -> bool {
    matches!(name, "blue" | "navy" | "ocean")
}
