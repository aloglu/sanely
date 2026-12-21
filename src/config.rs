use anyhow::{Context, Result, bail};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::presets::{ColorMode, MM_PER_CM, OutputFormat, Preset, WorkflowKind, builtin_presets};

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

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "top-left" | "left" => Ok(AlignmentCorner::TopLeft),
            "top-right" | "right" => Ok(AlignmentCorner::TopRight),
            _ => bail!("Invalid corner '{s}'. Use 'top-left' or 'top-right'."),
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
    #[serde(default)]
    pub round_corners_mm: f64,
    #[serde(default)]
    pub margin_mm: f64,
    #[serde(default)]
    pub rotate_deg: u16,
    #[serde(default)]
    pub ocr: bool,
    pub ocr_lang: Option<String>,
    #[serde(default)]
    pub single_sided: bool,
    #[serde(default)]
    pub separate_pages: bool,
}

impl From<&Preset> for CustomPresetConfig {
    fn from(p: &Preset) -> Self {
        Self {
            description: Some(p.description.clone()),
            width_cm: p.width_mm / MM_PER_CM,
            height_cm: p.height_mm / MM_PER_CM,
            dpi: p.dpi,
            color_mode: p.color_mode,
            format: p.format,
            workflow: p.workflow,
            auto_crop: Some(p.auto_crop),
            round_corners_mm: p.round_corners_mm,
            margin_mm: p.margin_mm,
            rotate_deg: p.rotate_deg,
            ocr: p.ocr,
            ocr_lang: p.ocr_lang.clone(),
            single_sided: p.single_sided,
            separate_pages: p.separate_pages,
        }
    }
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
    pub deleted_builtins: BTreeSet<String>,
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
            deleted_builtins: BTreeSet::new(),
            presets: BTreeMap::new(),
        }
    }
}

pub fn default_documents_dir() -> Option<PathBuf> {
    UserDirs::new().and_then(|u| u.document_dir().map(Path::to_path_buf))
}

/// Expands a leading `~` or `~/...` path to the current user's home directory.
pub fn expand_tilde(path: &Path) -> PathBuf {
    if let Some(raw) = path.to_str() {
        if raw == "~" {
            if let Some(home) = UserDirs::new().map(|u| u.home_dir().to_path_buf()) {
                return home;
            }
        } else if let Some(rest) = raw.strip_prefix("~/")
            && let Some(home) = UserDirs::new().map(|u| u.home_dir().to_path_buf())
        {
            return home.join(rest);
        }
    }
    path.to_path_buf()
}

pub fn config_file_path() -> Result<PathBuf> {
    let proj = ProjectDirs::from("", "", "sanely")
        .context("Could not determine the user configuration directory.")?;
    Ok(proj.config_dir().join("config.toml"))
}

const RESERVED_PRESET_NAMES: &[&str] = &[
    "devices",
    "preset",
    "presets",
    "config",
    "ocr",
    "update",
    "uninstall",
    "help",
];

pub fn validate_preset_name(raw: &str) -> Result<String> {
    let name = raw.trim().to_ascii_lowercase();
    if name.is_empty() || name.len() > 32 {
        bail!("Preset name must be 1 to 32 characters long.");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("Preset name '{name}' may only use letters, numbers, '-' and '_'.");
    }
    if RESERVED_PRESET_NAMES.contains(&name.as_str()) {
        bail!("'{name}' is a reserved command name and cannot be used as a preset name.");
    }
    Ok(name)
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

    pub fn save(&self) -> Result<PathBuf> {
        let path = config_file_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create settings directory {}", parent.display())
            })?;
        }
        let body = toml::to_string_pretty(self).context("Failed to serialize settings.")?;
        fs::write(&path, body)
            .with_context(|| format!("Failed to write settings file at {}", path.display()))?;
        Ok(path)
    }

    pub fn write_default_file(force: bool) -> Result<PathBuf> {
        let path = config_file_path()?;
        if path.exists() && !force {
            bail!(
                "Settings file already exists at {}. Pass --force to overwrite it.",
                path.display()
            );
        }
        let cfg = Self::default();
        cfg.save()
    }

    /// Merges built-in presets (excluding deleted ones) with user-defined presets from settings.
    pub fn all_presets(&self) -> Result<BTreeMap<String, Preset>> {
        let mut map = builtin_presets();
        for deleted in &self.deleted_builtins {
            map.remove(&deleted.trim().to_ascii_lowercase());
        }

        for (raw_name, custom) in &self.presets {
            let name = raw_name.trim().to_ascii_lowercase();
            if !custom.width_cm.is_finite()
                || !custom.height_cm.is_finite()
                || custom.width_cm <= 0.0
                || custom.height_cm <= 0.0
            {
                bail!("Preset '{name}' has invalid dimensions.");
            }
            if custom.dpi == 0 {
                bail!("Preset '{name}' must have a positive DPI.");
            }
            map.insert(
                name.clone(),
                Preset {
                    name: name.clone(),
                    description: custom.description.clone().unwrap_or_else(|| {
                        format!("Custom preset ({:.1} x {:.1} cm)", custom.width_cm, custom.height_cm)
                    }),
                    width_mm: custom.width_cm * MM_PER_CM,
                    height_mm: custom.height_cm * MM_PER_CM,
                    dpi: custom.dpi,
                    color_mode: custom.color_mode,
                    format: custom.format,
                    workflow: custom.workflow,
                    auto_crop: custom
                        .auto_crop
                        .unwrap_or(!matches!(custom.workflow, WorkflowKind::Document)),
                    round_corners_mm: custom.round_corners_mm,
                    margin_mm: custom.margin_mm,
                    rotate_deg: custom.rotate_deg,
                    ocr: custom.ocr,
                    ocr_lang: custom.ocr_lang.clone(),
                    single_sided: custom.single_sided,
                    separate_pages: custom.separate_pages,
                },
            );
        }
        Ok(map)
    }

    pub fn resolve_output_dir(&self) -> PathBuf {
        let raw = self
            .output_dir
            .clone()
            .or_else(default_documents_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        expand_tilde(&raw)
    }

    pub fn delete_preset(&mut self, name: &str) -> Result<()> {
        let key = name.trim().to_ascii_lowercase();
        let builtins = builtin_presets();
        let existed_custom = self.presets.remove(&key).is_some();
        let is_builtin = builtins.contains_key(&key);

        if is_builtin {
            if self.deleted_builtins.contains(&key) && !existed_custom {
                bail!("Preset '{key}' does not exist.");
            }
            self.deleted_builtins.insert(key);
            return Ok(());
        }

        if !existed_custom {
            bail!("Preset '{key}' does not exist.");
        }
        Ok(())
    }

    pub fn reset_presets(&mut self, name: Option<&str>) -> Result<()> {
        let builtins = builtin_presets();
        match name {
            Some(raw) => {
                let key = raw.trim().to_ascii_lowercase();
                if !builtins.contains_key(&key) {
                    bail!("'{key}' is not a built-in preset.");
                }
                self.presets.remove(&key);
                self.deleted_builtins.remove(&key);
            }
            None => {
                for key in builtins.keys() {
                    self.presets.remove(key);
                    self.deleted_builtins.remove(key);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_editing_deleting_and_resetting_builtin_presets() {
        let mut cfg = AppConfig::default();
        assert!(cfg.all_presets().unwrap().contains_key("letter"));

        cfg.delete_preset("letter").unwrap();
        assert!(!cfg.all_presets().unwrap().contains_key("letter"));

        cfg.reset_presets(Some("letter")).unwrap();
        assert!(cfg.all_presets().unwrap().contains_key("letter"));
    }

    #[test]
    fn expands_tilde_paths_to_home_directory() {
        let expanded = expand_tilde(Path::new("~/Scans"));
        assert!(!expanded.to_string_lossy().starts_with('~'));
        assert!(expanded.ends_with("Scans"));
    }

    #[test]
    fn rejects_reserved_preset_names() {
        assert!(validate_preset_name("config").is_err());
        assert!(validate_preset_name("preset").is_err());
        assert_eq!(validate_preset_name("Receipt").unwrap(), "receipt");
    }
}
