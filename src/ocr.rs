use anyhow::{Context, Result, bail};
use image::ImageFormat;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use crate::output::ScannedPage;
use crate::sane::PrivateWorkspace;

/// Builds a searchable PDF using the system `tesseract` command (invoked directly, never via a shell).
/// All temporary page images live inside the private 0700 workspace and are deleted on drop.
pub fn save_searchable_pdf(
    pages: &[ScannedPage],
    lang: &str,
    dest: &Path,
) -> Result<()> {
    if pages.is_empty() {
        bail!("No scanned pages to save.");
    }

    let workspace = PrivateWorkspace::new()?;
    let mut list_contents = String::new();

    for (idx, page) in pages.iter().enumerate() {
        let file_name = format!("ocr-page-{:02}.png", idx + 1);
        let page_path = workspace.path().join(&file_name);
        page.image
            .save_with_format(&page_path, ImageFormat::Png)
            .with_context(|| format!("Failed to prepare page {} for OCR.", idx + 1))?;
        list_contents.push_str(&page_path.to_string_lossy());
        list_contents.push('\n');
    }

    let list_path = workspace.write_private_file("pages.txt", list_contents.as_bytes())?;
    let out_base = workspace.path().join("ocr-result");
    let dpi = pages[0].dpi.max(70);

    let output = Command::new("tesseract")
        .arg(&list_path)
        .arg(&out_base)
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("-l")
        .arg(lang)
        .arg("pdf")
        .output()
        .map_err(|err| {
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
    use image::{DynamicImage, Rgb, RgbImage};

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
        save_searchable_pdf(&[page], "eng", &dest).unwrap();
        let bytes = fs::read(&dest).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }
}
