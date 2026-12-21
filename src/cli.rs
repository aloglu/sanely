use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

use crate::config::AlignmentCorner;
use crate::presets::{ColorMode, OutputFormat};

#[derive(Debug, Parser)]
#[command(
    name = "sanely",
    version,
    about = "Fast, secure command-line scanning utility powered by SANE",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[command(flatten)]
    pub scan: ScanArgs,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List connected SANE scanners and their capabilities
    Devices {
        /// Show detailed capabilities for a specific scanner device ID
        #[arg(long)]
        device: Option<String>,
    },
    /// List all built-in and custom presets
    Presets,
    /// Manage the sanely settings file
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Manage OCR language packs for searchable PDFs
    Ocr {
        #[command(subcommand)]
        action: OcrAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum OcrAction {
    /// List installed OCR languages
    List,
    /// Download a high-accuracy Tesseract language pack (for example: eng, tur, deu, fra)
    Install {
        /// Tesseract language code (for example: eng, tur, deu, spa)
        lang: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Create a starter settings file
    Init {
        /// Overwrite an existing settings file
        #[arg(long)]
        force: bool,
    },
    /// Show the current active settings
    Show,
    /// Print the settings file path
    Path,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliColorMode {
    Color,
    Gray,
    Bw,
}

impl From<CliColorMode> for ColorMode {
    fn from(value: CliColorMode) -> Self {
        match value {
            CliColorMode::Color => ColorMode::Color,
            CliColorMode::Gray => ColorMode::Gray,
            CliColorMode::Bw => ColorMode::Bw,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliCorner {
    TopLeft,
    TopRight,
}

impl From<CliCorner> for AlignmentCorner {
    fn from(value: CliCorner) -> Self {
        match value {
            CliCorner::TopLeft => AlignmentCorner::TopLeft,
            CliCorner::TopRight => AlignmentCorner::TopRight,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFormat {
    Pdf,
    Png,
    Jpeg,
}

impl From<CliFormat> for OutputFormat {
    fn from(value: CliFormat) -> Self {
        match value {
            CliFormat::Pdf => OutputFormat::Pdf,
            CliFormat::Png => OutputFormat::Png,
            CliFormat::Jpeg => OutputFormat::Jpeg,
        }
    }
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Preset name (for example: a4, a5, letter, id, passport, photo)
    #[arg(value_name = "PRESET")]
    pub preset: Option<String>,

    /// Override dimensions in cm as WIDTHxHEIGHT (for example: 10x5)
    #[arg(long, value_name = "WxH")]
    pub size: Option<String>,

    /// Override scan sharpness in DPI (dots per inch)
    #[arg(long)]
    pub dpi: Option<u32>,

    /// Override color mode (color, gray, or bw)
    #[arg(long, value_enum, conflicts_with_all = ["color", "gray", "bw"])]
    pub mode: Option<CliColorMode>,

    /// Shorthand for --mode color
    #[arg(long, conflicts_with_all = ["gray", "bw"])]
    pub color: bool,

    /// Shorthand for --mode gray
    #[arg(long, conflicts_with_all = ["color", "bw"])]
    pub gray: bool,

    /// Shorthand for --mode bw
    #[arg(long, conflicts_with_all = ["color", "gray"])]
    pub bw: bool,

    /// Scan only from a specific corner using preset size (faster than full-glass scan)
    #[arg(long, value_enum)]
    pub corner: Option<CliCorner>,

    /// Enable automatic straightening and cropping (overrides preset default)
    #[arg(long, conflicts_with = "no_crop")]
    pub auto_crop: bool,

    /// Disable automatic straightening and cropping (overrides preset default)
    #[arg(long, conflicts_with = "auto_crop")]
    pub no_crop: bool,

    /// Scan only one side of an ID card (skip flip prompt)
    #[arg(long)]
    pub single_sided: bool,

    /// Save front and back of an ID card as two separate pages instead of one combined page
    #[arg(long)]
    pub separate_pages: bool,

    /// Outer white page margin in mm for combined layouts (default: 0 for tight edges)
    #[arg(long, default_value_t = 0.0)]
    pub margin: f64,

    /// Mask corners into a rounded curve (default: off; pass --round-corners for 3.18 mm or --round-corners <MM>)
    #[arg(long, value_name = "MM")]
    pub round_corners: Option<Option<f64>>,

    /// Rotate scanned page(s) clockwise by 90, 180, or 270 degrees
    #[arg(long, value_name = "DEG", value_parser = parse_rotation_degrees)]
    pub rotate: Option<u16>,

    /// Add an invisible searchable text layer to PDF output using Tesseract
    #[arg(long)]
    pub ocr: bool,

    /// Language(s) for --ocr (for example: eng or eng+tur)
    #[arg(long, value_name = "LANG")]
    pub ocr_lang: Option<String>,

    /// Override output file format (pdf, png, or jpeg)
    #[arg(long, value_enum)]
    pub format: Option<CliFormat>,

    /// Directory to save the scanned file(s)
    #[arg(long, value_name = "DIR", conflicts_with = "output")]
    pub save: Option<PathBuf>,

    /// Exact output file path
    #[arg(short, long, value_name = "FILE", conflicts_with = "save")]
    pub output: Option<PathBuf>,

    /// Specific SANE scanner device ID
    #[arg(long)]
    pub device: Option<String>,

    /// Scanner input source (for example: Flatbed or ADF)
    #[arg(long)]
    pub source: Option<String>,

    /// Number of pages to scan
    #[arg(long, conflicts_with = "multi")]
    pub pages: Option<usize>,

    /// Scan multiple pages interactively until you choose to finish
    #[arg(long, conflicts_with = "pages")]
    pub multi: bool,

    /// Process existing image(s) or PDF(s) instead of scanning from hardware
    #[arg(
        short,
        long,
        value_name = "FILE",
        num_args = 1..,
        conflicts_with_all = ["device", "source", "pages", "multi", "corner"]
    )]
    pub input: Vec<PathBuf>,

    /// Keep raw scanned PNG files alongside the final output
    #[arg(long)]
    pub keep_raw: bool,

    /// Show resolved scan plan without running the scanner
    #[arg(long)]
    pub dry_run: bool,
}

fn parse_rotation_degrees(s: &str) -> Result<u16, String> {
    match s.trim() {
        "0" => Ok(0),
        "90" => Ok(90),
        "180" => Ok(180),
        "270" => Ok(270),
        _ => Err(format!(
            "Invalid rotation '{s}'. Choose 0, 90, 180, or 270 degrees."
        )),
    }
}

impl ScanArgs {
    pub fn resolved_color_mode(&self) -> Option<ColorMode> {
        if let Some(m) = self.mode {
            Some(m.into())
        } else if self.color {
            Some(ColorMode::Color)
        } else if self.gray {
            Some(ColorMode::Gray)
        } else if self.bw {
            Some(ColorMode::Bw)
        } else {
            None
        }
    }
}
