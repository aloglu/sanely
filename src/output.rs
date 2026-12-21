use anyhow::{Context, Result, bail};
use chrono::Local;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use crate::presets::OutputFormat;

const POINTS_PER_INCH: f32 = 72.0;
const PDF_JPEG_QUALITY: u8 = 92;

pub struct ScannedPage {
    pub image: DynamicImage,
    pub dpi: u32,
}

/// Resolves the final output path without silently overwriting existing files when using a directory.
/// When `create_dirs` is false (for `--dry-run`), no directories are created on disk.
pub fn resolve_output_path(
    explicit_output: Option<&Path>,
    save_dir: &Path,
    preset_name: &str,
    format: OutputFormat,
    create_dirs: bool,
) -> Result<PathBuf> {
    if let Some(out) = explicit_output {
        if create_dirs
            && let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create output folder {}", parent.display())
            })?;
        }
        return Ok(out.to_path_buf());
    }

    if create_dirs {
        fs::create_dir_all(save_dir)
            .with_context(|| format!("Failed to create save folder {}", save_dir.display()))?;
    }

    let safe_preset: String = preset_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let ext = format.extension();

    let base = save_dir.join(format!("sanely-{safe_preset}-{stamp}.{ext}"));
    if !base.exists() {
        return Ok(base);
    }

    for counter in 1..=9999 {
        let candidate = save_dir.join(format!("sanely-{safe_preset}-{stamp}-{counter:02}.{ext}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    bail!("Could not find an unused output filename in {}", save_dir.display());
}

/// Saves one or more scanned pages according to the chosen output format.
/// Returns the list of written file paths.
pub fn save_pages(
    pages: &[ScannedPage],
    format: OutputFormat,
    dest: &Path,
) -> Result<Vec<PathBuf>> {
    if pages.is_empty() {
        bail!("No scanned pages to save.");
    }

    match format {
        OutputFormat::Pdf => {
            save_as_pdf(pages, dest)?;
            Ok(vec![dest.to_path_buf()])
        }
        OutputFormat::Png | OutputFormat::Jpeg => save_as_images(pages, format, dest),
    }
}

/// Writes a single or multi-page PDF directly in pure Rust, sized to physical dimensions via DPI.
pub fn save_as_pdf(pages: &[ScannedPage], dest: &Path) -> Result<()> {
    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);

    let mut next_id = 3;
    let mut page_ids = Vec::with_capacity(pages.len());

    struct PageRefs {
        page_id: Ref,
        content_id: Ref,
        image_id: Ref,
    }

    let mut refs = Vec::with_capacity(pages.len());
    for _ in pages {
        let page_id = Ref::new(next_id);
        let content_id = Ref::new(next_id + 1);
        let image_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(page_id);
        refs.push(PageRefs {
            page_id,
            content_id,
            image_id,
        });
    }

    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id)
        .kids(page_ids.iter().copied())
        .count(pages.len() as i32);

    for (page, r) in pages.iter().zip(refs.iter()) {
        let rgb = page.image.to_rgb8();
        let (px_w, px_h) = rgb.dimensions();

        let mut jpeg_bytes = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), PDF_JPEG_QUALITY);
        encoder
            .encode_image(&rgb)
            .context("Failed to encode scanned page for PDF.")?;

        let dpi = page.dpi.max(1) as f32;
        let width_pt = (px_w as f32 / dpi) * POINTS_PER_INCH;
        let height_pt = (px_h as f32 / dpi) * POINTS_PER_INCH;

        let mut img_xobj = pdf.image_xobject(r.image_id, &jpeg_bytes);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(px_w as i32);
        img_xobj.height(px_h as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([width_pt, 0.0, 0.0, height_pt, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        let content_bytes = content.finish();
        pdf.stream(r.content_id, &content_bytes);

        let mut pdf_page = pdf.page(r.page_id);
        pdf_page.parent(pages_id);
        pdf_page.media_box(Rect::new(0.0, 0.0, width_pt, height_pt));
        pdf_page.contents(r.content_id);
        pdf_page
            .resources()
            .x_objects()
            .pair(Name(b"Im0"), r.image_id);
        pdf_page.finish();
    }

    let bytes = pdf.finish();
    fs::write(dest, bytes)
        .with_context(|| format!("Failed to write PDF file {}", dest.display()))?;
    Ok(())
}

fn save_as_images(
    pages: &[ScannedPage],
    format: OutputFormat,
    dest: &Path,
) -> Result<Vec<PathBuf>> {
    let img_fmt = match format {
        OutputFormat::Png => ImageFormat::Png,
        OutputFormat::Jpeg => ImageFormat::Jpeg,
        OutputFormat::Pdf => unreachable!(),
    };

    let mut written = Vec::with_capacity(pages.len());

    if pages.len() == 1 {
        save_single_image(&pages[0].image, img_fmt, dest)?;
        written.push(dest.to_path_buf());
        return Ok(written);
    }

    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("scan");
    let ext = dest
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or(format.extension());

    for (idx, page) in pages.iter().enumerate() {
        let page_path = parent.join(format!("{stem}-{:02}.{ext}", idx + 1));
        save_single_image(&page.image, img_fmt, &page_path)?;
        written.push(page_path);
    }

    Ok(written)
}

fn save_single_image(img: &DynamicImage, format: ImageFormat, dest: &Path) -> Result<()> {
    if format == ImageFormat::Jpeg {
        let rgb = img.to_rgb8();
        let mut out = fs::File::create(dest)
            .with_context(|| format!("Failed to create {}", dest.display()))?;
        let mut encoder = JpegEncoder::new_with_quality(&mut out, PDF_JPEG_QUALITY);
        encoder
            .encode_image(&rgb)
            .with_context(|| format!("Failed to save JPEG {}", dest.display()))?;
        return Ok(());
    }

    img.save_with_format(dest, format)
        .with_context(|| format!("Failed to save image {}", dest.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbImage;

    fn sample_page(w: u32, h: u32) -> ScannedPage {
        let img = RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 128]));
        ScannedPage {
            image: DynamicImage::ImageRgb8(img),
            dpi: 300,
        }
    }

    #[test]
    fn writes_valid_multipage_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let pdf_path = dir.path().join("test.pdf");
        let pages = vec![sample_page(300, 400), sample_page(300, 400)];

        save_as_pdf(&pages, &pdf_path).unwrap();

        let bytes = fs::read(&pdf_path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 2"));
    }

    #[test]
    fn dry_run_resolve_output_path_does_not_create_dir() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("should-not-exist");
        let path = resolve_output_path(None, &nested, "a4", OutputFormat::Pdf, false).unwrap();
        assert!(path.starts_with(&nested));
        assert!(!nested.exists());
    }

    #[test]
    fn writes_numbered_images_for_multipage_png() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("photo.png");
        let pages = vec![sample_page(100, 100), sample_page(100, 100)];

        let files = save_pages(&pages, OutputFormat::Png, &base).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files[0].exists());
        assert!(files[1].exists());
    }
}
