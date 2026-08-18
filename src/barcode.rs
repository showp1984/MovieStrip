//! Render a 1px-per-sample horizontal color barcode.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{bail, Result};
use serde::Serialize;

use crate::color::Rgb;

#[derive(Serialize)]
pub struct StripJson {
    pub source: String,
    pub duration_secs: Option<f64>,
    pub sample_fps: f64,
    pub codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frames: Vec<FrameJson>,
}

#[derive(Serialize)]
pub struct FrameJson {
    pub t: f64,
    pub rgb: String,
    pub name: String,
}

pub fn render_png(colors: &[Rgb], height: u32) -> image::RgbImage {
    if colors.is_empty() || height == 0 {
        return image::RgbImage::from_pixel(1, 1, image::Rgb([0, 0, 0]));
    }
    let width = colors.len() as u32;
    let mut img = image::RgbImage::new(width, height);
    for (x, c) in colors.iter().enumerate() {
        let px = image::Rgb([c.r, c.g, c.b]);
        let x = x as u32;
        for y in 0..height {
            img.put_pixel(x, y, px);
        }
    }
    img
}

pub fn save_png(path: &Path, colors: &[Rgb], height: u32) -> Result<()> {
    if colors.is_empty() {
        bail!("save_png: no colors");
    }
    if height == 0 {
        bail!("save_png: height must be > 0");
    }
    render_png(colors, height).save(path)?;
    Ok(())
}

pub fn save_svg(path: &Path, colors: &[Rgb], height: u32) -> Result<()> {
    if colors.is_empty() {
        bail!("save_svg: no colors");
    }
    if height == 0 {
        bail!("save_svg: height must be > 0");
    }
    let n = colors.len();
    let mut out = String::new();
    write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {h}\" width=\"{n}\" height=\"{h}\">",
        n = n,
        h = height
    )
    .unwrap();
    for (i, c) in colors.iter().enumerate() {
        write!(
            out,
            "<rect x=\"{i}\" y=\"0\" width=\"1\" height=\"{h}\" fill=\"#{r:02x}{g:02x}{b:02x}\"/>",
            i = i,
            h = height,
            r = c.r,
            g = c.g,
            b = c.b
        )
        .unwrap();
    }
    out.push_str("</svg>");
    std::fs::write(path, out)?;
    Ok(())
}

pub fn save_json(path: &Path, doc: &StripJson) -> Result<()> {
    let text = serde_json::to_string_pretty(doc)?;
    std::fs::write(path, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_png_pixel_matches_column() {
        let colors = [
            Rgb { r: 255, g: 0, b: 0 },
            Rgb { r: 0, g: 255, b: 0 },
            Rgb { r: 0, g: 0, b: 255 },
            Rgb {
                r: 255,
                g: 255,
                b: 0,
            },
        ];
        let img = render_png(&colors, 10);
        assert_eq!(img.dimensions(), (4, 10));
        assert_eq!(img.get_pixel(2, 5).0, [0, 0, 255]);
    }

    #[test]
    fn render_png_empty_or_zero_height_is_one_black_pixel() {
        let img = render_png(&[], 10);
        assert_eq!(img.dimensions(), (1, 1));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 0]);
        let img = render_png(&[Rgb { r: 1, g: 2, b: 3 }], 0);
        assert_eq!(img.dimensions(), (1, 1));
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moviestrip-barcode-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(name);
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn save_png_and_svg_reject_empty_and_zero_height() {
        let p = tmp("empty.png");
        assert!(save_png(&p, &[], 10).is_err());
        assert!(save_svg(&p, &[Rgb::BLACK], 0).is_err());
    }

    #[test]
    fn save_png_roundtrip() {
        let colors = [
            Rgb {
                r: 10,
                g: 20,
                b: 30,
            },
            Rgb {
                r: 40,
                g: 50,
                b: 60,
            },
        ];
        let p = tmp("roundtrip.png");
        save_png(&p, &colors, 8).unwrap();
        let img = image::open(&p).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (2, 8));
        assert_eq!(img.get_pixel(1, 3).0, [40, 50, 60]);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn save_svg_has_one_rect_per_column() {
        let colors = [Rgb { r: 255, g: 0, b: 0 }, Rgb { r: 0, g: 0, b: 255 }];
        let p = tmp("bar.svg");
        save_svg(&p, &colors, 12).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("viewBox=\"0 0 2 12\""));
        assert!(text.contains("fill=\"#ff0000\""));
        assert!(text.contains("fill=\"#0000ff\""));
        assert_eq!(text.matches("<rect ").count(), 2);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn save_json_is_pretty() {
        let doc = StripJson {
            source: "x.mp4".into(),
            duration_secs: Some(1.5),
            sample_fps: 1.0,
            codec: Some("h264".into()),
            width: Some(320),
            height: Some(180),
            frames: vec![FrameJson {
                t: 0.0,
                rgb: "#000000".into(),
                name: "black".into(),
            }],
        };
        let p = tmp("bar.json");
        save_json(&p, &doc).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains('\n'), "expected pretty JSON");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["frames"][0]["name"], "black");
        let _ = std::fs::remove_file(&p);
    }
}
