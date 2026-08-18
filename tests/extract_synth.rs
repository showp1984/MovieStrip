//! Integration: synthesize clips and extract barcodes.
//!
//! Skips (does not fail) when `ffmpeg` is not on PATH.

mod common;

use std::path::Path;

use moviestrip::{
    extract_colors, name_color, probe, render_png, ColorOpts, DecodeSkip, ExtractOpts, HwAccel,
};

use common::{cool, ensure_long_two_tone, ensure_orange_blue, find_ffmpeg, warm, BLUE, ORANGE};

fn opts(ffmpeg: impl Into<std::path::PathBuf>, fps: f64, workers: usize) -> ExtractOpts {
    ExtractOpts {
        sample_fps: fps,
        thumb_size: 32,
        workers,
        ffmpeg: ffmpeg.into(),
        hwaccel: HwAccel::None,
        color: ColorOpts::default(),
        decode_skip: DecodeSkip::None,
    }
}

#[test]
fn extract_synth_orange_then_blue() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping extract_synth: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&ffmpeg);
    let colors = extract_colors(&dest, &opts(ffmpeg, 1.0, 1)).unwrap_or_else(|e| {
        panic!("extract_colors failed: {e:#}");
    });

    assert!(
        colors.len() >= 5,
        "expected at least 5 samples at 1 Hz from a 6 s clip, got {}",
        colors.len()
    );

    let named: Vec<(&str, String)> = colors
        .iter()
        .map(|c| (name_color(*c), c.to_hex()))
        .collect();

    for (i, (name, hex)) in named.iter().take(3).enumerate() {
        assert!(
            warm(name),
            "sample {i} should be orange/peach/gold (source #{:02X}{:02X}{:02X}), got {name} ({hex})",
            ORANGE[0],
            ORANGE[1],
            ORANGE[2]
        );
    }

    let n = named.len();
    for (offset, (name, hex)) in named.iter().rev().take(3).enumerate() {
        let i = n - 1 - offset;
        assert!(
            cool(name),
            "sample {i} should be blue/navy/ocean (source #{:02X}{:02X}{:02X}), got {name} ({hex})",
            BLUE[0],
            BLUE[1],
            BLUE[2]
        );
    }

    let img = render_png(&colors, 160);
    assert_eq!(
        img.width() as usize,
        colors.len(),
        "PNG width must equal sample count"
    );
}

#[test]
fn extract_double_fps_roughly_doubles_samples() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping extract_double_fps: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&ffmpeg);
    let at_1 = extract_colors(&dest, &opts(ffmpeg.clone(), 1.0, 1)).unwrap();
    let at_2 = extract_colors(&dest, &opts(ffmpeg, 2.0, 1)).unwrap();
    assert!(
        at_2.len() >= at_1.len() * 2 - 1,
        "1 Hz → {} samples, 2 Hz → {}",
        at_1.len(),
        at_2.len()
    );
}

#[test]
fn probe_reports_h264_and_duration() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping probe_reports: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&ffmpeg);
    let info = probe(&dest, &ffmpeg).unwrap();
    assert!(
        info.duration_secs.unwrap() >= 5.5 && info.duration_secs.unwrap() <= 6.5,
        "duration={:?}",
        info.duration_secs
    );
    assert_eq!(info.width, Some(320));
    assert_eq!(info.height, Some(180));
    let codec = info.video_codec.unwrap_or_default();
    assert!(
        codec.contains("h264") || codec.contains("mpeg4") || codec.contains("mp4"),
        "codec={codec}"
    );
}

#[test]
fn extract_missing_file_errors() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping extract_missing_file: ffmpeg not found on PATH");
        return;
    };
    let err = extract_colors(
        Path::new("/no/such/moviestrip-input-9f3a.mp4"),
        &opts(ffmpeg, 1.0, 1),
    );
    assert!(err.is_err(), "expected error for missing file");
}

#[test]
fn extract_parallel_workers_matches_serial() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping extract_parallel_workers: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_long_two_tone(&ffmpeg);
    let serial = extract_colors(&dest, &opts(ffmpeg.clone(), 1.0, 1)).unwrap();
    let parallel = extract_colors(&dest, &opts(ffmpeg, 1.0, 4)).unwrap();
    assert!(
        serial.len() >= 30,
        "32 s clip should yield >= 30 samples, got {}",
        serial.len()
    );
    assert!(
        parallel.len() + 2 >= serial.len() && serial.len() + 2 >= parallel.len(),
        "worker split should stay within ±2 samples (serial {}, parallel {})",
        serial.len(),
        parallel.len()
    );
    assert!(warm(name_color(serial[0])));
    assert!(cool(name_color(*serial.last().unwrap())));
    assert_eq!(name_color(serial[0]), name_color(parallel[0]));
    assert_eq!(
        name_color(*serial.last().unwrap()),
        name_color(*parallel.last().unwrap())
    );
}
