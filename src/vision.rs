use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use std::collections::VecDeque;

const MM_PER_INCH: f64 = 25.4;
/// Target width of the downscaled working image used for fast object detection.
const DETECT_MAX_DIM: u32 = 640;
/// Minimum physical object size (each side, in mm) to ignore dust specks and small marks.
const MIN_OBJECT_SIDE_MM: f64 = 18.0;
/// Maximum aspect ratio for a valid scanned object (filters thin glass bezel shadows).
const MAX_ASPECT_RATIO: f64 = 10.0;
/// Outward padding in mm added by Pass 1 so Pass 2 has clean background around all 4 edges to find the exact sharp transition.
const COARSE_PADDING_MM: f64 = 2.0;
/// Maximum distance (in mm) Pass 2 is allowed to trim inward from each coarse edge.
const MAX_REFINE_TRIM_MM: f64 = 4.5;
/// Minimum color distance floor so uniform lids do not trigger on sensor noise.
const MIN_BG_DISTANCE: f64 = 22.0;

#[derive(Debug, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Copy)]
struct RotatedBox {
    center_x: f64,
    center_y: f64,
    width: f64,
    height: f64,
    /// Rotation angle in radians, normalized to [-pi/4, pi/4].
    angle_rad: f64,
}

#[derive(Debug)]
pub enum DetectionOutcome {
    /// One or more cropped and straightened objects were found.
    Cropped(Vec<DynamicImage>),
    /// No clear object stood out from the scanner lid; caller should keep the original image.
    FallbackOriginal,
}

/// Detects, straightens, and tightly crops one or more objects placed anywhere on the scanner glass.
/// Uses convex hull + minimum-area enclosing rectangle so rounded corners (like ID cards) never break detection.
pub fn detect_and_crop(img: &DynamicImage, dpi: u32, allow_multiple: bool) -> DetectionOutcome {
    let rgb = img.to_rgb8();
    let (orig_w, orig_h) = rgb.dimensions();
    if orig_w < 32 || orig_h < 32 {
        return DetectionOutcome::FallbackOriginal;
    }

    let scale = (DETECT_MAX_DIM as f64 / orig_w.max(orig_h) as f64).min(1.0);
    let small_w = ((orig_w as f64 * scale).round() as u32).max(16);
    let small_h = ((orig_h as f64 * scale).round() as u32).max(16);
    let small = image::imageops::resize(&rgb, small_w, small_h, FilterType::Triangle);

    let (bg_rgb, threshold) = estimate_background(&small);

    // Ignore a thin 1.5 mm outer rim on the full glass where scanner bezels cast shadows.
    let px_per_mm_small = (dpi.max(50) as f64 / MM_PER_INCH) * scale;
    let bezel_rim = (1.5 * px_per_mm_small).round() as u32;

    let mut mask = vec![false; (small_w * small_h) as usize];
    for y in bezel_rim..small_h.saturating_sub(bezel_rim) {
        for x in bezel_rim..small_w.saturating_sub(bezel_rim) {
            let p = small.get_pixel(x, y);
            let dist = color_distance(p, &bg_rgb);
            if dist > threshold {
                mask[(y * small_w + x) as usize] = true;
            }
        }
    }

    // Morphological open (remove tiny dust specks) then close (fill small gaps inside objects).
    let mask = morph_erode(&mask, small_w, small_h);
    let mask = morph_dilate(&mask, small_w, small_h);
    let mask = morph_dilate(&mask, small_w, small_h);
    let mask = morph_erode(&mask, small_w, small_h);

    let min_side_px = (MIN_OBJECT_SIDE_MM * px_per_mm_small).max(8.0);
    let min_area_px = (min_side_px * min_side_px) as usize;
    let total_area_px = (small_w * small_h) as usize;

    let components = find_components(&mask, small_w, small_h, min_area_px);
    if components.is_empty() {
        return DetectionOutcome::FallbackOriginal;
    }

    let mut boxes: Vec<(usize, RotatedBox)> = Vec::new();
    for comp in components {
        // If a single component covers > 92% of the entire glass, keep the original full scan.
        if comp.len() * 100 > total_area_px * 92 {
            continue;
        }

        let hull = convex_hull(&comp);
        if hull.len() < 3 {
            continue;
        }

        let rbox = min_area_bounding_box(&hull);
        if rbox.width < min_side_px || rbox.height < min_side_px {
            continue;
        }
        let aspect = rbox.width.max(rbox.height) / rbox.width.min(rbox.height).max(1.0);
        if aspect > MAX_ASPECT_RATIO {
            continue;
        }

        boxes.push((comp.len(), rbox));
    }

    if boxes.is_empty() {
        return DetectionOutcome::FallbackOriginal;
    }

    // Sort largest first.
    boxes.sort_by_key(|a| std::cmp::Reverse(a.0));
    if !allow_multiple {
        boxes.truncate(1);
    } else {
        // Keep objects that are at least 15% of the largest object's area so stray smudges are ignored.
        let largest_area = boxes[0].0;
        boxes.retain(|(area, _)| *area * 100 >= largest_area * 15);
    }

    let inv_scale = 1.0 / scale;
    let pad_px = COARSE_PADDING_MM * (dpi.max(50) as f64 / MM_PER_INCH);

    let mut outputs = Vec::with_capacity(boxes.len());
    for (_, b) in boxes {
        let full_box = RotatedBox {
            center_x: b.center_x * inv_scale,
            center_y: b.center_y * inv_scale,
            width: b.width * inv_scale + 2.0 * pad_px,
            height: b.height * inv_scale + 2.0 * pad_px,
            angle_rad: b.angle_rad,
        };
        let coarse = extract_rotated_box(&rgb, &full_box, bg_rgb);
        let refined = refine_straight_edges(&coarse, bg_rgb, dpi);
        outputs.push(DynamicImage::ImageRgb8(refined));
    }

    DetectionOutcome::Cropped(outputs)
}

/// Pass 2: Full-resolution edge refinement on an already-straightened crop.
/// Measures the middle 60% of each side (avoiding rounded corners) to trim past soft scanner
/// shadows right up to the sharp edge of the object.
fn refine_straight_edges(img: &RgbImage, bg: Rgb<u8>, dpi: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if w < 40 || h < 40 {
        return img.clone();
    }

    let px_per_mm = dpi.max(50) as f64 / MM_PER_INCH;
    let max_trim_x = ((MAX_REFINE_TRIM_MM * px_per_mm).round() as u32).min(w / 8);
    let max_trim_y = ((MAX_REFINE_TRIM_MM * px_per_mm).round() as u32).min(h / 8);

    let mid_x_start = w / 5;
    let mid_x_end = w - w / 5;
    let mid_y_start = h / 5;
    let mid_y_end = h - h / 5;

    let top = find_edge_trim(max_trim_y, |i| {
        row_stats(img, i, mid_x_start, mid_x_end, bg)
    });
    let bottom = find_edge_trim(max_trim_y, |i| {
        row_stats(img, h - 1 - i, mid_x_start, mid_x_end, bg)
    });
    let left = find_edge_trim(max_trim_x, |i| {
        col_stats(img, i, mid_y_start, mid_y_end, bg)
    });
    let right = find_edge_trim(max_trim_x, |i| {
        col_stats(img, w - 1 - i, mid_y_start, mid_y_end, bg)
    });

    let new_w = w.saturating_sub(left + right);
    let new_h = h.saturating_sub(top + bottom);
    if new_w < 20 || new_h < 20 {
        return img.clone();
    }

    image::imageops::crop_imm(img, left, top, new_w, new_h).to_image()
}

/// Returns (median RGB distance from background, median perpendicular gradient) for one row.
fn row_stats(img: &RgbImage, y: u32, x_start: u32, x_end: u32, bg: Rgb<u8>) -> (f64, f64) {
    let h = img.height();
    let y_prev = y.saturating_sub(1);
    let y_next = (y + 1).min(h - 1);
    let mut dists = Vec::with_capacity((x_end - x_start) as usize);
    let mut grads = Vec::with_capacity((x_end - x_start) as usize);

    for x in x_start..x_end {
        dists.push(color_distance(img.get_pixel(x, y), &bg));
        grads.push(color_distance(
            img.get_pixel(x, y_prev),
            img.get_pixel(x, y_next),
        ));
    }

    (median_f64(&mut dists), median_f64(&mut grads))
}

/// Returns (median RGB distance from background, median perpendicular gradient) for one column.
fn col_stats(img: &RgbImage, x: u32, y_start: u32, y_end: u32, bg: Rgb<u8>) -> (f64, f64) {
    let w = img.width();
    let x_prev = x.saturating_sub(1);
    let x_next = (x + 1).min(w - 1);
    let mut dists = Vec::with_capacity((y_end - y_start) as usize);
    let mut grads = Vec::with_capacity((y_end - y_start) as usize);

    for y in y_start..y_end {
        dists.push(color_distance(img.get_pixel(x, y), &bg));
        grads.push(color_distance(
            img.get_pixel(x_prev, y),
            img.get_pixel(x_next, y),
        ));
    }

    (median_f64(&mut dists), median_f64(&mut grads))
}

fn median_f64(vals: &mut [f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    vals[vals.len() / 2]
}

/// Finds how many pixels to trim inward on one side to land on the sharp card edge, skipping soft shadows.
fn find_edge_trim<F>(max_trim: u32, line_fn: F) -> u32
where
    F: Fn(u32) -> (f64, f64),
{
    if max_trim < 4 {
        return 0;
    }

    let stats: Vec<(f64, f64)> = (0..max_trim).map(line_fn).collect();

    // If the outer line is already clearly inside the object, do not trim this side.
    if stats[0].0 > 55.0 {
        return 0;
    }

    let outer_dist = stats[0].0.min(stats[1].0);

    // Look for the sharpest real edge transition where the interior past it clearly leaves the background/shadow.
    let mut best_grad = 0.0;
    let mut best_idx: Option<u32> = None;

    for i in 1..(max_trim.saturating_sub(2) as usize) {
        let (_, grad) = stats[i];
        let interior_dist = stats[i + 2].0;
        if grad >= 12.0 && interior_dist > outer_dist + 12.0 && grad > best_grad {
            best_grad = grad;
            best_idx = Some(i as u32);
        }
    }

    if let Some(idx) = best_idx {
        return idx;
    }

    // Fallback: first line that clearly crosses above soft shadow brightness.
    let shadow_cutoff = (outer_dist + 24.0).max(40.0);
    for (i, (dist, _)) in stats.iter().enumerate() {
        if *dist >= shadow_cutoff {
            return i as u32;
        }
    }

    0
}

/// Normalizes an ID card image to landscape orientation (width >= height) if it was scanned vertically.
pub fn normalize_landscape(img: DynamicImage) -> DynamicImage {
    if img.height() > img.width() {
        img.rotate90()
    } else {
        img
    }
}

/// Applies smooth anti-aliased rounded corners of `radius_mm` (computed from DPI).
/// When `transparent_bg` is true (for PNG), the outer corner triangles become transparent.
/// When `transparent_bg` is false (for PDF/JPEG), they blend smoothly into pure white.
pub fn apply_rounded_corners(
    img: &DynamicImage,
    radius_mm: f64,
    dpi: u32,
    transparent_bg: bool,
) -> DynamicImage {
    if !radius_mm.is_finite() || radius_mm <= 0.0 {
        return img.clone();
    }

    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w < 8 || h < 8 {
        return img.clone();
    }

    let px_per_mm = dpi.max(50) as f64 / MM_PER_INCH;
    let r = (radius_mm * px_per_mm).min((w.min(h) as f64) * 0.45);
    if r < 1.0 {
        return img.clone();
    }

    let wf = w as f64;
    let hf = h as f64;

    // Helper: coverage in [0.0, 1.0] where 1.0 is inside the rounded card and 0.0 is outside.
    let corner_coverage = |x: u32, y: u32| -> f64 {
        let px = x as f64 + 0.5;
        let py = y as f64 + 0.5;

        let cx = if px < r {
            r
        } else if px > wf - r {
            wf - r
        } else {
            return 1.0;
        };

        let cy = if py < r {
            r
        } else if py > hf - r {
            hf - r
        } else {
            return 1.0;
        };

        let dist = (px - cx).hypot(py - cy);
        // 1-pixel smooth anti-aliasing transition across the radius boundary.
        (r + 0.5 - dist).clamp(0.0, 1.0)
    };

    if transparent_bg {
        let mut out = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let p = rgb.get_pixel(x, y);
                let cov = corner_coverage(x, y);
                let alpha = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                out.put_pixel(x, y, Rgba([p[0], p[1], p[2], alpha]));
            }
        }
        DynamicImage::ImageRgba8(out)
    } else {
        let mut out = rgb.clone();
        for y in 0..h {
            for x in 0..w {
                let cov = corner_coverage(x, y);
                if cov < 1.0 {
                    let p = out.get_pixel(x, y);
                    let blended = Rgb([
                        (p[0] as f64 * cov + 255.0 * (1.0 - cov)).round() as u8,
                        (p[1] as f64 * cov + 255.0 * (1.0 - cov)).round() as u8,
                        (p[2] as f64 * cov + 255.0 * (1.0 - cov)).round() as u8,
                    ]);
                    out.put_pixel(x, y, blended);
                }
            }
        }
        DynamicImage::ImageRgb8(out)
    }
}

/// Composes front and back ID card scans neatly stacked on one clean white page.
/// Outer margin is configurable in mm (0 mm for tight edges); a small 4 mm divider separates front and back.
pub fn compose_id_front_and_back(
    front: &DynamicImage,
    back: &DynamicImage,
    dpi: u32,
    outer_margin_mm: f64,
    corner_radius_mm: f64,
) -> DynamicImage {
    let f_norm = normalize_landscape(front.clone());
    let b_norm = normalize_landscape(back.clone());
    let f = apply_rounded_corners(&f_norm, corner_radius_mm, dpi, false).to_rgb8();
    let b = apply_rounded_corners(&b_norm, corner_radius_mm, dpi, false).to_rgb8();

    let card_w = f.width().max(b.width());
    let px_per_mm = dpi.max(50) as f64 / MM_PER_INCH;
    let margin = (outer_margin_mm.max(0.0) * px_per_mm).round() as u32;
    let gap = (4.0 * px_per_mm).round() as u32;

    let canvas_w = card_w + 2 * margin;
    let canvas_h = f.height() + b.height() + gap + 2 * margin;

    let mut canvas = RgbImage::from_pixel(canvas_w, canvas_h, Rgb([255, 255, 255]));

    let fx = (canvas_w - f.width()) / 2;
    let fy = margin;
    image::imageops::overlay(&mut canvas, &f, fx as i64, fy as i64);

    let bx = (canvas_w - b.width()) / 2;
    let by = margin + f.height() + gap;
    image::imageops::overlay(&mut canvas, &b, bx as i64, by as i64);

    DynamicImage::ImageRgb8(canvas)
}

/// Estimates the scanner lid background RGB and adaptive threshold from border strips.
fn estimate_background(img: &RgbImage) -> (Rgb<u8>, f64) {
    let (w, h) = img.dimensions();
    let inset_x = (w / 30).max(2);
    let inset_y = (h / 30).max(2);

    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    let mut samples = Vec::new();

    for x in inset_x..w.saturating_sub(inset_x) {
        for &y in &[inset_y, h.saturating_sub(inset_y + 1)] {
            let p = *img.get_pixel(x, y);
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
            samples.push(p);
        }
    }
    for y in inset_y..h.saturating_sub(inset_y) {
        for &x in &[inset_x, w.saturating_sub(inset_x + 1)] {
            let p = *img.get_pixel(x, y);
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
            samples.push(p);
        }
    }

    if samples.is_empty() {
        return (Rgb([255, 255, 255]), MIN_BG_DISTANCE);
    }

    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = samples.len() / 2;
    let bg = Rgb([rs[mid], gs[mid], bs[mid]]);

    let mut dists: Vec<f64> = samples.iter().map(|p| color_distance(p, &bg)).collect();
    dists.sort_by(|a, b| a.total_cmp(b));
    let mad = dists[dists.len() / 2];

    // Adaptive threshold: well above normal lid noise, bounded for stability.
    let threshold = (mad * 4.5).clamp(MIN_BG_DISTANCE, 75.0);
    (bg, threshold)
}

fn color_distance(a: &Rgb<u8>, b: &Rgb<u8>) -> f64 {
    let dr = a[0] as f64 - b[0] as f64;
    let dg = a[1] as f64 - b[1] as f64;
    let db = a[2] as f64 - b[2] as f64;
    (dr * dr + dg * dg + db * db).sqrt()
}

fn morph_erode(mask: &[bool], w: u32, h: u32) -> Vec<bool> {
    let mut out = vec![false; mask.len()];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let mut all = true;
            'outer: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = (x as i32 + dx) as u32;
                    let ny = (y as i32 + dy) as u32;
                    if !mask[(ny * w + nx) as usize] {
                        all = false;
                        break 'outer;
                    }
                }
            }
            out[(y * w + x) as usize] = all;
        }
    }
    out
}

fn morph_dilate(mask: &[bool], w: u32, h: u32) -> Vec<bool> {
    let mut out = vec![false; mask.len()];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let mut any = false;
            'outer: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = (x as i32 + dx) as u32;
                    let ny = (y as i32 + dy) as u32;
                    if mask[(ny * w + nx) as usize] {
                        any = true;
                        break 'outer;
                    }
                }
            }
            out[(y * w + x) as usize] = any;
        }
    }
    out
}

fn find_components(mask: &[bool], w: u32, h: u32, min_area: usize) -> Vec<Vec<Point>> {
    let mut visited = vec![false; mask.len()];
    let mut components = Vec::new();
    let mut queue = VecDeque::new();

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            if !mask[idx] || visited[idx] {
                continue;
            }
            visited[idx] = true;
            queue.push_back((x, y));
            let mut pts = Vec::new();

            while let Some((cx, cy)) = queue.pop_front() {
                pts.push(Point {
                    x: cx as f64,
                    y: cy as f64,
                });

                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                        let nidx = (ny as u32 * w + nx as u32) as usize;
                        if mask[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            queue.push_back((nx as u32, ny as u32));
                        }
                    }
                }
            }

            if pts.len() >= min_area {
                components.push(pts);
            }
        }
    }

    components
}

/// Andrew's monotone chain convex hull.
fn convex_hull(points: &[Point]) -> Vec<Point> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));

    let cross = |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);

    let mut lower: Vec<Point> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }

    let mut upper: Vec<Point> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Computes the minimum-area enclosing rectangle of a convex hull.
/// Works reliably even when corners are rounded because straight side edges dominate the hull.
fn min_area_bounding_box(hull: &[Point]) -> RotatedBox {
    let mut best_area = f64::INFINITY;
    let mut best_box = RotatedBox {
        center_x: 0.0,
        center_y: 0.0,
        width: 0.0,
        height: 0.0,
        angle_rad: 0.0,
    };

    let n = hull.len();
    for i in 0..n {
        let p1 = hull[i];
        let p2 = hull[(i + 1) % n];
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        if dx.hypot(dy) < 1e-6 {
            continue;
        }

        let mut angle = dy.atan2(dx);
        // Normalize angle to [-pi/4, pi/4] so we straighten tilt without rotating 90 degrees.
        let half_pi = std::f64::consts::FRAC_PI_2;
        let quarter_pi = std::f64::consts::FRAC_PI_4;
        while angle > quarter_pi {
            angle -= half_pi;
        }
        while angle < -quarter_pi {
            angle += half_pi;
        }

        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let mut min_u = f64::INFINITY;
        let mut max_u = f64::NEG_INFINITY;
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;

        for p in hull {
            let u = p.x * cos_a + p.y * sin_a;
            let v = -p.x * sin_a + p.y * cos_a;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }

        let width = max_u - min_u;
        let height = max_v - min_v;
        let area = width * height;

        if area < best_area {
            best_area = area;
            let mid_u = 0.5 * (min_u + max_u);
            let mid_v = 0.5 * (min_v + max_v);
            let center_x = mid_u * cos_a - mid_v * sin_a;
            let center_y = mid_u * sin_a + mid_v * cos_a;
            best_box = RotatedBox {
                center_x,
                center_y,
                width,
                height,
                angle_rad: angle,
            };
        }
    }

    best_box
}

/// Extracts and straightens the region described by `rbox` using bilinear interpolation.
fn extract_rotated_box(src: &RgbImage, rbox: &RotatedBox, fill: Rgb<u8>) -> RgbImage {
    let out_w = (rbox.width.round() as u32).max(1);
    let out_h = (rbox.height.round() as u32).max(1);
    let (src_w, src_h) = src.dimensions();

    let cos_a = rbox.angle_rad.cos();
    let sin_a = rbox.angle_rad.sin();
    let half_w = out_w as f64 * 0.5;
    let half_h = out_h as f64 * 0.5;

    let mut dst = RgbImage::from_pixel(out_w, out_h, fill);

    for oy in 0..out_h {
        let v = oy as f64 - half_h;
        for ox in 0..out_w {
            let u = ox as f64 - half_w;
            let sx = rbox.center_x + u * cos_a - v * sin_a;
            let sy = rbox.center_y + u * sin_a + v * cos_a;

            if sx < 0.0 || sy < 0.0 || sx >= (src_w - 1) as f64 || sy >= (src_h - 1) as f64 {
                continue;
            }

            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let fx = sx - x0 as f64;
            let fy = sy - y0 as f64;

            let p00 = src.get_pixel(x0, y0);
            let p10 = src.get_pixel(x0 + 1, y0);
            let p01 = src.get_pixel(x0, y0 + 1);
            let p11 = src.get_pixel(x0 + 1, y0 + 1);

            let mut rgb = [0u8; 3];
            for c in 0..3 {
                let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
                let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
                let val = top * (1.0 - fy) + bot * fy;
                rgb[c] = val.round().clamp(0.0, 255.0) as u8;
            }
            dst.put_pixel(ox, oy, Rgb(rgb));
        }
    }

    dst
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders a synthetic rounded-corner ID card rotated by `angle_deg` on a white scanner bed.
    #[allow(clippy::too_many_arguments)]
    fn synthetic_bed_with_rounded_card(
        bed_w: u32,
        bed_h: u32,
        cx: f64,
        cy: f64,
        card_w: f64,
        card_h: f64,
        corner_r: f64,
        angle_deg: f64,
    ) -> DynamicImage {
        let mut img = RgbImage::from_pixel(bed_w, bed_h, Rgb([248, 248, 248]));
        let rad = angle_deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let hw = card_w * 0.5;
        let hh = card_h * 0.5;

        for y in 0..bed_h {
            for x in 0..bed_w {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let u = dx * cos_a + dy * sin_a;
                let v = -dx * sin_a + dy * cos_a;

                // Signed distance to a rounded rectangle.
                let qx = u.abs() - (hw - corner_r);
                let qy = v.abs() - (hh - corner_r);
                let outside = qx.max(0.0).hypot(qy.max(0.0));
                let inside = qx.max(qy).min(0.0);
                let sdf = outside + inside - corner_r;
                if sdf <= 0.0 {
                    img.put_pixel(x, y, Rgb([40, 110, 190]));
                } else if sdf <= 12.0 {
                    // Simulate a ~2 mm soft scanner shadow halo around the card edges.
                    let t = sdf / 12.0;
                    let shade = (212.0 + t * 36.0).round() as u8;
                    img.put_pixel(x, y, Rgb([shade, shade, shade]));
                }
            }
        }
        DynamicImage::ImageRgb8(img)
    }

    #[test]
    fn crops_and_straightens_tilted_rounded_id_anywhere_on_bed() {
        // 150 DPI => ~5.9 px/mm. Bed ~120x160mm (708x944), card ~85x54mm (502x319) tilted 12 deg + 2mm shadow.
        let bed = synthetic_bed_with_rounded_card(708, 944, 420.0, 620.0, 502.0, 319.0, 22.0, 12.0);
        let outcome = detect_and_crop(&bed, 150, false);
        match outcome {
            DetectionOutcome::Cropped(items) => {
                assert_eq!(items.len(), 1);
                let cropped = &items[0];
                assert!(
                    (cropped.width() as i32 - 502).abs() <= 6,
                    "expected ~502, got width={}",
                    cropped.width()
                );
                assert!(
                    (cropped.height() as i32 - 319).abs() <= 6,
                    "expected ~319, got height={}",
                    cropped.height()
                );
            }
            DetectionOutcome::FallbackOriginal => panic!("Expected card to be detected and cropped"),
        }
    }

    #[test]
    fn splits_multiple_photos_on_bed() {
        let mut bed = RgbImage::from_pixel(800, 1000, Rgb([250, 250, 250]));
        for y in 100..360 {
            for x in 100..420 {
                bed.put_pixel(x, y, Rgb([180, 70, 50]));
            }
        }
        for y in 520..820 {
            for x in 320..680 {
                bed.put_pixel(x, y, Rgb([50, 140, 80]));
            }
        }
        let outcome = detect_and_crop(&DynamicImage::ImageRgb8(bed), 150, true);
        match outcome {
            DetectionOutcome::Cropped(items) => assert_eq!(items.len(), 2),
            DetectionOutcome::FallbackOriginal => panic!("Expected 2 photos to be detected"),
        }
    }

    #[test]
    fn falls_back_safely_on_blank_white_bed() {
        let blank = DynamicImage::ImageRgb8(RgbImage::from_pixel(600, 800, Rgb([250, 250, 250])));
        assert!(matches!(
            detect_and_crop(&blank, 150, false),
            DetectionOutcome::FallbackOriginal
        ));
    }

    #[test]
    fn composes_front_and_back_id_on_single_page() {
        let front = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 190, Rgb([30, 80, 160])));
        let back = DynamicImage::ImageRgb8(RgbImage::from_pixel(190, 300, Rgb([160, 80, 30])));
        let page = compose_id_front_and_back(&front, &back, 150, 0.0, 3.18);
        assert_eq!(page.width(), 300);
        assert!(page.height() > 380);
        // Very top-left corner pixel should be pure white due to rounded corner mask.
        let rgb = page.to_rgb8();
        assert_eq!(*rgb.get_pixel(0, 0), Rgb([255, 255, 255]));
    }

    #[test]
    fn rounds_corners_with_transparency_for_png() {
        let card = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 190, Rgb([30, 80, 160])));
        let rounded = apply_rounded_corners(&card, 3.18, 150, true);
        let rgba = rounded.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0)[3], 0);
        assert_eq!(rgba.get_pixel(150, 95)[3], 255);
    }
}
