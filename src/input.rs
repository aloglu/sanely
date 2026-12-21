use anyhow::{Context, Result, bail};
use image::{DynamicImage, GrayImage, Luma};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::presets::ColorMode;
use crate::sane::PrivateWorkspace;

/// Loads one or more existing PNG, JPEG, or PDF files as images for processing through sanely.
/// PDF pages are rendered safely via `pdftoppm` inside a private 0700 temporary workspace.
pub fn load_input_images(paths: &[PathBuf], dpi: u32) -> Result<Vec<DynamicImage>> {
    if paths.is_empty() {
        bail!("No input files provided.");
    }

    let mut images = Vec::new();
    for path in paths {
        if !path.exists() {
            bail!("Input file not found: {}", path.display());
        }
        let is_pdf = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("pdf"))
            .unwrap_or(false);

        if is_pdf {
            let rendered = render_pdf_pages(path, dpi)?;
            images.extend(rendered);
        } else {
            let img = image::open(path)
                .with_context(|| format!("Failed to open image file {}", path.display()))?;
            images.push(img);
        }
    }

    if images.is_empty() {
        bail!("No pages could be loaded from the input files.");
    }

    Ok(images)
}

fn render_pdf_pages(pdf_path: &Path, dpi: u32) -> Result<Vec<DynamicImage>> {
    let workspace = PrivateWorkspace::new()?;
    let prefix = workspace.path().join("pdf-page");

    let output = Command::new("pdftoppm")
        .arg("-png")
        .arg("-r")
        .arg(dpi.max(72).to_string())
        .arg(pdf_path)
        .arg(&prefix)
        .output()
        .map_err(|err| {
            if err.kind() == ErrorKind::NotFound {
                anyhow::anyhow!(
                    "`pdftoppm` (poppler) is required to process existing PDF files. Install poppler or pass PNG/JPEG images."
                )
            } else {
                anyhow::anyhow!("Failed to run `pdftoppm`: {err}")
            }
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "Failed to render PDF '{}': {}",
            pdf_path.display(),
            stderr.trim()
        );
    }

    let mut pngs: Vec<PathBuf> = fs::read_dir(workspace.path())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    pngs.sort_by_key(|p| trailing_page_number(p));

    let mut pages = Vec::with_capacity(pngs.len());
    for p in pngs {
        let img = image::open(&p)
            .with_context(|| format!("Failed to decode rendered PDF page {}", p.display()))?;
        pages.push(img);
    }

    Ok(pages)
}

fn trailing_page_number(path: &Path) -> (u64, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let num = stem
        .rsplit('-')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(u64::MAX);
    (num, stem.to_string())
}

/// Applies grayscale or adaptive Otsu black-and-white conversion to an input image.
pub fn apply_color_mode(img: DynamicImage, mode: ColorMode) -> DynamicImage {
    match mode {
        ColorMode::Color => img,
        ColorMode::Gray => DynamicImage::ImageLuma8(img.to_luma8()),
        ColorMode::Bw => {
            let gray = img.to_luma8();
            let threshold = otsu_threshold(&gray);
            let mut bw = GrayImage::new(gray.width(), gray.height());
            for (x, y, p) in gray.enumerate_pixels() {
                let v = if p[0] > threshold { 255 } else { 0 };
                bw.put_pixel(x, y, Luma([v]));
            }
            DynamicImage::ImageLuma8(bw)
        }
    }
}

/// Computes an adaptive threshold separating dark ink from light paper using Otsu's method.
fn otsu_threshold(gray: &GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    let total = (gray.width() as u64) * (gray.height() as u64);
    if total == 0 {
        return 128;
    }
    for p in gray.pixels() {
        hist[p[0] as usize] += 1;
    }

    let mut sum_all = 0.0f64;
    for (i, &c) in hist.iter().enumerate() {
        sum_all += (i as f64) * (c as f64);
    }

    let mut sum_b = 0.0f64;
    let mut weight_b = 0u64;
    let mut best_var = -1.0f64;
    let mut best_t = 128u8;

    for (t, &count) in hist.iter().enumerate() {
        weight_b += count;
        if weight_b == 0 {
            continue;
        }
        let weight_f = total - weight_b;
        if weight_f == 0 {
            break;
        }
        sum_b += (t as f64) * (count as f64);
        let mean_b = sum_b / (weight_b as f64);
        let mean_f = (sum_all - sum_b) / (weight_f as f64);
        let diff = mean_b - mean_f;
        let between_var = (weight_b as f64) * (weight_f as f64) * diff * diff;
        if between_var > best_var {
            best_var = between_var;
            best_t = t as u8;
        }
    }

    best_t
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};

    #[test]
    fn loads_existing_png_and_converts_to_bw() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.png");
        let img = RgbImage::from_fn(60, 60, |x, _| {
            if x < 30 {
                Rgb([20, 20, 20])
            } else {
                Rgb([240, 240, 240])
            }
        });
        img.save_with_format(&path, ImageFormat::Png).unwrap();

        let loaded = load_input_images(&[path], 300).unwrap();
        assert_eq!(loaded.len(), 1);
        let bw = apply_color_mode(loaded.into_iter().next().unwrap(), ColorMode::Bw).to_luma8();
        assert_eq!(bw.get_pixel(5, 5)[0], 0);
        assert_eq!(bw.get_pixel(50, 5)[0], 255);
    }
}
