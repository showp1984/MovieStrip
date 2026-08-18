//! MovieStrip — 1px-per-second color barcodes from any video.

pub mod barcode;
pub mod color;
pub mod extract;
pub mod probe;

pub use barcode::{render_png, save_json, save_png, save_svg, FrameJson, StripJson};
pub use color::{dominant_color, name_color, ColorOpts, Rgb};
pub use extract::{
    decode_plan, default_workers, extract_colors, DecodePlan, DecodeSkip, ExtractOpts, HwAccel,
};
pub use probe::{probe, MediaInfo};
