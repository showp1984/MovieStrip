//! Probe a video with system FFmpeg (no ffprobe required).

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

#[derive(Clone, Debug, Default)]
pub struct MediaInfo {
    pub duration_secs: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
}

/// Run `ffmpeg -hide_banner -i <path>` and parse stderr.
///
/// A non-zero exit is normal: FFmpeg has no output file. Only spawn/exec
/// failures (missing binary, not executable) are returned as `Err`.
pub fn probe(path: &Path, ffmpeg: &Path) -> Result<MediaInfo> {
    let output = Command::new(ffmpeg)
        .arg("-hide_banner")
        .arg("-i")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("failed to execute ffmpeg at {}", ffmpeg.display()))?;

    Ok(parse_ffmpeg_stderr(&String::from_utf8_lossy(
        &output.stderr,
    )))
}

fn parse_ffmpeg_stderr(stderr: &str) -> MediaInfo {
    let (video_codec, width, height, fps) = match first_video_line(stderr) {
        Some(line) => {
            let size = parse_frame_size(line);
            (
                parse_video_codec(line),
                size.map(|(w, _)| w),
                size.map(|(_, h)| h),
                parse_fps(line),
            )
        }
        None => (None, None, None, None),
    };
    MediaInfo {
        duration_secs: parse_duration(stderr),
        width,
        height,
        fps,
        video_codec,
    }
}

/// `Duration: HH:MM:SS.xx` / `H:MM:SS.xx`. `Duration: N/A` and missing → `None`.
fn parse_duration(stderr: &str) -> Option<f64> {
    const KEY: &str = "Duration:";
    let rest = stderr
        .find(KEY)
        .map(|i| stderr[i + KEY.len()..].trim_start())?;
    if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("N/A") {
        return None;
    }
    parse_hms(take_timestamp(rest)?)
}

/// Accept `1:23:45.67` and `01:23:45.67` (fraction optional).
fn take_timestamp(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut colons = 0;
    let mut digits = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'0'..=b'9' => {
                digits += 1;
                i += 1;
            }
            b':' => {
                colons += 1;
                i += 1;
            }
            b'.' => i += 1,
            _ => break,
        }
    }
    if colons == 2 && digits >= 3 {
        Some(&s[..i])
    } else {
        None
    }
}

fn parse_hms(ts: &str) -> Option<f64> {
    let mut parts = ts.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !h.is_finite() || !m.is_finite() || !s.is_finite() {
        return None;
    }
    Some(h * 3600.0 + m * 60.0 + s)
}

fn first_video_line(stderr: &str) -> Option<&str> {
    let mut fallback = None;
    for line in stderr.lines() {
        if !line.contains("Video:") {
            continue;
        }
        if line.contains("Stream #") {
            return Some(line);
        }
        if fallback.is_none() {
            fallback = Some(line);
        }
    }
    fallback
}

fn parse_video_codec(line: &str) -> Option<String> {
    const KEY: &str = "Video:";
    let rest = line.find(KEY).map(|i| line[i + KEY.len()..].trim_start())?;
    let token = rest.split_whitespace().next()?.trim_end_matches(',');
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// Largest `WIDTHxHEIGHT` on the video line. Skips `0x…` codec tags (width 0)
/// and prefers a real frame size over tiny chroma blocks such as `8x8`.
fn parse_frame_size(line: &str) -> Option<(u32, u32)> {
    let bytes = line.as_bytes();
    let mut best: Option<(u32, u32, u64)> = None;
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let w_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'x' {
            continue;
        }
        let x_at = i;
        i += 1;
        if i >= bytes.len() || !bytes[i].is_ascii_digit() {
            continue;
        }
        let h_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let w: u32 = match line[w_start..x_at].parse() {
            Ok(w) => w,
            Err(_) => continue,
        };
        let h: u32 = match line[h_start..i].parse() {
            Ok(h) => h,
            Err(_) => continue,
        };
        if w == 0 || h == 0 {
            continue;
        }
        let area = u64::from(w) * u64::from(h);
        let bigger = match best {
            None => true,
            Some((_, _, a)) => area > a,
        };
        if bigger {
            best = Some((w, h, area));
        }
    }
    best.map(|(w, h, _)| (w, h))
}

/// `NN fps`, else `NN tbr`.
fn parse_fps(line: &str) -> Option<f64> {
    number_before(line, " fps").or_else(|| number_before(line, " tbr"))
}

fn number_before(hay: &str, marker: &str) -> Option<f64> {
    let pos = hay.find(marker)?;
    let tok = hay[..pos]
        .trim_end()
        .rsplit(|c: char| c.is_ascii_whitespace() || c == ',')
        .next()?;
    let v: f64 = tok.parse().ok()?;
    if v.is_finite() && v > 0.0 {
        Some(v)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'clip.mp4':
  Duration: 01:23:45.67, start: 0.000000, bitrate: 4000 kb/s
    Stream #0:0(und): Video: h264 (High) (avc1 / 0x31637661), yuv420p, 1920x1080 [SAR 1:1 DAR 16:9], 3999 kb/s, 23.98 fps, 24 tbr, 90k tbn
    Stream #0:1(und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo
";

    #[test]
    fn parses_duration_codec_size_and_fps() {
        let info = parse_ffmpeg_stderr(SAMPLE);
        assert!((info.duration_secs.unwrap() - 5025.67).abs() < 0.001);
        assert_eq!(info.video_codec.as_deref(), Some("h264"));
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.height, Some(1080));
        assert!((info.fps.unwrap() - 23.98).abs() < 0.001);
    }

    #[test]
    fn duration_na_is_none() {
        let info = parse_ffmpeg_stderr(
            "Duration: N/A, start: 0.000000\nStream #0:0: Video: mpeg2video, 720x576, 25 fps",
        );
        assert_eq!(info.duration_secs, None);
        assert_eq!(info.width, Some(720));
        assert_eq!(info.height, Some(576));
    }

    #[test]
    fn short_timestamp_without_leading_zero() {
        assert_eq!(
            parse_hms("1:23:45.5"),
            Some(1.0 * 3600.0 + 23.0 * 60.0 + 45.5)
        );
    }

    #[test]
    fn codec_tag_0x_is_not_chosen_as_frame_size() {
        let line = "Stream #0:0: Video: h264 (avc1 / 0x31637661), yuv420p, 1280x720, 25 fps";
        assert_eq!(parse_frame_size(line), Some((1280, 720)));
        assert_eq!(parse_video_codec(line).as_deref(), Some("h264"));
    }

    #[test]
    fn fps_falls_back_to_tbr() {
        let line = "Stream #0:0: Video: prores, 1920x1080, 23.98 tbr, 24 tbn";
        assert!((parse_fps(line).unwrap() - 23.98).abs() < 0.001);
    }

    #[test]
    fn no_video_stream_leaves_size_empty() {
        let info = parse_ffmpeg_stderr(
            "Duration: 00:00:10.00, start: 0.000000\n  Stream #0:0: Audio: aac, 48000 Hz",
        );
        assert!((info.duration_secs.unwrap() - 10.0).abs() < 0.001);
        assert_eq!(info.video_codec, None);
        assert_eq!(info.width, None);
        assert_eq!(info.height, None);
        assert_eq!(info.fps, None);
    }

    #[test]
    fn first_stream_video_line_wins() {
        let stderr = "\
    Stream #0:0: Video: hevc, 3840x2160, 24 fps
    Stream #0:1: Video: h264, 640x360, 30 fps
";
        let info = parse_ffmpeg_stderr(stderr);
        assert_eq!(info.video_codec.as_deref(), Some("hevc"));
        assert_eq!(info.width, Some(3840));
        assert_eq!(info.height, Some(2160));
    }
}
