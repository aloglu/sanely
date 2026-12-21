use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

use crate::config::AlignmentCorner;
use crate::presets::{ColorMode, OutputFormat, WorkflowKind};

const CLI_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default())
    .placeholder(AnsiColor::BrightBlack.on_default())
    .error(AnsiColor::Red.on_default().effects(Effects::BOLD))
    .valid(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .invalid(AnsiColor::Yellow.on_default().effects(Effects::BOLD));

#[derive(Debug, Parser)]
#[command(
    name = "sanely",
    version,
    about = "Fast, secure command-line scanning utility powered by SANE",
    styles = CLI_STYLES,
    after_help = "\
Examples:
  sanely a4                               Scan an A4 document to PDF
  sanely a4 --multi                       Scan multiple pages into one PDF
  sanely id                               Scan front & back of an ID card onto one page
  sanely id --round-corners               Scan an ID card with rounded corners
  sanely photo                            Scan and auto-split photos at 600 DPI
  sanely a4 --lang tur                    Scan a searchable Turkish PDF (OCR)
  sanely id --input front.png back.png    Process existing image files without a scanner",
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
    #[command(after_help = "\
Examples:
  sanely devices
  sanely devices --device \"pixma:04A91912_4C97F2\"")]
    Devices {
        /// Show detailed capabilities for a specific scanner device ID
        #[arg(long)]
        device: Option<String>,
    },
    /// Create, edit, delete, or view presets
    #[command(after_help = "\
Examples:
  sanely preset list
  sanely preset show id
  sanely preset create receipt --size 8x20 --bw
  sanely preset edit id --round-corners
  sanely preset delete letter
  sanely preset reset letter")]
    Preset {
        #[command(subcommand)]
        action: PresetAction,
    },
    /// Shortcut for `sanely preset list`
    Presets,
    /// View or update global settings (folder, scanner, corner, language)
    #[command(after_help = "\
Examples:
  sanely config show
  sanely config set folder ~/Scans
  sanely config set language tur
  sanely config unset scanner")]
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Manage OCR language packs for searchable PDFs
    #[command(after_help = "\
Examples:
  sanely ocr list
  sanely ocr install tur
  sanely ocr install deu")]
    Ocr {
        #[command(subcommand)]
        action: OcrAction,
    },
    /// Update sanely to the latest GitHub release
    #[command(after_help = "\
Examples:
  sanely update
  sanely update --check")]
    Update {
        /// Check for an update without installing it
        #[arg(long)]
        check: bool,
    },
    /// Remove sanely from this machine
    #[command(after_help = "\
Examples:
  sanely uninstall
  sanely uninstall --purge")]
    Uninstall {
        /// Also remove your settings and downloaded OCR languages
        #[arg(long)]
        purge: bool,
        /// Skip the confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum PresetAction {
    /// List all active presets
    List,
    /// Show all settings of one preset
    Show {
        /// Preset name
        name: String,
    },
    /// Create a new custom preset
    #[command(after_help = "\
Examples:
  sanely preset create receipt --size 8x20 --bw --auto-crop
  sanely preset create card-png --workflow id --format png --round-corners")]
    Create {
        /// Name for the new preset (for example: receipt, book)
        name: String,
        #[command(flatten)]
        opts: PresetModifyArgs,
    },
    /// Edit any built-in or custom preset
    #[command(after_help = "\
Examples:
  sanely preset edit id --round-corners
  sanely preset edit a4 --lang tur")]
    Edit {
        /// Preset name to edit (for example: a4, id, receipt)
        name: String,
        #[command(flatten)]
        opts: PresetModifyArgs,
    },
    /// Delete any custom or built-in preset
    Delete {
        /// Preset name to delete
        name: String,
    },
    /// Restore one built-in preset (or all built-ins) to factory defaults
    Reset {
        /// Optional built-in preset name; omit to reset all built-in presets
        name: Option<String>,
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
    /// Change a global setting (folder, scanner, corner, or language)
    #[command(after_help = "\
Examples:
  sanely config set folder ~/Scans
  sanely config set language tur
  sanely config set corner top-right")]
    Set {
        /// Setting name: folder, scanner, corner, or language
        key: String,
        /// New value for the setting
        value: String,
    },
    /// Reset a global setting back to its default (folder, scanner, corner, or language)
    Unset {
        /// Setting name to reset
        key: String,
    },
    /// Print the settings file path
    Path,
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

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliWorkflow {
    Document,
    Id,
    Photo,
}

impl From<CliWorkflow> for WorkflowKind {
    fn from(value: CliWorkflow) -> Self {
        match value {
            CliWorkflow::Document => WorkflowKind::Document,
            CliWorkflow::Id => WorkflowKind::IdCard,
            CliWorkflow::Photo => WorkflowKind::Photo,
        }
    }
}

#[derive(Debug, Args)]
pub struct PresetModifyArgs {
    /// Short description shown in `sanely presets`
    #[arg(long)]
    pub description: Option<String>,

    /// Dimensions in cm as WIDTHxHEIGHT (for example: 10x5 or 21x29.7)
    #[arg(long, value_name = "WxH")]
    pub size: Option<String>,

    /// Scan sharpness in DPI (dots per inch)
    #[arg(long)]
    pub dpi: Option<u32>,

    /// Color mode (color, gray, or bw)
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

    /// Output file format (pdf, png, or jpeg)
    #[arg(long, value_enum)]
    pub format: Option<CliFormat>,

    /// Workflow type (document, id, or photo)
    #[arg(long, value_enum)]
    pub workflow: Option<CliWorkflow>,

    /// Enable automatic straightening and cropping
    #[arg(long, conflicts_with = "no_crop")]
    pub auto_crop: bool,

    /// Disable automatic straightening and cropping
    #[arg(long, conflicts_with = "auto_crop")]
    pub no_crop: bool,

    /// Enable rounded corners (pass --round-corners for 3.18 mm or --round-corners <MM>)
    #[arg(long, value_name = "MM", conflicts_with = "no_round_corners")]
    pub round_corners: Option<Option<f64>>,

    /// Disable rounded corners
    #[arg(long, conflicts_with = "round_corners")]
    pub no_round_corners: bool,

    /// Outer white page margin in mm for combined layouts
    #[arg(long)]
    pub margin: Option<f64>,

    /// Rotate scanned page(s) clockwise by 0, 90, 180, or 270 degrees
    #[arg(long, value_name = "DEG", value_parser = parse_rotation_degrees)]
    pub rotate: Option<u16>,

    /// Enable searchable PDF text (OCR) by default
    #[arg(long, conflicts_with = "no_ocr")]
    pub ocr: bool,

    /// Disable searchable PDF text (OCR) by default
    #[arg(long, conflicts_with = "ocr")]
    pub no_ocr: bool,

    /// OCR language(s) (for example: tur or eng+tur); implies --ocr
    #[arg(long, alias = "lang", value_name = "LANG", conflicts_with = "no_ocr")]
    pub ocr_lang: Option<String>,

    /// Scan only one side of an ID card by default
    #[arg(long, conflicts_with = "double_sided")]
    pub single_sided: bool,

    /// Scan both sides of an ID card by default
    #[arg(long, conflicts_with = "single_sided")]
    pub double_sided: bool,

    /// Save front and back of an ID card as two separate pages
    #[arg(long, conflicts_with = "combined_page")]
    pub separate_pages: bool,

    /// Save front and back of an ID card on one combined page
    #[arg(long, conflicts_with = "separate_pages")]
    pub combined_page: bool,
}

impl PresetModifyArgs {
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
    #[arg(long, conflicts_with = "double_sided")]
    pub single_sided: bool,

    /// Scan both sides of an ID card (overrides preset default)
    #[arg(long, conflicts_with = "single_sided")]
    pub double_sided: bool,

    /// Save front and back of an ID card as two separate pages instead of one combined page
    #[arg(long, conflicts_with = "combined_page")]
    pub separate_pages: bool,

    /// Save front and back of an ID card on one combined page (overrides preset default)
    #[arg(long, conflicts_with = "separate_pages")]
    pub combined_page: bool,

    /// Outer white page margin in mm for combined layouts
    #[arg(long)]
    pub margin: Option<f64>,

    /// Mask corners into a rounded curve (pass --round-corners for 3.18 mm or --round-corners <MM>)
    #[arg(long, value_name = "MM", conflicts_with = "no_round_corners")]
    pub round_corners: Option<Option<f64>>,

    /// Disable rounded corners (overrides preset default)
    #[arg(long, conflicts_with = "round_corners")]
    pub no_round_corners: bool,

    /// Rotate scanned page(s) clockwise by 0, 90, 180, or 270 degrees
    #[arg(long, value_name = "DEG", value_parser = parse_rotation_degrees)]
    pub rotate: Option<u16>,

    /// Add an invisible searchable text layer to PDF output using Tesseract
    #[arg(long, conflicts_with = "no_ocr")]
    pub ocr: bool,

    /// Disable searchable text (OCR) (overrides preset default)
    #[arg(long, conflicts_with = "ocr")]
    pub no_ocr: bool,

    /// Language(s) for OCR (for example: tur or eng+tur); implies --ocr
    #[arg(long, alias = "lang", value_name = "LANG", conflicts_with = "no_ocr")]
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
