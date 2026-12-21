use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use crate::config::AlignmentCorner;
use crate::presets::ColorMode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannerDevice {
    pub id: String,
    pub vendor: String,
    pub model: String,
    pub device_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolutionSpec {
    Discrete(Vec<u32>),
    Range { min: u32, max: u32, step: Option<u32> },
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScannerCapabilities {
    pub bed_width_mm: Option<f64>,
    pub bed_height_mm: Option<f64>,
    pub modes: Vec<String>,
    pub resolutions: ResolutionSpec,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScanRectMm {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub device: Option<String>,
    pub mode: Option<String>,
    pub dpi: u32,
    pub source: Option<String>,
    pub rect: ScanRectMm,
}

/// A private temporary directory (mode 0700 on Unix) that deletes all raw scans on drop.
pub struct PrivateWorkspace {
    dir: TempDir,
}

impl PrivateWorkspace {
    pub fn new() -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("sanely-")
            .tempdir()
            .context("Failed to create private temporary workspace.")?;

        #[cfg(unix)]
        {
            let perms = fs::Permissions::from_mode(0o700);
            fs::set_permissions(dir.path(), perms)
                .context("Failed to restrict temporary workspace permissions.")?;
        }

        Ok(Self { dir })
    }

    pub fn write_private_file(&self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
        let path = self.dir.path().join(name);
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            opts.mode(0o600);
        }
        let mut file: File = opts
            .open(&path)
            .with_context(|| format!("Failed to create temporary file {}", path.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("Failed to write temporary file {}", path.display()))?;
        Ok(path)
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

/// Lists connected SANE devices using `scanimage -f`.
pub fn list_devices() -> Result<Vec<ScannerDevice>> {
    let output = Command::new("scanimage")
        .args(["-f", "%d\t%v\t%m\t%t%n"])
        .output()
        .context("Failed to run `scanimage`. Make sure SANE is installed.")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("SANE failed while listing scanners: {}", stderr.trim());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_device_list(&stdout))
}

pub fn parse_device_list(stdout: &str) -> Vec<ScannerDevice> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let parts: Vec<&str> = trimmed.split('\t').collect();
            if parts.len() < 4 {
                return None;
            }
            Some(ScannerDevice {
                id: parts[0].trim().to_string(),
                vendor: parts[1].trim().to_string(),
                model: parts[2].trim().to_string(),
                device_type: parts[3].trim().to_string(),
            })
        })
        .collect()
}

/// Queries live capabilities from SANE using `scanimage -A`.
pub fn query_capabilities(device: Option<&str>) -> Result<ScannerCapabilities> {
    let mut cmd = Command::new("scanimage");
    if let Some(dev) = device {
        cmd.args(["-d", dev]);
    }
    cmd.arg("-A");

    let output = cmd
        .output()
        .context("Failed to run `scanimage -A`. Make sure SANE is installed.")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("SANE could not read scanner options: {}", stderr.trim());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_capabilities(&stdout))
}

pub fn parse_capabilities(output: &str) -> ScannerCapabilities {
    let mut caps = ScannerCapabilities {
        bed_width_mm: None,
        bed_height_mm: None,
        modes: Vec::new(),
        resolutions: ResolutionSpec::Unknown,
        sources: Vec::new(),
    };

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("--mode ") {
            caps.modes = parse_pipe_list(rest);
        } else if let Some(rest) = line.strip_prefix("--source ") {
            caps.sources = parse_pipe_list(rest);
        } else if let Some(rest) = line.strip_prefix("--resolution ") {
            caps.resolutions = parse_resolution_spec(rest);
        } else if let Some(rest) = line.strip_prefix("-x ") {
            if let Some((_, max)) = parse_mm_range(rest) {
                caps.bed_width_mm = Some(max);
            }
        } else if let Some(rest) = line.strip_prefix("-y ") {
            if let Some((_, max)) = parse_mm_range(rest) {
                caps.bed_height_mm = Some(max);
            }
        }
    }

    caps
}

fn strip_default_bracket(s: &str) -> &str {
    let s = s.split('[').next().unwrap_or(s);
    let s = s.split('(').next().unwrap_or(s);
    s.trim()
}

fn parse_pipe_list(rest: &str) -> Vec<String> {
    let cleaned = strip_default_bracket(rest);
    cleaned
        .split('|')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn parse_mm_range(rest: &str) -> Option<(f64, f64)> {
    let cleaned = strip_default_bracket(rest);
    let token = cleaned.split_whitespace().next()?;
    // Some backends (such as pixma) prefix ranges with "auto|", e.g. "auto|0..216.069mm".
    let range_part = token.rsplit('|').next()?;
    let without_unit = range_part.trim_end_matches("mm");
    let (min_s, max_s) = without_unit.split_once("..")?;
    let min = min_s.parse::<f64>().ok()?;
    let max = max_s.parse::<f64>().ok()?;
    Some((min, max))
}

fn parse_resolution_spec(rest: &str) -> ResolutionSpec {
    let step = rest.find("in steps of ").and_then(|idx| {
        let tail = &rest[idx + "in steps of ".len()..];
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u32>().ok()
    });

    let cleaned = strip_default_bracket(rest);
    let token = cleaned.split_whitespace().next().unwrap_or("");
    let without_unit = token.trim_end_matches("dpi");

    if let Some((min_s, max_s)) = without_unit.split_once("..") {
        if let (Ok(min), Ok(max)) = (min_s.parse::<u32>(), max_s.parse::<u32>()) {
            return ResolutionSpec::Range { min, max, step };
        }
    }

    if without_unit.contains('|') {
        let vals: Vec<u32> = without_unit
            .split('|')
            .filter_map(|v| v.trim().trim_end_matches("dpi").parse::<u32>().ok())
            .collect();
        if !vals.is_empty() {
            return ResolutionSpec::Discrete(vals);
        }
    }

    ResolutionSpec::Unknown
}

/// Maps our logical color mode to the exact mode string supported by the connected scanner.
pub fn resolve_sane_mode(requested: ColorMode, available: &[String]) -> Result<Option<String>> {
    if available.is_empty() {
        return Ok(None);
    }

    let candidates: &[&str] = match requested {
        ColorMode::Color => &["color", "24bit color", "true color"],
        ColorMode::Gray => &["gray", "grey", "grayscale", "8bit gray"],
        ColorMode::Bw => &["lineart", "monochrome", "black & white", "bw", "halftone"],
    };

    for wanted in candidates {
        if let Some(found) = available
            .iter()
            .find(|m| m.to_ascii_lowercase() == *wanted)
        {
            return Ok(Some(found.clone()));
        }
    }

    // Fallback: partial match
    for wanted in candidates {
        if let Some(found) = available
            .iter()
            .find(|m| m.to_ascii_lowercase().contains(wanted))
        {
            return Ok(Some(found.clone()));
        }
    }

    bail!(
        "Scanner does not support '{}' mode. Available modes: {}.",
        requested.as_str(),
        available.join(", ")
    );
}

/// Validates requested DPI against live scanner capabilities.
pub fn validate_dpi(requested: u32, spec: &ResolutionSpec) -> Result<()> {
    if requested == 0 {
        bail!("DPI must be greater than zero.");
    }
    match spec {
        ResolutionSpec::Discrete(values) => {
            if !values.contains(&requested) {
                let list: Vec<String> = values.iter().map(ToString::to_string).collect();
                bail!(
                    "Scanner does not support {} DPI. Supported values: {}.",
                    requested,
                    list.join(", ")
                );
            }
        }
        ResolutionSpec::Range { min, max, step } => {
            if requested < *min || requested > *max {
                bail!(
                    "Scanner supports DPI from {} to {}, not {}.",
                    min,
                    max,
                    requested
                );
            }
            if let Some(s) = step {
                if *s > 0 && (requested - min) % s != 0 {
                    bail!(
                        "Scanner supports DPI in steps of {} starting from {}.",
                        s,
                        min
                    );
                }
            }
        }
        ResolutionSpec::Unknown => {}
    }
    Ok(())
}

/// Computes the exact SANE scan rectangle in mm from the alignment corner and scanner bed bounds.
pub fn compute_scan_rect(
    width_mm: f64,
    height_mm: f64,
    margin_mm: f64,
    corner: AlignmentCorner,
    bed_width_mm: Option<f64>,
    bed_height_mm: Option<f64>,
) -> Result<ScanRectMm> {
    if width_mm <= 0.0 || height_mm <= 0.0 {
        bail!("Scan width and height must be positive.");
    }

    let mut target_w = width_mm + margin_mm;
    let mut target_h = height_mm + margin_mm;

    if let Some(max_w) = bed_width_mm {
        if width_mm > max_w + 0.5 {
            bail!(
                "Requested width ({:.1} mm) is larger than the scanner glass ({:.1} mm).",
                width_mm,
                max_w
            );
        }
        target_w = target_w.min(max_w);
    }

    if let Some(max_h) = bed_height_mm {
        if height_mm > max_h + 0.5 {
            bail!(
                "Requested height ({:.1} mm) is larger than the scanner glass ({:.1} mm).",
                height_mm,
                max_h
            );
        }
        target_h = target_h.min(max_h);
    }

    let left = match corner {
        AlignmentCorner::TopLeft => 0.0,
        AlignmentCorner::TopRight => {
            let max_w = bed_width_mm.context(
                "Cannot calculate top-right corner because the scanner did not report its bed width.",
            )?;
            (max_w - target_w).max(0.0)
        }
    };

    Ok(ScanRectMm {
        left,
        top: 0.0,
        width: target_w,
        height: target_h,
    })
}

/// Runs `scanimage` directly (never through a shell) and returns the raw PNG bytes.
pub fn scan_page(req: &ScanRequest) -> Result<Vec<u8>> {
    let mut args: Vec<String> = Vec::new();

    if let Some(dev) = &req.device {
        args.push("-d".to_string());
        args.push(dev.clone());
    }

    args.push("--format=png".to_string());
    args.push(format!("--resolution={}", req.dpi));

    if let Some(mode) = &req.mode {
        args.push("--mode".to_string());
        args.push(mode.clone());
    }

    if let Some(source) = &req.source {
        args.push("--source".to_string());
        args.push(source.clone());
    }

    args.push("-l".to_string());
    args.push(format!("{:.2}", req.rect.left));
    args.push("-t".to_string());
    args.push(format!("{:.2}", req.rect.top));
    args.push("-x".to_string());
    args.push(format!("{:.2}", req.rect.width));
    args.push("-y".to_string());
    args.push(format!("{:.2}", req.rect.height));

    let output = Command::new("scanimage")
        .args(&args)
        .output()
        .context("Failed to execute `scanimage`.")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("Scanning failed: {}", stderr.trim());
    }

    if output.stdout.is_empty() {
        bail!("Scanner returned an empty image.");
    }

    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sane_capabilities_output() {
        let sample = r#"
All options specific to device `airscan:e0:Test Scanner':
  Standard:
    --mode Color|Gray|Lineart [Color]
        Selects the scan mode
    --resolution 75|150|300|600dpi [75]
        Sets the resolution of the scanned image.
    --source Flatbed|ADF [Flatbed]
  Geometry:
    -l 0..215.9mm [0]
    -t 0..297.18mm [0]
    -x 0..215.9mm [215.9]
    -y 0..297.18mm [297.18]
"#;
        let caps = parse_capabilities(sample);
        assert_eq!(caps.bed_width_mm, Some(215.9));
        assert_eq!(caps.bed_height_mm, Some(297.18));
        assert_eq!(caps.modes, vec!["Color", "Gray", "Lineart"]);
        assert_eq!(caps.sources, vec!["Flatbed", "ADF"]);
        assert_eq!(
            caps.resolutions,
            ResolutionSpec::Discrete(vec![75, 150, 300, 600])
        );
    }

    #[test]
    fn parses_range_resolution() {
        let sample = "    --resolution 50..1200dpi (in steps of 25) [100]\n";
        let caps = parse_capabilities(sample);
        assert_eq!(
            caps.resolutions,
            ResolutionSpec::Range {
                min: 50,
                max: 1200,
                step: Some(25),
            }
        );
        assert!(validate_dpi(300, &caps.resolutions).is_ok());
        assert!(validate_dpi(310, &caps.resolutions).is_err());
    }

    #[test]
    fn parses_pixma_auto_prefixed_mm_ranges() {
        let sample = r#"
    --resolution auto||75|150|300|600dpi [75]
    --mode auto|Color|Gray|Lineart [Color]
    -l auto|0..216.069mm [0]
    -t auto|0..297.011mm [0]
    -x auto|0..216.069mm [216.069]
    -y auto|0..297.011mm [297.011]
"#;
        let caps = parse_capabilities(sample);
        assert_eq!(caps.bed_width_mm, Some(216.069));
        assert_eq!(caps.bed_height_mm, Some(297.011));
        assert_eq!(caps.modes, vec!["auto", "Color", "Gray", "Lineart"]);
        assert_eq!(
            caps.resolutions,
            ResolutionSpec::Discrete(vec![75, 150, 300, 600])
        );
    }

    #[test]
    fn computes_top_left_and_top_right_rects() {
        let rect_l = compute_scan_rect(
            85.6,
            54.0,
            5.0,
            AlignmentCorner::TopLeft,
            Some(215.9),
            Some(297.0),
        )
        .unwrap();
        assert!((rect_l.left - 0.0).abs() < 1e-6);
        assert!((rect_l.width - 90.6).abs() < 1e-6);
        assert!((rect_l.height - 59.0).abs() < 1e-6);

        let rect_r = compute_scan_rect(
            85.6,
            54.0,
            5.0,
            AlignmentCorner::TopRight,
            Some(215.9),
            Some(297.0),
        )
        .unwrap();
        assert!((rect_r.left - (215.9 - 90.6)).abs() < 1e-6);
        assert!((rect_r.width - 90.6).abs() < 1e-6);
    }

    #[test]
    fn resolves_color_modes_safely() {
        let modes = vec!["Color".into(), "Gray".into(), "Lineart".into()];
        assert_eq!(
            resolve_sane_mode(ColorMode::Bw, &modes).unwrap(),
            Some("Lineart".into())
        );
        assert_eq!(
            resolve_sane_mode(ColorMode::Color, &modes).unwrap(),
            Some("Color".into())
        );
    }
}
