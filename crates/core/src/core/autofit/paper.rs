//! 底稿几何检测与内置元数据。
//!
//! 只处理轴对齐的正扫图/截图：纯色、横线、方格。结构化模板与照片
//! 只给出低置信度结果，不尝试推断槽位。

use std::collections::HashMap;
use std::path::Path;

use image::RgbImage;
use serde::Deserialize;

use crate::core::autofit::{
    AutoFitError, PaperKind, PaperProfile, ProfileSource, RectPx,
};

const DETECT_MAX_WIDTH: u32 = 1600;
const DARK_MARGIN: f32 = 22.0;
const LINE_FRACTION: f32 = 0.35;
const MIN_BAND_THICKNESS: usize = 1;
const MAX_BAND_THICKNESS: usize = 8;
const MIN_PITCH_PX: f32 = 10.0;

/// 检测一张已解码的底稿。
pub fn detect_paper_image(img: &RgbImage) -> Result<PaperProfile, AutoFitError> {
    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return Err(AutoFitError::PaperSize);
    }

    let (gray, scale) = downscale_gray(img);
    let dw = gray.width() as usize;
    let dh = gray.height() as usize;
    if dw < 16 || dh < 16 {
        return Err(AutoFitError::PaperSize);
    }

    let threshold = adaptive_dark_threshold(&gray);
    let row_frac = row_dark_fraction(&gray, threshold);
    let col_frac = col_dark_fraction(&gray, threshold);
    let (h_centers, v_centers, mut h_pitch, v_pitch) = {
        let mut chosen = None;
        for frac in [LINE_FRACTION, 0.20, 0.10] {
            let h = band_centers(&bands(&row_frac, frac));
            let v = band_centers(&bands(&col_frac, frac));
            let hp = regular_pitch(&h);
            let vp = regular_pitch(&v);
            if hp.is_some() || vp.is_some() {
                chosen = Some((h, v, hp, vp));
                break;
            }
        }
        chosen.unwrap_or_else(|| (Vec::new(), Vec::new(), None, None))
    };

    let size = infer_paper_size(src_w, src_h);
    let (paper_w_mm, paper_h_mm, dpi) = match size {
        Some((w, h)) => {
            let dpi = src_w as f32 / (w / 25.4);
            (Some(w), Some(h), Some(dpi))
        }
        None => (None, None, None),
    };

    let vertical_grid = v_pitch.is_some() && v_centers.len() >= 4;
    let mut inferred_h = false;
    let kind = if vertical_grid && h_centers.len() >= 3 {
        if h_pitch.is_none() {
            h_pitch = infer_pitch_from_span(&h_centers, v_pitch.unwrap().0);
            inferred_h = h_pitch.is_some();
        }
        PaperKind::Grid
    } else if h_pitch.is_some() {
        PaperKind::Ruled
    } else if vertical_grid {
        PaperKind::Structured
    } else {
        classify_unstructured(&gray, threshold)
    };

    let content = match kind {
        PaperKind::Grid => content_from_bands(&v_centers, &h_centers, dw, dh),
        PaperKind::Ruled => content_ruled(&h_centers, h_pitch, dw, dh),
        _ => PaperProfile::fallback_content(dw as u32, dh as u32),
    };
    let content = RectPx {
        x: content.x * scale,
        y: content.y * scale,
        w: content.w * scale,
        h: content.h * scale,
    };

    let confidence = match kind {
        PaperKind::Grid => {
            let count = h_centers.len().min(v_centers.len());
            0.60 + 0.10 * (count >= 5) as u8 as f32
                + 0.15 * paper_w_mm.is_some() as u8 as f32
                + 0.05 * (h_pitch.zip(v_pitch).map(|(a, b)| (a.0 - b.0).abs() < 2.0).unwrap_or(false)) as u8 as f32
                + 0.05 * (count >= 4) as u8 as f32
                - 0.05 * inferred_h as u8 as f32
        }
        PaperKind::Ruled => {
            0.55 + 0.15 * (h_centers.len() >= 4) as u8 as f32
                + 0.15 * paper_w_mm.is_some() as u8 as f32
                + 0.10 * h_pitch.map(|p| p.1 <= 0.04).unwrap_or(false) as u8 as f32
        }
        PaperKind::Blank => {
            0.50 + 0.15 * paper_w_mm.is_some() as u8 as f32
                + 0.05 * (luma_std(&gray) < 8.0) as u8 as f32
        }
        PaperKind::Structured => 0.25,
        PaperKind::Unknown => 0.20,
    }
    .clamp(0.0, 0.95);

    Ok(PaperProfile {
        kind,
        width_px: src_w,
        height_px: src_h,
        content,
        line_pitch: h_pitch.map(|p| p.0 * scale),
        first_line_y: h_centers.first().map(|c| c * scale),
        grid_pitch_x: v_pitch.map(|p| p.0 * scale),
        grid_pitch_y: h_pitch.map(|p| p.0 * scale),
        grid_origin_x: v_centers.first().map(|c| c * scale),
        grid_origin_y: h_centers.first().map(|c| c * scale),
        paper_width_mm: paper_w_mm,
        paper_height_mm: paper_h_mm,
        dpi,
        confidence,
        source: ProfileSource::Detected,
    })
}

/// 从文件检测底稿。
pub fn detect_paper_path(path: &Path) -> Result<PaperProfile, AutoFitError> {
    let img = image::open(path)
        .map_err(|e| AutoFitError::PaperIo(e.to_string()))?
        .to_rgb8();
    detect_paper_image(&img)
}

/// 从字节检测底稿（WASM / 未落盘上传场景）。
pub fn detect_paper_bytes(bytes: &[u8]) -> Result<PaperProfile, AutoFitError> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| AutoFitError::PaperParse(e.to_string()))?
        .to_rgb8();
    detect_paper_image(&img)
}

/// 解析内置元数据 JSON。
pub fn parse_paper_profiles(json: &[u8]) -> Result<HashMap<String, PaperProfile>, AutoFitError> {
    #[derive(Deserialize)]
    struct Manifest {
        #[serde(default)]
        #[allow(dead_code)]
        version: u32,
        profiles: HashMap<String, PaperProfile>,
    }
    let manifest: Manifest =
        serde_json::from_slice(json).map_err(|e| AutoFitError::Metadata(e.to_string()))?;
    Ok(manifest.profiles)
}

/// 读取内置元数据文件。
pub fn load_paper_profiles(path: &Path) -> Result<HashMap<String, PaperProfile>, AutoFitError> {
    let bytes = std::fs::read(path).map_err(|e| AutoFitError::PaperIo(e.to_string()))?;
    parse_paper_profiles(&bytes)
}

/// 为底稿查找离线元数据；尺寸与当前图片不一致时视为失效。
pub fn find_paper_profile(background_path: &Path) -> Option<PaperProfile> {
    let (width, height) = image::image_dimensions(background_path).ok()?;
    let mut current = background_path.parent();
    for _ in 0..3 {
        let Some(dir) = current else { break };
        let manifest = dir.join("paper_profiles.json");
        if manifest.is_file() {
            let profiles = load_paper_profiles(&manifest).ok()?;
            let key = background_path
                .strip_prefix(dir)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"));
            let file_name = background_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            let profile = key
                .and_then(|k| profiles.get(&k).cloned())
                .or_else(|| file_name.and_then(|k| profiles.get(&k).cloned()))?;
            if profile.width_px == width && profile.height_px == height {
                return Some(profile);
            }
            return None;
        }
        current = dir.parent();
    }
    None
}

fn downscale_gray(img: &RgbImage) -> (image::GrayImage, f32) {
    let (w, h) = img.dimensions();
    let gray = to_gray(img);
    if w <= DETECT_MAX_WIDTH {
        return (gray, 1.0);
    }
    let scale = w as f32 / DETECT_MAX_WIDTH as f32;
    let dh = ((h as f32 / scale).round() as u32).max(1);
    let resized = image::imageops::resize(
        &gray,
        DETECT_MAX_WIDTH,
        dh,
        image::imageops::FilterType::Triangle,
    );
    (resized, scale)
}

fn to_gray(img: &RgbImage) -> image::GrayImage {
    let (w, h) = img.dimensions();
    let mut out = image::GrayImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels() {
        let luma = (px[0] as u32 * 299 + px[1] as u32 * 587 + px[2] as u32 * 114) / 1000;
        out.put_pixel(x, y, image::Luma([luma as u8]));
    }
    out
}

fn adaptive_dark_threshold(gray: &image::GrayImage) -> f32 {
    let mean = gray.as_raw().iter().map(|&v| v as f32).sum::<f32>() / gray.as_raw().len().max(1) as f32;
    (mean - DARK_MARGIN).clamp(60.0, 235.0)
}

fn luma_std(gray: &image::GrayImage) -> f32 {
    let n = gray.as_raw().len().max(1) as f32;
    let mean = gray.as_raw().iter().map(|&v| v as f32).sum::<f32>() / n;
    let var = gray
        .as_raw()
        .iter()
        .map(|&v| {
            let d = v as f32 - mean;
            d * d
        })
        .sum::<f32>()
        / n;
    var.sqrt()
}

fn row_dark_fraction(gray: &image::GrayImage, threshold: f32) -> Vec<f32> {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut out = vec![0.0; h];
    for (y, slot) in out.iter_mut().enumerate() {
        let row = &gray.as_raw()[y * w..(y + 1) * w];
        let dark = row.iter().filter(|&&v| v as f32 <= threshold).count();
        *slot = dark as f32 / w.max(1) as f32;
    }
    out
}

fn col_dark_fraction(gray: &image::GrayImage, threshold: f32) -> Vec<f32> {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    let mut out = vec![0.0; w];
    for (x, slot) in out.iter_mut().enumerate() {
        let mut dark = 0usize;
        for y in 0..h {
            if gray.as_raw()[y * w + x] as f32 <= threshold {
                dark += 1;
            }
        }
        *slot = dark as f32 / h.max(1) as f32;
    }
    out
}

fn bands(values: &[f32], min_fraction: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &v) in values.iter().enumerate() {
        if v >= min_fraction {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            out.push((s, i));
        }
    }
    if let Some(s) = start {
        out.push((s, values.len()));
    }
    out.into_iter()
        .filter(|&(s, e)| {
            let t = e - s;
            (MIN_BAND_THICKNESS..=MAX_BAND_THICKNESS).contains(&t)
        })
        .collect()
}

fn band_centers(bands: &[(usize, usize)]) -> Vec<f32> {
    bands
        .iter()
        .map(|&(s, e)| (s + e - 1) as f32 / 2.0)
        .collect()
}

/// 返回（中位间距, 变异系数）；不足 3 条线或不规律时 None。
fn regular_pitch(centers: &[f32]) -> Option<(f32, f32)> {
    if centers.len() < 3 {
        return None;
    }
    let mut diffs: Vec<f32> = centers
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|&d| d >= MIN_PITCH_PX)
        .collect();
    if diffs.len() < 2 {
        return None;
    }
    diffs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = diffs.len() / 2;
    let median = if diffs.len().is_multiple_of(2) {
        (diffs[mid - 1] + diffs[mid]) / 2.0
    } else {
        diffs[mid]
    };
    let mean = diffs.iter().sum::<f32>() / diffs.len() as f32;
    let var = diffs.iter().map(|d| (d - mean) * (d - mean)).sum::<f32>() / diffs.len() as f32;
    let cv = var.sqrt() / mean.max(1.0);
    if cv <= 0.08 {
        Some((median, cv))
    } else {
        None
    }
}

/// 一个轴规则、另一个轴线带不规则时，用跨度与规则轴 pitch 反推缺失 axis 的 pitch。
fn infer_pitch_from_span(centers: &[f32], hint: f32) -> Option<(f32, f32)> {
    if centers.len() < 2 || hint < MIN_PITCH_PX {
        return None;
    }
    let span = centers.last()? - centers.first()?;
    if span <= 0.0 {
        return None;
    }
    let cells = (span / hint).round().max(1.0);
    let pitch = span / cells;
    if pitch >= MIN_PITCH_PX {
        Some((pitch, 0.5))
    } else {
        None
    }
}

fn classify_unstructured(gray: &image::GrayImage, threshold: f32) -> PaperKind {
    let dark = gray
        .as_raw()
        .iter()
        .filter(|&&v| v as f32 <= threshold)
        .count() as f32
        / gray.as_raw().len().max(1) as f32;
    if dark < 0.08 && luma_std(gray) < 18.0 {
        PaperKind::Blank
    } else {
        PaperKind::Structured
    }
}

fn content_from_bands(v: &[f32], h: &[f32], w: usize, hgt: usize) -> RectPx {
    let (Some(&left), Some(&right)) = (v.first(), v.last()) else {
        return PaperProfile::fallback_content(w as u32, hgt as u32);
    };
    let (Some(&top), Some(&bottom)) = (h.first(), h.last()) else {
        return PaperProfile::fallback_content(w as u32, hgt as u32);
    };
    RectPx {
        x: left.max(0.0),
        y: top.max(0.0),
        w: (right - left).max(1.0),
        h: (bottom - top).max(1.0),
    }
}

fn content_ruled(h: &[f32], pitch: Option<(f32, f32)>, w: usize, hgt: usize) -> RectPx {
    let (Some(&first), Some(&last)) = (h.first(), h.last()) else {
        return PaperProfile::fallback_content(w as u32, hgt as u32);
    };
    let p = pitch.map(|p| p.0).unwrap_or(40.0);
    let top = (first - p * 0.6).max(0.0);
    let bottom = (last + p).min(hgt as f32);
    let inset = w as f32 * 0.05;
    RectPx {
        x: inset,
        y: top,
        w: (w as f32 - inset * 2.0).max(1.0),
        h: (bottom - top).max(1.0),
    }
}

fn infer_paper_size(w: u32, h: u32) -> Option<(f32, f32)> {
    const SIZES: &[(f32, f32)] = &[
        (210.0, 297.0),
        (297.0, 420.0),
        (148.0, 210.0),
        (176.0, 250.0),
        (185.0, 260.0),
        (195.0, 270.0),
        (215.9, 279.4),
    ];
    let ratio = w as f32 / h.max(1) as f32;
    for &(pw, ph) in SIZES {
        for &(a, b) in &[(pw, ph), (ph, pw)] {
            let target = a / b;
            if ((ratio - target) / target).abs() <= 0.015 {
                return Some((a, b));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn paper(w: u32, h: u32) -> RgbImage {
        RgbImage::from_pixel(w, h, Rgb([255, 255, 255]))
    }

    fn h_line(img: &mut RgbImage, y: u32) {
        for x in 0..img.width() {
            for dy in 0..2 {
                img.put_pixel(x, (y + dy).min(img.height() - 1), Rgb([180, 180, 180]));
            }
        }
    }

    fn v_line(img: &mut RgbImage, x: u32) {
        for y in 0..img.height() {
            for dx in 0..2 {
                img.put_pixel((x + dx).min(img.width() - 1), y, Rgb([180, 180, 180]));
            }
        }
    }

    #[test]
    fn detects_ruled_paper() {
        let mut img = paper(1000, 1400);
        for y in (100..=1300).step_by(100) {
            h_line(&mut img, y);
        }
        let p = detect_paper_image(&img).unwrap();
        assert_eq!(p.kind, PaperKind::Ruled);
        let pitch = p.line_pitch.unwrap();
        assert!((pitch - 100.0).abs() < 3.0, "pitch={pitch}");
        assert!(p.confidence >= 0.55, "confidence={}", p.confidence);
    }

    #[test]
    fn detects_grid_paper() {
        let mut img = paper(800, 800);
        for v in (40..=760).step_by(80) {
            v_line(&mut img, v);
            h_line(&mut img, v);
        }
        let p = detect_paper_image(&img).unwrap();
        assert_eq!(p.kind, PaperKind::Grid);
        assert!((p.grid_pitch_x.unwrap() - 80.0).abs() < 3.0);
        assert!((p.grid_pitch_y.unwrap() - 80.0).abs() < 3.0);
    }

    #[test]
    fn detects_blank_a4_and_dpi() {
        let p = detect_paper_image(&paper(1240, 1754)).unwrap();
        assert_eq!(p.kind, PaperKind::Blank);
        assert!((p.paper_width_mm.unwrap() - 210.0).abs() < 1.0);
        assert!((p.paper_height_mm.unwrap() - 297.0).abs() < 1.0);
        let dpi = p.dpi.unwrap();
        assert!((dpi - 150.0).abs() < 2.0, "dpi={dpi}");
    }

    #[test]
    fn offline_profile_requires_matching_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let bg = dir.path().join("bg.png");
        paper(200, 200).save(&bg).unwrap();

        let mut profile = detect_paper_image(&paper(200, 200)).unwrap();
        profile.source = ProfileSource::Offline;
        let manifest = serde_json::json!({
            "version": 1,
            "profiles": { "bg.png": profile }
        });
        std::fs::write(
            dir.path().join("paper_profiles.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(find_paper_profile(&bg).is_some());

        let mut wrong = find_paper_profile(&bg).unwrap();
        wrong.width_px = 100;
        let manifest = serde_json::json!({
            "version": 1,
            "profiles": { "bg.png": wrong }
        });
        std::fs::write(
            dir.path().join("paper_profiles.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(find_paper_profile(&bg).is_none());
    }
}
