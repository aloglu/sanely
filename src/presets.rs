use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Standard physical dimensions in millimeters (ISO 216, ANSI, ISO/IEC 7810, ICAO 9303).
pub mod standard_sizes_mm {
    pub const A4_WIDTH: f64 = 210.0;
    pub const A4_HEIGHT: f64 = 297.0;

    pub const A5_WIDTH: f64 = 148.0;
    pub const A5_HEIGHT: f64 = 210.0;

    pub const LETTER_WIDTH: f64 = 215.9;
    pub const LETTER_HEIGHT: f64 = 279.4;

    /// ISO/IEC 7810 ID-1 (standard national ID / credit card).
    pub const ID1_WIDTH: f64 = 85.6;
    pub const ID1_HEIGHT: f64 = 54.0;
    pub const ID1_CORNER_RADIUS: f64 = 3.18;

    /// ICAO 9303 TD3 passport open spread (two facing pages).
    pub const PASSPORT_WIDTH: f64 = 125.0;
    pub const PASSPORT_HEIGHT: f64 = 176.0;

    /// Standard 4x6 inch photograph.
    pub const PHOTO_4X6_WIDTH: f64 = 101.6;
    pub const PHOTO_4X6_HEIGHT: f64 = 152.4;
}

pub const MM_PER_CM: f64 = 10.0;
pub const DEFAULT_DOC_DPI: u32 = 300;
pub const DEFAULT_PHOTO_DPI: u32 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Color,
    Gray,
    Bw,
}

impl ColorMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ColorMode::Color => "color",
            ColorMode::Gray => "gray",
            ColorMode::Bw => "bw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Pdf,
    Png,
    Jpeg,
}

impl OutputFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            OutputFormat::Pdf => "pdf",
            OutputFormat::Png => "png",
            OutputFormat::Jpeg => "jpg",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            OutputFormat::Pdf => "pdf",
            OutputFormat::Png => "png",
            OutputFormat::Jpeg => "jpeg",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowKind {
    Document,
    IdCard,
    Photo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub description: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub dpi: u32,
    pub color_mode: ColorMode,
    pub format: OutputFormat,
    pub workflow: WorkflowKind,
    pub auto_crop: bool,
    pub round_corners_mm: f64,
    pub margin_mm: f64,
    pub rotate_deg: u16,
    pub ocr: bool,
    pub ocr_lang: Option<String>,
    pub single_sided: bool,
    pub separate_pages: bool,
}

/// Returns all built-in presets keyed by lowercase name.
pub fn builtin_presets() -> BTreeMap<String, Preset> {
    use standard_sizes_mm::*;
    let list = [
        Preset {
            name: "a4".into(),
            description: "Standard A4 document (21.0 x 29.7 cm)".into(),
            width_mm: A4_WIDTH,
            height_mm: A4_HEIGHT,
            dpi: DEFAULT_DOC_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Pdf,
            workflow: WorkflowKind::Document,
            auto_crop: false,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
        Preset {
            name: "a5".into(),
            description: "Standard A5 document (14.8 x 21.0 cm)".into(),
            width_mm: A5_WIDTH,
            height_mm: A5_HEIGHT,
            dpi: DEFAULT_DOC_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Pdf,
            workflow: WorkflowKind::Document,
            auto_crop: false,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
        Preset {
            name: "letter".into(),
            description: "US Letter document (21.59 x 27.94 cm)".into(),
            width_mm: LETTER_WIDTH,
            height_mm: LETTER_HEIGHT,
            dpi: DEFAULT_DOC_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Pdf,
            workflow: WorkflowKind::Document,
            auto_crop: false,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
        Preset {
            name: "id".into(),
            description: "Standard ID card (8.56 x 5.4 cm)".into(),
            width_mm: ID1_WIDTH,
            height_mm: ID1_HEIGHT,
            dpi: DEFAULT_DOC_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Pdf,
            workflow: WorkflowKind::IdCard,
            auto_crop: true,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
        Preset {
            name: "passport".into(),
            description: "Open passport spread (12.5 x 17.6 cm)".into(),
            width_mm: PASSPORT_WIDTH,
            height_mm: PASSPORT_HEIGHT,
            dpi: DEFAULT_DOC_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Pdf,
            workflow: WorkflowKind::Document,
            auto_crop: true,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
        Preset {
            name: "photo".into(),
            description: "Standard 4x6 photograph (10.16 x 15.24 cm)".into(),
            width_mm: PHOTO_4X6_WIDTH,
            height_mm: PHOTO_4X6_HEIGHT,
            dpi: DEFAULT_PHOTO_DPI,
            color_mode: ColorMode::Color,
            format: OutputFormat::Png,
            workflow: WorkflowKind::Photo,
            auto_crop: true,
            round_corners_mm: 0.0,
            margin_mm: 0.0,
            rotate_deg: 0,
            ocr: false,
            ocr_lang: None,
            single_sided: false,
            separate_pages: false,
        },
    ];

    list.into_iter().map(|p| (p.name.clone(), p)).collect()
}

/// Parses dimensions in centimeters like "10x5" or "8.56x5.4" into (width_mm, height_mm).
pub fn parse_dimensions_cm(input: &str) -> Result<(f64, f64)> {
    let normalized = input.trim().to_ascii_lowercase();
    let parts: Vec<&str> = normalized.split('x').collect();
    if parts.len() != 2 {
        bail!("Invalid size '{input}'. Use WIDTHxHEIGHT in cm, for example 10x5 or 8.56x5.4.");
    }

    let width_cm: f64 = parts[0]
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid width '{}' in size '{input}'.", parts[0]))?;
    let height_cm: f64 = parts[1]
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid height '{}' in size '{input}'.", parts[1]))?;

    if !width_cm.is_finite() || !height_cm.is_finite() || width_cm <= 0.0 || height_cm <= 0.0 {
        bail!("Width and height must be positive numbers.");
    }

    Ok((width_cm * MM_PER_CM, height_cm * MM_PER_CM))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_cm_dimensions() {
        let (w, h) = parse_dimensions_cm("10x5").unwrap();
        assert!((w - 100.0).abs() < 1e-6);
        assert!((h - 50.0).abs() < 1e-6);

        let (w2, h2) = parse_dimensions_cm("8.56 X 5.4").unwrap();
        assert!((w2 - 85.6).abs() < 1e-6);
        assert!((h2 - 54.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_invalid_dimensions() {
        assert!(parse_dimensions_cm("10").is_err());
        assert!(parse_dimensions_cm("0x5").is_err());
        assert!(parse_dimensions_cm("-10x5").is_err());
        assert!(parse_dimensions_cm("axb").is_err());
    }

    #[test]
    fn white_paper_presets_disable_auto_crop_by_default() {
        let presets = builtin_presets();
        assert!(!presets["a4"].auto_crop);
        assert!(!presets["a5"].auto_crop);
        assert!(!presets["letter"].auto_crop);
        assert!(presets["id"].auto_crop);
        assert!(presets["passport"].auto_crop);
        assert!(presets["photo"].auto_crop);
        for preset in presets.values() {
            assert_eq!(preset.color_mode, ColorMode::Color);
        }
    }
}
