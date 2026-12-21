use anyhow::{Context, Result, bail};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::presets::{ColorMode, OutputFormat, Preset, WorkflowKind, builtin_presets};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AlignmentCorner {
    #[default]
    TopLeft,
    TopRight,
}

impl AlignmentCorner {
    pub fn as_str(&self) -> &'static str {
        match self {
            AlignmentCorner::TopLeft => "top-left",
            AlignmentCorner::TopRight => "top-right",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomPresetConfig {
    pub description: Option<String>,
    pub width_cm: f64,
    pub height_cm: f64,
    pub dpi: u32,
    pub color_mode: ColorMode,
    pub format: OutputFormat,
    #[serde(default = "default_workflow")]
    pub workflow: WorkflowKind,
    pub auto_crop: Option<bool>,
}

fn default_workflow() -> WorkflowKind {
    WorkflowKind::Document
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub default_device: Option<String>,
    #[serde(default)]
    pub alignment_corner: AlignmentCorner,
    pub output_dir: Option<PathBuf>,
    #[serde(default)]
    pub safety_margin_mm: f64,
    #[serde(default = "default_ocr_lang")]
    pub ocr_lang: String,
    #[serde(default)]
    pub presets: BTreeMap<String, CustomPresetConfig>,
}

fn default_ocr_lang() -> String {
    "eng".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_device: None,
            alignment_corner: AlignmentCorner::TopLeft,
            output_dir: default_documents_dir(),
            safety_margin_mm: 0.0,
            ocr_lang: default_ocr_lang(),
            presets: BTreeMap::new(),
        }
    }
}

pub fn default_documents_dir() -> Option<PathBuf> {
    UserDirs::new().and_then(|u| u.document_dir().map(Path::to_path_buf))
}

pub fn config_file_path() -> Result<PathBuf> {
    let proj = ProjectDirs::from("", "", "sanely")
        .context("Could not determine the user configuration directory.")?;
    Ok(proj.config_dir().join("config.toml"))
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let path = config_file_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read settings file at {}", path.display()))?;
        let cfg: AppConfig = toml::from_str(&raw)
            .with_context(|| format!("Failed to parse settings file at {}", path.display()))?;
        if !cfg.safety_margin_mm.is_finite() || cfg.safety_margin_mm < 0.0 {
            bail!("safety_margin_mm in settings must be zero or positive.");
        }
        Ok(cfg)
    }

    pub fn write_default_file(force: bool) -> Result<PathBuf> {
        let path = config_file_path()?;
        if path.exists() && !force {
            bail!(
                "Settings file already exists at {}. Pass --force to overwrite it.",
                path.display()
            );
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create settings directory {}", parent.display())
            })?;
        }

        let default_dir = default_documents_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".to_string());

        let template = format!(
            r#"# sanely configuration file
# Scanner limits (bed size, supported DPI, color modes) are read live from SANE.

# Optional: set a specific SANE device ID (run `sanely devices` to list them).
# default_device = "airscan:e0:My Scanner"

# Physical corner on your scanner glass where you align items: "top-left" or "top-right".
alignment_corner = "top-left"

# Default folder where scanned files are saved.
output_dir = "{default_dir}"

# Extra scan margin in millimeters around presets (useful with auto-crop).
safety_margin_mm = 0.0

# Default language for optional searchable PDF text (--ocr), for example "eng" or "eng+tur".
ocr_lang = "eng"

# Example custom preset (uncomment to use with `sanely receipt`):
# [presets.receipt]
# description = "Thermal paper receipt (8 x 20 cm)"
# width_cm = 8.0
# height_cm = 20.0
# dpi = 300
# color_mode = "gray"
# format = "pdf"
# workflow = "document"
"#
        );

        fs::write(&path, template)
            .with_context(|| format!("Failed to write settings file at {}", path.display()))?;
        Ok(path)
    }

    /// Merges built-in presets with user-defined presets from settings.
    pub fn all_presets(&self) -> Result<BTreeMap<String, Preset>> {
        let mut map = builtin_presets();
        for (raw_name, custom) in &self.presets {
            let name = raw_name.trim().to_ascii_lowercase();
            if !custom.width_cm.is_finite()
                || !custom.height_cm.is_finite()
                || custom.width_cm <= 0.0
                || custom.height_cm <= 0.0
            {
                bail!("Custom preset '{name}' has invalid dimensions.");
            }
            if custom.dpi == 0 {
                bail!("Custom preset '{name}' must have a positive DPI.");
            }
            map.insert(
                name.clone(),
                Preset {
                    name: name.clone(),
                    description: custom
                        .description
                        .clone()
                        .unwrap_or_else(|| format!("Custom preset ({} x {} cm)", custom.width_cm, custom.height_cm)),
                    width_mm: custom.width_cm * crate::presets::MM_PER_CM,
                    height_mm: custom.height_cm * crate::presets::MM_PER_CM,
                    dpi: custom.dpi,
                    color_mode: custom.color_mode,
                    format: custom.format,
                    workflow: custom.workflow,
                    auto_crop: custom
                        .auto_crop
                        .unwrap_or(!matches!(custom.workflow, WorkflowKind::Document)),
                },
            );
        }
        Ok(map)
    }

    pub fn resolve_output_dir(&self) -> PathBuf {
        self.output_dir
            .clone()
            .or_else(default_documents_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }
}
