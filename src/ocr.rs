use anyhow::{Context, Result, bail};
use directories::ProjectDirs;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::output::ScannedPage;
use crate::sane::PrivateWorkspace;

const TESSDATA_BEST_BASE_URL: &str =
    "https://github.com/tesseract-ocr/tessdata_best/raw/main";
const SYSTEM_TESSDATA_DIRS: &[&str] = &[
    "/usr/share/tessdata",
    "/usr/share/tesseract-ocr/5/tessdata",
    "/usr/share/tesseract-ocr/4.00/tessdata",
    "/usr/local/share/tessdata",
];
const MIN_OSD_CONFIDENCE: f64 = 1.5;

pub fn local_tessdata_dir() -> Result<PathBuf> {
    let proj = ProjectDirs::from("", "", "sanely")
        .context("Could not determine the user data directory.")?;
    Ok(proj.data_dir().join("tessdata"))
}

fn find_system_tessdata_dir() -> Option<PathBuf> {
    SYSTEM_TESSDATA_DIRS
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_dir())
}

/// Validates a Tesseract language code (letters, digits, underscore only; prevents path traversal).
pub fn validate_lang_code(lang: &str) -> Result<String> {
    let trimmed = lang.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        bail!("Invalid OCR language code '{lang}'. Use a code like 'eng', 'tur', or 'deu'.");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        bail!(
            "Invalid OCR language code '{lang}'. Only letters, numbers, and underscores are allowed."
        );
    }
    Ok(trimmed.to_string())
}

/// Returns the active tessdata directory (using the user directory if any local packs exist).
pub fn active_tessdata_dir() -> Option<PathBuf> {
    if let Ok(local) = local_tessdata_dir() {
        if local.is_dir() && has_any_traineddata(&local) {
            return Some(local);
        }
    }
    find_system_tessdata_dir()
}

fn has_any_traineddata(dir: &Path) -> bool {
    fs::read_dir(dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("traineddata"))
        })
        .unwrap_or(false)
}

/// Lists all available OCR languages (excluding internal `osd`).
pub fn list_languages() -> Result<Vec<String>> {
    let mut langs = BTreeSet::new();

    for dir in [local_tessdata_dir().ok(), find_system_tessdata_dir()]
        .into_iter()
        .flatten()
    {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("traineddata") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        if stem != "osd" {
                            langs.insert(stem.to_string());
                        }
                    }
                }
            }
        }
    }

    Ok(langs.into_iter().collect())
}

/// Downloads a high-accuracy `tessdata_best` language pack into `~/.local/share/sanely/tessdata/`.
/// Uses HTTPS-only `curl` without a shell, and links any system `.traineddata` files so combined
/// languages (such as `eng+tur`) and `osd` work together seamlessly.
pub fn install_language(raw_lang: &str) -> Result<PathBuf> {
    let lang = validate_lang_code(raw_lang)?;
    let dir = local_tessdata_dir()?;
    fs::create_dir_all(&dir)
        .with_context(|| format!("Failed to create OCR data folder {}", dir.display()))?;

    link_system_tessdata_into(&dir);

    let dest = dir.join(format!("{lang}.traineddata"));
    let tmp = dir.join(format!("{lang}.traineddata.part"));
    let url = format!("{TESSDATA_BEST_BASE_URL}/{lang}.traineddata");

    println!("Downloading high-accuracy OCR language '{lang}'...");
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--output",
        ])
        .arg(&tmp)
        .arg(&url)
        .output()
        .map_err(|err| {
            if err.kind() == ErrorKind::NotFound {
                anyhow::anyhow!("`curl` is required to download OCR language packs.")
            } else {
                anyhow::anyhow!("Failed to run `curl`: {err}")
            }
        })?;

    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "Could not download language '{lang}'. Check the language code (for example: eng, tur, deu, fra). Details: {}",
            stderr.trim()
        );
    }

    let meta = fs::metadata(&tmp).context("Failed to inspect downloaded OCR file.")?;
    if meta.len() < 1024 {
        let _ = fs::remove_file(&tmp);
        bail!("Downloaded file for '{lang}' looks incomplete.");
    }

    // Replace existing symlink or file atomically.
    if dest.exists() || dest.symlink_metadata().is_ok() {
        let _ = fs::remove_file(&dest);
    }
    fs::rename(&tmp, &dest)
        .with_context(|| format!("Failed to save OCR language file to {}", dest.display()))?;

    Ok(dest)
}

#[cfg(unix)]
fn link_system_tessdata_into(local_dir: &Path) {
    let Some(sys_dir) = find_system_tessdata_dir() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&sys_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name() {
            let target = local_dir.join(name);
            if !target.exists() && target.symlink_metadata().is_err() {
                let _ = std::os::unix::fs::symlink(&path, &target);
            }
        }
    }
}

#[cfg(not(unix))]
fn link_system_tessdata_into(_local_dir: &Path) {}

/// Verifies every requested language in a `+`-separated spec (like `eng+tur`) is installed.
fn verify_languages_installed(lang_spec: &str) -> Result<()> {
    let available: BTreeSet<String> = list_languages()?.into_iter().collect();
    for part in lang_spec.split('+') {
        let code = validate_lang_code(part)?;
        if !available.contains(&code) {
            bail!(
                "OCR language '{code}' is not installed. Run `sanely ocr install {code}` to download it."
            );
        }
    }
    Ok(())
}

/// Detects sideways or upside-down text orientation using Tesseract OSD (`--psm 0`).
/// Returns clockwise rotation degrees (0, 90, 180, or 270) needed to make the page upright.
fn detect_orientation_degrees(page_path: &Path, dpi: u32, tessdata_dir: Option<&Path>) -> u16 {
    let mut cmd = Command::new("tesseract");
    if let Some(dir) = tessdata_dir {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    cmd.arg(page_path)
        .arg("stdout")
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("--psm")
        .arg("0");

    let Ok(output) = cmd.output() else {
        return 0;
    };
    if !output.status.success() {
        return 0;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    parse_osd_rotation(&text)
}

pub fn parse_osd_rotation(stdout: &str) -> u16 {
    let mut rotate: u16 = 0;
    let mut confidence: f64 = 0.0;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Rotate:") {
            if let Ok(deg) = rest.trim().parse::<u16>() {
                rotate = deg;
            }
        } else if let Some(rest) = trimmed.strip_prefix("Orientation confidence:") {
            if let Ok(conf) = rest.trim().parse::<f64>() {
                confidence = conf;
            }
        }
    }

    if confidence >= MIN_OSD_CONFIDENCE && matches!(rotate, 90 | 180 | 270) {
        rotate
    } else {
        0
    }
}

fn rotate_upright(img: &DynamicImage, degrees: u16) -> DynamicImage {
    match degrees {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img.clone(),
    }
}

/// Gently stretches contrast so faint text on tinted paper/cards is easier for Tesseract to read.
fn enhance_for_ocr(img: &DynamicImage) -> DynamicImage {
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let mut hist = [0u64; 256];
    let total = (w as u64) * (h as u64);
    if total == 0 {
        return img.clone();
    }

    for p in rgb.pixels() {
        let luma = ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as usize;
        hist[luma.min(255)] += 1;
    }

    // Find 2nd and 98th percentile luminance for safe contrast normalization.
    let low_target = total / 50;
    let high_target = total - total / 50;
    let mut acc = 0u64;
    let mut low = 0u8;
    let mut high = 255u8;
    for (v, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= low_target && low == 0 {
            low = v as u8;
        }
        if acc >= high_target {
            high = v as u8;
            break;
        }
    }

    if high <= low.saturating_add(20) {
        return img.clone();
    }

    let span = (high - low) as f32;
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in rgb.enumerate_pixels() {
        let mut c = [0u8; 3];
        for i in 0..3 {
            let norm = ((p[i] as f32 - low as f32) / span).clamp(0.0, 1.0);
            c[i] = (norm * 255.0).round() as u8;
        }
        out.put_pixel(x, y, Rgb(c));
    }

    DynamicImage::ImageRgb8(out)
}

/// Builds a searchable PDF using Tesseract with optional auto-orientation (`osd`), contrast normalization,
/// LSTM engine (`--oem 1`), and automatic segmentation (`--psm 1`).
pub fn save_searchable_pdf(
    pages: &[ScannedPage],
    lang: &str,
    auto_rotate: bool,
    dest: &Path,
) -> Result<()> {
    if pages.is_empty() {
        bail!("No scanned pages to save.");
    }

    verify_languages_installed(lang)?;

    let tessdata = active_tessdata_dir();
    if let (Some(active), Ok(local)) = (&tessdata, local_tessdata_dir()) {
        if active == &local {
            link_system_tessdata_into(active);
        }
    }
    let workspace = PrivateWorkspace::new()?;
    let mut list_contents = String::new();

    for (idx, page) in pages.iter().enumerate() {
        let enhanced = enhance_for_ocr(&page.image);
        let final_img = if auto_rotate {
            let probe_path = workspace.path().join(format!("osd-probe-{:02}.png", idx + 1));
            enhanced
                .save_with_format(&probe_path, ImageFormat::Png)
                .with_context(|| {
                    format!("Failed to prepare page {} for orientation check.", idx + 1)
                })?;

            let rot =
                detect_orientation_degrees(&probe_path, page.dpi.max(70), tessdata.as_deref());
            if rot != 0 {
                println!("Auto-rotated page {} by {rot} degrees for OCR.", idx + 1);
                rotate_upright(&enhanced, rot)
            } else {
                enhanced
            }
        } else {
            enhanced
        };

        let page_path = workspace.path().join(format!("ocr-page-{:02}.png", idx + 1));
        final_img
            .save_with_format(&page_path, ImageFormat::Png)
            .with_context(|| format!("Failed to prepare page {} for OCR.", idx + 1))?;
        list_contents.push_str(&page_path.to_string_lossy());
        list_contents.push('\n');
    }

    let list_path = workspace.write_private_file("pages.txt", list_contents.as_bytes())?;
    let out_base = workspace.path().join("ocr-result");
    let dpi = pages[0].dpi.max(70);

    let mut cmd = Command::new("tesseract");
    if let Some(dir) = &tessdata {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    cmd.arg(&list_path)
        .arg(&out_base)
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("--oem")
        .arg("1")
        .arg("--psm")
        .arg("1")
        .arg("-l")
        .arg(lang)
        .arg("pdf");

    let output = cmd.output().map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            anyhow::anyhow!(
                "Tesseract is not installed. Install `tesseract` to use --ocr, or run without --ocr."
            )
        } else {
            anyhow::anyhow!("Failed to run `tesseract`: {err}")
        }
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("Tesseract OCR failed: {}", stderr.trim());
    }

    let generated_pdf = workspace.path().join("ocr-result.pdf");
    if !generated_pdf.exists() {
        bail!("Tesseract finished but did not produce a PDF file.");
    }

    fs::copy(&generated_pdf, dest)
        .with_context(|| format!("Failed to save searchable PDF to {}", dest.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_language_codes_safely() {
        assert_eq!(validate_lang_code("eng").unwrap(), "eng");
        assert_eq!(validate_lang_code("chi_sim").unwrap(), "chi_sim");
        assert!(validate_lang_code("../etc/passwd").is_err());
        assert!(validate_lang_code("eng;rm").is_err());
        assert!(validate_lang_code("").is_err());
    }

    #[test]
    fn parses_osd_rotation_output() {
        let sample = "Page number: 0\nOrientation in degrees: 90\nRotate: 270\nOrientation confidence: 8.42\n";
        assert_eq!(parse_osd_rotation(sample), 270);

        let low_conf = "Rotate: 90\nOrientation confidence: 0.40\n";
        assert_eq!(parse_osd_rotation(low_conf), 0);
    }

    #[test]
    fn tesseract_creates_searchable_pdf_with_linked_local_tessdata() {
        if Command::new("tesseract").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let local_tess = dir.path().join("tessdata");
        fs::create_dir_all(&local_tess).unwrap();
        link_system_tessdata_into(&local_tess);

        assert!(local_tess.join("configs").exists());
        assert!(local_tess.join("pdf.ttf").exists());

        let page_path = dir.path().join("page.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 200, Rgb([255, 255, 255])));
        img.save_with_format(&page_path, ImageFormat::Png).unwrap();

        let out_base = dir.path().join("out");
        let status = Command::new("tesseract")
            .arg("--tessdata-dir")
            .arg(&local_tess)
            .arg(&page_path)
            .arg(&out_base)
            .arg("--dpi")
            .arg("150")
            .arg("-l")
            .arg("eng")
            .arg("pdf")
            .status()
            .unwrap();
        assert!(status.success());
        let pdf_bytes = fs::read(dir.path().join("out.pdf")).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn tesseract_creates_searchable_pdf_when_installed() {
        if Command::new("tesseract").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("ocr-test.pdf");
        let page = ScannedPage {
            image: DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 200, Rgb([255, 255, 255]))),
            dpi: 150,
        };
        save_searchable_pdf(&[page], "eng", true, &dest).unwrap();
        let bytes = fs::read(&dest).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }
}
