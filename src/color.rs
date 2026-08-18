//! Prominent-color extraction and named-color mapping.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };

    pub fn from_rgb24(p: [u8; 3]) -> Self {
        Self {
            r: p[0],
            g: p[1],
            b: p[2],
        }
    }

    pub fn to_rgb24(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ColorOpts {
    pub ignore_letterbox: bool,
    pub average: bool,
}

impl Default for ColorOpts {
    fn default() -> Self {
        Self {
            ignore_letterbox: true,
            average: false,
        }
    }
}

const HIST_BINS: usize = 32 * 32 * 32;
const NEAR_BLACK_MAX: u8 = 18;
const NEAR_WHITE_MIN: u8 = 245;
const KEEP_NUM: u64 = 35;
const KEEP_DEN: u64 = 100;

const PALETTE: &[(u8, u8, u8, &str)] = &[
    (0, 0, 0, "black"),
    (128, 128, 128, "gray"),
    (192, 192, 192, "silver"),
    (255, 255, 255, "white"),
    (139, 0, 0, "dark-red"),
    (224, 27, 36, "red"),
    (232, 93, 4, "orange"),
    (244, 162, 97, "peach"),
    (244, 211, 94, "yellow"),
    (201, 162, 39, "gold"),
    (139, 90, 43, "brown"),
    (92, 64, 51, "dark-brown"),
    (45, 106, 79, "green"),
    (64, 154, 22, "lime"),
    (0, 128, 128, "teal"),
    (0, 188, 212, "cyan"),
    (0, 122, 165, "ocean"),
    (29, 78, 137, "blue"),
    (11, 29, 54, "navy"),
    (135, 206, 235, "sky"),
    (106, 13, 173, "purple"),
    (199, 21, 133, "magenta"),
    (255, 143, 163, "pink"),
    (230, 213, 184, "beige"),
];

#[inline]
fn near_black(r: u8, g: u8, b: u8) -> bool {
    r.max(g).max(b) < NEAR_BLACK_MAX
}

#[inline]
fn near_white(r: u8, g: u8, b: u8) -> bool {
    r.min(g).min(b) > NEAR_WHITE_MIN
}

#[inline]
fn flash_or_letterbox(r: u8, g: u8, b: u8) -> bool {
    near_black(r, g, b) || near_white(r, g, b)
}

#[inline]
fn hist_index(r: u8, g: u8, b: u8) -> usize {
    ((r as usize) >> 3 << 10) | ((g as usize) >> 3 << 5) | (b as usize >> 3)
}

fn rgb_from_bin(idx: usize) -> Rgb {
    let r5 = (idx >> 10) & 31;
    let g5 = (idx >> 5) & 31;
    let b5 = idx & 31;
    Rgb {
        r: ((r5 << 3) + 4) as u8,
        g: ((g5 << 3) + 4) as u8,
        b: ((b5 << 3) + 4) as u8,
    }
}

/// `raw` is packed RGB24, `width*height` pixels.
pub fn dominant_color(raw: &[u8], _width: u32, _height: u32, opts: ColorOpts) -> Rgb {
    if raw.is_empty() {
        return Rgb::BLACK;
    }

    let mut total = 0u64;
    let mut kept = 0u64;
    if opts.ignore_letterbox {
        for px in raw.chunks_exact(3) {
            total += 1;
            if !flash_or_letterbox(px[0], px[1], px[2]) {
                kept += 1;
            }
        }
        if total == 0 {
            return Rgb::BLACK;
        }
    }

    let filter = opts.ignore_letterbox && kept * KEEP_DEN >= total * KEEP_NUM;

    if opts.average {
        let mut sr = 0u64;
        let mut sg = 0u64;
        let mut sb = 0u64;
        let mut n = 0u64;
        for px in raw.chunks_exact(3) {
            let (r, g, b) = (px[0], px[1], px[2]);
            if filter && flash_or_letterbox(r, g, b) {
                continue;
            }
            sr += u64::from(r);
            sg += u64::from(g);
            sb += u64::from(b);
            n += 1;
        }
        if n == 0 {
            return Rgb::BLACK;
        }
        let nf = n as f64;
        return Rgb {
            r: (sr as f64 / nf).round() as u8,
            g: (sg as f64 / nf).round() as u8,
            b: (sb as f64 / nf).round() as u8,
        };
    }

    let mut hist = vec![0u32; HIST_BINS];
    let mut any = false;
    for px in raw.chunks_exact(3) {
        let (r, g, b) = (px[0], px[1], px[2]);
        if filter && flash_or_letterbox(r, g, b) {
            continue;
        }
        hist[hist_index(r, g, b)] += 1;
        any = true;
    }
    if !any {
        return Rgb::BLACK;
    }

    let mut best_i = 0usize;
    let mut best_c = 0u32;
    for (i, &c) in hist.iter().enumerate() {
        if c > best_c {
            best_c = c;
            best_i = i;
        }
    }
    rgb_from_bin(best_i)
}

#[derive(Clone, Copy)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

fn srgb_to_linear(u: f64) -> f64 {
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

fn lab_f(t: f64) -> f64 {
    if t > 0.008856 {
        t.powf(1.0 / 3.0)
    } else {
        7.787 * t + 16.0 / 116.0
    }
}

fn rgb_to_lab(c: Rgb) -> Lab {
    let r = srgb_to_linear(c.r as f64 / 255.0);
    let g = srgb_to_linear(c.g as f64 / 255.0);
    let b = srgb_to_linear(c.b as f64 / 255.0);
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
    let fx = lab_f(x / 0.95047);
    let fy = lab_f(y / 1.00000);
    let fz = lab_f(z / 1.08883);
    Lab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    }
}

/// Nearest named color in CIE Lab. See DESIGN.md for the palette.
pub fn name_color(c: Rgb) -> &'static str {
    let lab = rgb_to_lab(c);
    let mut best_name = PALETTE[0].3;
    let mut best_d = f64::INFINITY;
    for &(r, g, b, name) in PALETTE {
        let p = rgb_to_lab(Rgb { r, g, b });
        let dl = lab.l - p.l;
        let da = lab.a - p.a;
        let db = lab.b - p.b;
        let d = dl * dl + da * da + db * db;
        if d < best_d {
            best_d = d;
            best_name = name;
        }
    }
    best_name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        let n = (width as usize) * (height as usize);
        let mut raw = Vec::with_capacity(n * 3);
        for _ in 0..n {
            raw.extend_from_slice(&rgb);
        }
        raw
    }

    #[test]
    fn solid_orange_names_orange() {
        let raw = solid(32, 32, [232, 93, 4]);
        let c = dominant_color(&raw, 32, 32, ColorOpts::default());
        assert_eq!(name_color(c), "orange");
    }

    #[test]
    fn solid_blue_names_blue() {
        let raw = solid(32, 32, [29, 78, 137]);
        let c = dominant_color(&raw, 32, 32, ColorOpts::default());
        assert_eq!(name_color(c), "blue");
    }

    #[test]
    fn letterbox_ignored_keeps_orange() {
        let mut raw = Vec::with_capacity(32 * 32 * 3);
        for y in 0..32u32 {
            for _x in 0..32u32 {
                if !(8..24).contains(&y) {
                    raw.extend_from_slice(&[0, 0, 0]);
                } else {
                    raw.extend_from_slice(&[232, 93, 4]);
                }
            }
        }
        let opts = ColorOpts {
            ignore_letterbox: true,
            average: false,
        };
        let c = dominant_color(&raw, 32, 32, opts);
        assert_eq!(name_color(c), "orange");
    }

    #[test]
    fn average_red_blue_is_purple() {
        let mut raw = Vec::with_capacity(32 * 32 * 3);
        for i in 0..(32 * 32) {
            if i < 32 * 16 {
                raw.extend_from_slice(&[255, 0, 0]);
            } else {
                raw.extend_from_slice(&[0, 0, 255]);
            }
        }
        let opts = ColorOpts {
            ignore_letterbox: false,
            average: true,
        };
        let c = dominant_color(&raw, 32, 32, opts);
        assert!((c.r as i16 - 128).abs() <= 2, "r={}", c.r);
        assert!((c.g as i16).abs() <= 2, "g={}", c.g);
        assert!((c.b as i16 - 128).abs() <= 2, "b={}", c.b);
    }

    #[test]
    fn empty_raw_is_black() {
        assert_eq!(dominant_color(&[], 0, 0, ColorOpts::default()), Rgb::BLACK);
    }

    #[test]
    fn trailing_remainder_bytes_ignored() {
        let mut raw = solid(2, 2, [232, 93, 4]);
        raw.extend_from_slice(&[1, 2]);
        let c = dominant_color(&raw, 2, 2, ColorOpts::default());
        assert_eq!(name_color(c), "orange");
    }

    #[test]
    fn hex_is_uppercase_with_hash() {
        assert_eq!(
            Rgb {
                r: 232,
                g: 93,
                b: 4
            }
            .to_hex(),
            "#E85D04"
        );
        assert_eq!(Rgb::from_rgb24([1, 2, 3]).to_rgb24(), [1, 2, 3]);
    }

    #[test]
    fn palette_colors_name_themselves() {
        for &(r, g, b, name) in PALETTE {
            assert_eq!(name_color(Rgb { r, g, b }), name, "{name}");
        }
    }

    #[test]
    fn dark_scene_keeps_black_when_kept_below_threshold() {
        // 90% black, 10% blue → kept = 10% < 35%, so letterbox filter is off.
        let mut raw = Vec::new();
        for i in 0..(32 * 32) {
            if i < 32 * 32 * 9 / 10 {
                raw.extend_from_slice(&[0, 0, 0]);
            } else {
                raw.extend_from_slice(&[29, 78, 137]);
            }
        }
        let c = dominant_color(&raw, 32, 32, ColorOpts::default());
        assert_eq!(name_color(c), "black");
    }

    #[test]
    fn white_flash_ignored_when_enough_picture_remains() {
        let mut raw = Vec::with_capacity(32 * 32 * 3);
        for y in 0..32u32 {
            for _ in 0..32u32 {
                if !(8..24).contains(&y) {
                    raw.extend_from_slice(&[255, 255, 255]);
                } else {
                    raw.extend_from_slice(&[232, 93, 4]);
                }
            }
        }
        let c = dominant_color(&raw, 32, 32, ColorOpts::default());
        assert_eq!(name_color(c), "orange");
    }

    #[test]
    fn ignore_letterbox_false_lets_black_win() {
        let mut raw = Vec::new();
        for y in 0..32u32 {
            for _ in 0..32u32 {
                if y < 24 {
                    raw.extend_from_slice(&[0, 0, 0]);
                } else {
                    raw.extend_from_slice(&[232, 93, 4]);
                }
            }
        }
        let opts = ColorOpts {
            ignore_letterbox: false,
            average: false,
        };
        let c = dominant_color(&raw, 32, 32, opts);
        assert_eq!(name_color(c), "black");
    }

    #[test]
    fn histogram_tie_takes_lowest_index() {
        // One pixel in bin 0 (0,0,0) and one in a higher bin — both count 1.
        let raw = [0, 0, 0, 8, 0, 0];
        let c = dominant_color(
            &raw,
            2,
            1,
            ColorOpts {
                ignore_letterbox: false,
                average: false,
            },
        );
        assert_eq!(c, rgb_from_bin(0));
    }
}
