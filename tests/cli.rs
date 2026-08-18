//! CLI binary tests. Decode cases skip when `ffmpeg` is missing.

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::{cool, ensure_orange_blue, find_ffmpeg, warm};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_moviestrip"))
}

fn tmp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moviestrip-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn assert_help_text(flag: &str, stdout: &str) {
    assert!(
        stdout.contains("moviestrip") && stdout.contains("INPUT"),
        "{flag}: help text should mention the binary and INPUT\n{stdout}"
    );
    assert!(
        stdout.contains("--fast") && stdout.contains("--full-decode"),
        "{flag}: help should list decode-speed flags\n{stdout}"
    );
    assert!(
        stdout.contains("Dennis Rassmann") && stdout.contains("showp1984@gmail.com"),
        "{flag}: help should list the author\n{stdout}"
    );
}

#[test]
fn moviestrip_help_succeeds() {
    for flag in ["-h", "--help"] {
        let output = Command::new(bin())
            .arg(flag)
            .output()
            .unwrap_or_else(|e| panic!("spawn moviestrip {flag}: {e}"));
        assert!(
            output.status.success(),
            "moviestrip {flag} exited {}",
            output.status
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_help_text(flag, &stdout);
    }
}

#[test]
fn moviestrip_version_succeeds() {
    let output = Command::new(bin())
        .arg("--version")
        .output()
        .expect("spawn moviestrip --version");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("moviestrip"));
}

#[test]
fn missing_input_exits_one() {
    let output = Command::new(bin())
        .arg("/no/such/moviestrip-input-9f3a.mp4")
        .output()
        .expect("spawn moviestrip");
    assert_eq!(output.status.code(), Some(1));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("input is not a file"), "{err}");
}

#[test]
fn invalid_flags_exit_one() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping invalid_flags: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&ffmpeg);
    for args in [
        vec![dest.to_str().unwrap(), "--fps", "0"],
        vec![dest.to_str().unwrap(), "--height", "0"],
        vec![dest.to_str().unwrap(), "--thumb", "1"],
    ] {
        let output = Command::new(bin()).args(&args).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "args={args:?}");
    }
}

#[test]
fn missing_ffmpeg_binary_exits_two() {
    let Some(real) = find_ffmpeg() else {
        eprintln!("skipping missing_ffmpeg_binary: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&real);
    let output = Command::new(bin())
        .args([
            dest.to_str().unwrap(),
            "--ffmpeg",
            "moviestrip-no-such-ffmpeg",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{:?}", output.status);
}

#[test]
fn writes_png_json_svg_width_equals_samples() {
    let Some(ffmpeg) = find_ffmpeg() else {
        eprintln!("skipping writes_png_json_svg: ffmpeg not found on PATH");
        return;
    };
    let dest = ensure_orange_blue(&ffmpeg);
    let out = tmp_dir().join("clip.strip.png");
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(out.with_extension("json"));
    let _ = std::fs::remove_file(out.with_extension("svg"));

    let output = Command::new(bin())
        .args([
            dest.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--height",
            "40",
            "--json",
            "--svg",
            "--no-hwaccel",
            "--ffmpeg",
            ffmpeg.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        printed.trim().ends_with("clip.strip.png"),
        "stdout={printed}"
    );

    let img = image::open(&out).unwrap().to_rgb8();
    assert_eq!(img.height(), 40);
    assert!(
        img.width() >= 5,
        "expected width ≈ duration seconds, got {}",
        img.width()
    );

    let json_path = out.with_extension("json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let frames = doc["frames"].as_array().unwrap();
    assert_eq!(frames.len(), img.width() as usize);
    assert!(warm(frames[0]["name"].as_str().unwrap()));
    assert!(cool(frames.last().unwrap()["name"].as_str().unwrap()));

    let svg = std::fs::read_to_string(out.with_extension("svg")).unwrap();
    assert!(svg.contains("<svg "));
    assert_eq!(svg.matches("<rect ").count(), img.width() as usize);
}
