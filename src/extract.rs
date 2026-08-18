//! Time-sliced FFmpeg extraction of 1 fps (default) 32×32 RGB frames.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};

use crate::color::{ColorOpts, Rgb};
use crate::probe::MediaInfo;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HwAccel {
    Auto,
    None,
    VideoToolbox,
}

/// How aggressively FFmpeg may skip frames while decoding.
///
/// The `fps` filter still emits one sample per `--fps` second (it holds the
/// last decoded frame). Skipping only changes *which* source frame paints
/// that second — not the barcode width.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DecodeSkip {
    /// B-frames skipped; 4K and above also skip to keyframes.
    #[default]
    Auto,
    /// Decode every frame (slowest, previous behaviour).
    None,
    /// Skip non-reference frames (typically B-frames).
    BFrames,
    /// Decode keyframes only (fastest; colour may be up to one GOP stale).
    Keyframes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodePlan {
    /// FFmpeg `-skip_frame` value, if any (`noref` / `nokey`).
    pub skip_frame: Option<&'static str>,
    /// H.264/MPEG `-lowres` factor (`1` = 1/2, `2` = 1/4).
    pub lowres: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct ExtractOpts {
    pub sample_fps: f64,
    pub thumb_size: u32,
    pub workers: usize,
    pub ffmpeg: PathBuf,
    pub hwaccel: HwAccel,
    pub color: ColorOpts,
    pub decode_skip: DecodeSkip,
}

impl Default for ExtractOpts {
    fn default() -> Self {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(1, 8);
        Self {
            sample_fps: 1.0,
            thumb_size: 32,
            workers,
            ffmpeg: PathBuf::from("ffmpeg"),
            hwaccel: HwAccel::Auto,
            color: ColorOpts::default(),
            decode_skip: DecodeSkip::Auto,
        }
    }
}

/// Resolve skip-frame / lowres from the probed stream and `--fast` / `--full-decode`.
pub fn decode_plan(info: &MediaInfo, skip: DecodeSkip) -> DecodePlan {
    let width = info.width.unwrap_or(0);
    let skip_frame = match skip {
        DecodeSkip::None => None,
        DecodeSkip::BFrames => Some("noref"),
        DecodeSkip::Keyframes => Some("nokey"),
        DecodeSkip::Auto => {
            if width >= 2560 {
                Some("nokey")
            } else {
                Some("noref")
            }
        }
    };
    DecodePlan {
        skip_frame,
        lowres: lowres_for(info.video_codec.as_deref(), width),
    }
}

fn lowres_for(codec: Option<&str>, width: u32) -> Option<u8> {
    if width < 1280 {
        return None;
    }
    let c = codec.unwrap_or("").to_ascii_lowercase();
    let supported = c.starts_with("h264")
        || c.starts_with("avc")
        || c.starts_with("mpeg1")
        || c.starts_with("mpeg2")
        || c.starts_with("mpeg4")
        || c == "mjpeg";
    if !supported {
        return None;
    }
    if width >= 2560 {
        Some(2)
    } else {
        Some(1)
    }
}

/// Default worker count. 4K software/VT sessions are memory-heavy, so cap at 4.
pub fn default_workers(width: Option<u32>) -> usize {
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8);
    if width.unwrap_or(0) >= 2560 {
        n.min(4)
    } else {
        n
    }
}

/// One worker's sample-index range. `end_i == None` means unknown duration:
/// start at `start_i` (always 0) and read until EOF (no `-t` / `-frames:v`).
#[derive(Clone, Copy)]
struct WorkerJob {
    start_i: usize,
    end_i: Option<usize>,
}

struct FfmpegOut {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Extract one prominent color per sample (default: every second).
pub fn extract_colors(path: &Path, opts: &ExtractOpts) -> Result<Vec<Rgb>> {
    if !opts.sample_fps.is_finite() || opts.sample_fps <= 0.0 {
        bail!("sample_fps must be > 0");
    }
    if opts.thumb_size < 2 {
        bail!("thumb_size must be >= 2");
    }

    let thumb = opts.thumb_size as usize;
    let frame_len = thumb
        .checked_mul(thumb)
        .and_then(|px| px.checked_mul(3))
        .context("thumb_size is too large")?;

    let info = crate::probe::probe(path, &opts.ffmpeg)?;
    let plan = decode_plan(&info, opts.decode_skip);

    let jobs = match info.duration_secs {
        Some(d) => {
            let n = sample_count(d, opts.sample_fps)?;
            if n == 0 {
                return Ok(Vec::new());
            }
            let workers = worker_count(opts.workers, n, false);
            split_ranges(n, workers)
                .into_iter()
                .map(|(start_i, end_i)| WorkerJob {
                    start_i,
                    end_i: Some(end_i),
                })
                .collect::<Vec<_>>()
        }
        None => vec![WorkerJob {
            start_i: 0,
            end_i: None,
        }],
    };

    let try_hw = want_hwaccel(opts.hwaccel);

    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .copied()
            .map(|job| scope.spawn(move || run_worker(path, opts, job, frame_len, try_hw, plan)))
            .collect();

        let mut colors = Vec::new();
        for handle in handles {
            let part = match handle.join() {
                Ok(Ok(part)) => part,
                Ok(Err(err)) => return Err(err),
                Err(_) => bail!("ffmpeg worker thread panicked"),
            };
            colors.extend(part);
        }
        Ok(colors)
    })
}

fn sample_count(duration_secs: f64, sample_fps: f64) -> Result<usize> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Ok(0);
    }
    let n = (duration_secs * sample_fps).floor();
    if !n.is_finite() || n <= 0.0 {
        return Ok(0);
    }
    if n > usize::MAX as f64 {
        bail!("sample count overflow (duration * sample_fps is too large)");
    }
    Ok(n as usize)
}

fn worker_count(requested: usize, n: usize, duration_unknown: bool) -> usize {
    if duration_unknown || n < 30 {
        1
    } else {
        requested.max(1).min(n.max(1))
    }
}

fn split_ranges(n: usize, workers: usize) -> Vec<(usize, usize)> {
    let workers = workers.max(1).min(n.max(1));
    let base = n / workers;
    let rem = n % workers;
    let mut ranges = Vec::with_capacity(workers);
    let mut start = 0;
    for i in 0..workers {
        let len = base + usize::from(i < rem);
        let end = start + len;
        if len > 0 {
            ranges.push((start, end));
        }
        start = end;
    }
    ranges
}

fn want_hwaccel(mode: HwAccel) -> bool {
    match mode {
        HwAccel::None => false,
        HwAccel::VideoToolbox => true,
        HwAccel::Auto => cfg!(target_os = "macos"),
    }
}

fn run_worker(
    path: &Path,
    opts: &ExtractOpts,
    job: WorkerJob,
    frame_len: usize,
    try_hw: bool,
    plan: DecodePlan,
) -> Result<Vec<Rgb>> {
    let start = job.start_i as f64 / opts.sample_fps;
    let (dur, count) = match job.end_i {
        Some(end) => {
            let c = end.saturating_sub(job.start_i);
            (Some(c as f64 / opts.sample_fps), c)
        }
        None => (None, 0),
    };

    let (out, used_software) = if try_hw {
        let hw = run_ffmpeg(path, opts, start, dur, count, true, plan)?;
        // Retry only when VideoToolbox actually failed and produced no full frame.
        if !hw.success && hw.stdout.len() < frame_len {
            (
                run_ffmpeg(path, opts, start, dur, count, false, plan)?,
                true,
            )
        } else {
            (hw, false)
        }
    } else {
        (
            run_ffmpeg(path, opts, start, dur, count, false, plan)?,
            true,
        )
    };

    let n_frames = out.stdout.len() / frame_len;
    if used_software && (!out.success || (count > 0 && n_frames == 0)) {
        return Err(ffmpeg_worker_error(&out.stderr, path, start, count));
    }

    Ok(frames_to_colors(
        &out.stdout,
        frame_len,
        opts.thumb_size,
        opts.color,
    ))
}

fn run_ffmpeg(
    path: &Path,
    opts: &ExtractOpts,
    start: f64,
    dur: Option<f64>,
    count: usize,
    hwaccel: bool,
    plan: DecodePlan,
) -> Result<FfmpegOut> {
    let mut cmd = Command::new(&opts.ffmpeg);
    cmd.arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostdin")
        .arg("-threads")
        .arg("0");

    if hwaccel {
        cmd.arg("-hwaccel").arg("videotoolbox");
    }
    if let Some(skip) = plan.skip_frame {
        cmd.arg("-skip_frame").arg(skip);
    }
    if let Some(lr) = plan.lowres {
        cmd.arg("-lowres").arg(lr.to_string());
    }

    // Input seek: omit entirely at t=0 so FFmpeg does not rewrite timestamps.
    if start != 0.0 {
        cmd.arg("-ss").arg(fmt_f64(start));
    }
    if let Some(d) = dur {
        cmd.arg("-t").arg(fmt_f64(d));
    }

    cmd.arg("-i")
        .arg(path)
        .arg("-map")
        .arg("0:v:0")
        .arg("-an")
        .arg("-sn")
        .arg("-dn")
        .arg("-vf")
        .arg(format!(
            "fps={}:round=down,scale={}:{}:flags=fast_bilinear",
            fmt_f64(opts.sample_fps),
            opts.thumb_size,
            opts.thumb_size
        ));

    if dur.is_some() {
        cmd.arg("-frames:v").arg(count.to_string());
    }

    cmd.arg("-pix_fmt")
        .arg("rgb24")
        .arg("-f")
        .arg("rawvideo")
        .arg("pipe:1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd
        .output()
        .with_context(|| format!("failed to execute ffmpeg at {}", opts.ffmpeg.display()))?;

    Ok(FfmpegOut {
        success: output.status.success(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

fn frames_to_colors(buf: &[u8], frame_len: usize, thumb: u32, color: ColorOpts) -> Vec<Rgb> {
    if frame_len == 0 {
        return Vec::new();
    }
    let n = buf.len() / frame_len;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let frame = &buf[i * frame_len..(i + 1) * frame_len];
        out.push(crate::color::dominant_color(frame, thumb, thumb, color));
    }
    out
}

fn ffmpeg_worker_error(stderr: &[u8], path: &Path, start: f64, count: usize) -> anyhow::Error {
    let tail = last_bytes(stderr, 4096);
    let text = String::from_utf8_lossy(tail);
    let text = text.trim();
    if text.is_empty() {
        anyhow::anyhow!(
            "ffmpeg worker failed for {} at t={}s (requested {} frame(s)) with no stderr",
            path.display(),
            fmt_f64(start),
            count
        )
    } else {
        anyhow::anyhow!(
            "ffmpeg worker failed for {} at t={}s (requested {} frame(s)): {}",
            path.display(),
            fmt_f64(start),
            count,
            text
        )
    }
}

fn last_bytes(buf: &[u8], n: usize) -> &[u8] {
    let start = buf.len().saturating_sub(n);
    &buf[start..]
}

/// Avoid scientific notation so FFmpeg filter / `-ss` / `-t` args stay numeric.
fn fmt_f64(v: f64) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{v:.0}");
    }
    let mut s = format!("{v:.9}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_count_floors_and_rejects_non_positive() {
        assert_eq!(sample_count(10.4, 1.0).unwrap(), 10);
        assert_eq!(sample_count(6.0, 2.0).unwrap(), 12);
        assert_eq!(sample_count(0.0, 1.0).unwrap(), 0);
        assert_eq!(sample_count(-3.0, 1.0).unwrap(), 0);
        assert_eq!(sample_count(f64::NAN, 1.0).unwrap(), 0);
    }

    #[test]
    fn worker_count_is_one_for_short_or_unknown() {
        assert_eq!(worker_count(8, 10, false), 1);
        assert_eq!(worker_count(8, 100, true), 1);
        assert_eq!(worker_count(8, 100, false), 8);
        assert_eq!(worker_count(0, 100, false), 1);
        assert_eq!(worker_count(64, 40, false), 40);
    }

    #[test]
    fn split_ranges_cover_without_overlap() {
        let ranges = split_ranges(10, 3);
        assert_eq!(ranges, vec![(0, 4), (4, 7), (7, 10)]);
        let flat: Vec<usize> = ranges.iter().flat_map(|&(a, b)| a..b).collect();
        assert_eq!(flat, (0..10).collect::<Vec<_>>());
        assert_eq!(split_ranges(5, 1), vec![(0, 5)]);
        assert_eq!(split_ranges(0, 4), Vec::<(usize, usize)>::new());
    }

    #[test]
    fn fmt_f64_has_no_scientific_notation() {
        assert_eq!(fmt_f64(1.0), "1");
        assert_eq!(fmt_f64(1.5), "1.5");
        assert_eq!(fmt_f64(0.25), "0.25");
    }

    #[test]
    fn want_hwaccel_respects_mode() {
        assert!(!want_hwaccel(HwAccel::None));
        assert!(want_hwaccel(HwAccel::VideoToolbox));
        assert_eq!(want_hwaccel(HwAccel::Auto), cfg!(target_os = "macos"));
    }

    #[test]
    fn extract_rejects_bad_opts() {
        let opts = ExtractOpts {
            sample_fps: 0.0,
            ..ExtractOpts::default()
        };
        assert!(extract_colors(Path::new("x.mp4"), &opts).is_err());
        let opts = ExtractOpts {
            thumb_size: 1,
            ..ExtractOpts::default()
        };
        assert!(extract_colors(Path::new("x.mp4"), &opts).is_err());
    }

    fn info(codec: &str, width: u32) -> MediaInfo {
        MediaInfo {
            video_codec: Some(codec.into()),
            width: Some(width),
            height: Some(width * 9 / 16),
            ..MediaInfo::default()
        }
    }

    #[test]
    fn auto_skip_is_bframes_below_4k_and_keyframes_at_4k() {
        assert_eq!(
            decode_plan(&info("h264", 1920), DecodeSkip::Auto).skip_frame,
            Some("noref")
        );
        assert_eq!(
            decode_plan(&info("hevc", 3840), DecodeSkip::Auto).skip_frame,
            Some("nokey")
        );
        assert_eq!(
            decode_plan(&info("hevc", 3840), DecodeSkip::None).skip_frame,
            None
        );
        assert_eq!(
            decode_plan(&info("h264", 720), DecodeSkip::Keyframes).skip_frame,
            Some("nokey")
        );
    }

    #[test]
    fn lowres_only_for_h264_family_at_hd_plus() {
        assert_eq!(
            decode_plan(&info("h264", 3840), DecodeSkip::Auto).lowres,
            Some(2)
        );
        assert_eq!(
            decode_plan(&info("h264", 1920), DecodeSkip::Auto).lowres,
            Some(1)
        );
        assert_eq!(
            decode_plan(&info("hevc", 3840), DecodeSkip::Auto).lowres,
            None
        );
        assert_eq!(
            decode_plan(&info("h264", 640), DecodeSkip::Auto).lowres,
            None
        );
    }

    #[test]
    fn default_workers_caps_4k() {
        assert!(default_workers(Some(1920)) >= default_workers(Some(3840)));
        assert!(default_workers(Some(3840)) <= 4);
    }
}
