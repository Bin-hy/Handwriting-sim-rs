//! 字体与底稿的一次性标定，以及把标定结果物理解算成现有像素参数。
//!
//! 分工：
//! - `font_profile`：字体探测，得到与字号无关的墨迹度量；
//! - `paper`：底稿几何检测与内置元数据；
//! - `solver`：纸张几何 + 字体度量 → `LayoutSolution`。

pub mod font_profile;
pub mod paper;
pub mod solver;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::core::font::FontFace;

/// 字体探测字号（像素）。
pub const PROBE_PX: f32 = 192.0;

/// 自动适配错误。
#[derive(Debug, thiserror::Error)]
pub enum AutoFitError {
    #[error("读取字体失败：{0}")]
    FontIo(String),
    #[error("解析字体失败：{0}")]
    FontParse(String),
    #[error("读取底稿失败：{0}")]
    PaperIo(String),
    #[error("解析底稿失败：{0}")]
    PaperParse(String),
    #[error("底稿尺寸无效")]
    PaperSize,
    #[error("资源元数据格式错误：{0}")]
    Metadata(String),
}

/// 字体墨迹度量；所有比例均相对探测字号（名义 em 像素）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FontProfile {
    pub ink_height: f32,
    pub ink_width: f32,
    pub advance: f32,
    pub left_bearing: f32,
    pub right_bearing: f32,
    pub ink_ascent: f32,
    pub descender: f32,
    pub ascent: f32,
    pub density: f32,
    pub slant: f32,
    pub cjk_coverage: f32,
    pub sampled: usize,
}

impl Default for FontProfile {
    fn default() -> Self {
        Self {
            ink_height: 0.9,
            ink_width: 0.9,
            advance: 1.0,
            left_bearing: 0.05,
            right_bearing: 0.05,
            ink_ascent: 0.8,
            descender: 0.05,
            ascent: 0.88,
            density: 0.25,
            slant: 0.0,
            cjk_coverage: 0.0,
            sampled: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PaperKind {
    Blank,
    Ruled,
    Grid,
    Structured,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProfileSource {
    Offline,
    Detected,
    User,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct RectPx {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PaperProfile {
    pub kind: PaperKind,
    pub width_px: u32,
    pub height_px: u32,
    pub content: RectPx,
    pub line_pitch: Option<f32>,
    pub first_line_y: Option<f32>,
    pub grid_pitch_x: Option<f32>,
    pub grid_pitch_y: Option<f32>,
    pub grid_origin_x: Option<f32>,
    pub grid_origin_y: Option<f32>,
    pub paper_width_mm: Option<f32>,
    pub paper_height_mm: Option<f32>,
    pub dpi: Option<f32>,
    pub confidence: f32,
    pub source: ProfileSource,
}

impl PaperProfile {
    /// 页面像素尺寸对应的内容框（兜底：整页 5% 内缩）。
    pub fn fallback_content(width_px: u32, height_px: u32) -> RectPx {
        let inset_x = width_px as f32 * 0.05;
        let inset_y = height_px as f32 * 0.05;
        RectPx {
            x: inset_x,
            y: inset_y,
            w: (width_px as f32 - inset_x * 2.0).max(1.0),
            h: (height_px as f32 - inset_y * 2.0).max(1.0),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoFitOptions {
    /// 文本含西文/数字/半角符号。
    pub text_has_mixed_width: bool,
    pub miswrite_rate: f32,
    pub probe_px: f32,
}

impl AutoFitOptions {
    pub fn probe_px(&self) -> f32 {
        if self.probe_px > 0.0 {
            self.probe_px
        } else {
            PROBE_PX
        }
    }
}

#[derive(Debug, Clone)]
pub struct AutoFitRequest<'a> {
    pub font: &'a FontProfile,
    pub paper: &'a PaperProfile,
    pub options: AutoFitOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSolution {
    pub font_size: f32,
    pub word_spacing: f32,
    pub line_spacing: f32,
    pub left_margin: f32,
    pub right_margin: f32,
    pub top_margin: f32,
    pub bottom_margin: f32,
    pub word_spacing_sigma: f32,
    pub line_spacing_sigma: f32,
    pub font_size_sigma: f32,
    pub perturb_x_sigma: f32,
    pub perturb_y_sigma: f32,
    pub perturb_theta_sigma: f32,
    pub paper_width_mm: Option<f32>,
    pub paper_height_mm: Option<f32>,
    pub strict_grid: bool,
    pub confidence: f32,
    pub notes: Vec<String>,
}

#[derive(Hash, PartialEq, Eq)]
struct FontCacheKey {
    path: String,
    len: u64,
    modified_nanos: u128,
}

const FONT_CACHE_LIMIT: usize = 8;

fn font_cache() -> &'static Mutex<HashMap<FontCacheKey, FontProfile>> {
    static CACHE: OnceLock<Mutex<HashMap<FontCacheKey, FontProfile>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(path: &Path) -> Option<FontCacheKey> {
    let meta = std::fs::metadata(path).ok()?;
    let modified_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some(FontCacheKey {
        path: path.to_string_lossy().into_owned(),
        len: meta.len(),
        modified_nanos,
    })
}

/// 从字体字节标定（Web/WASM 入口，不依赖文件系统）。
pub fn calibrate_font_bytes(bytes: Vec<u8>) -> Result<FontProfile, AutoFitError> {
    let face = FontFace::from_bytes(bytes, PROBE_PX).map_err(AutoFitError::FontParse)?;
    Ok(font_profile::measure_font(&face, PROBE_PX))
}

/// 从字体文件标定；结果按「路径 + 长度 + 修改时间」缓存。
pub fn calibrate_font_path(path: &Path) -> Result<FontProfile, AutoFitError> {
    let key = cache_key(path);
    if let Some(key) = &key {
        if let Ok(cache) = font_cache().lock() {
            if let Some(profile) = cache.get(key) {
                return Ok(profile.clone());
            }
        }
    }

    let bytes = std::fs::read(path).map_err(|e| AutoFitError::FontIo(e.to_string()))?;
    let profile = calibrate_font_bytes(bytes)?;

    if let Some(key) = key {
        if let Ok(mut cache) = font_cache().lock() {
            if cache.len() >= FONT_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(key, profile.clone());
        }
    }
    Ok(profile)
}

/// 一次标定 + 解算的完整输出。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AutoFitOutput {
    pub font: FontProfile,
    pub paper: PaperProfile,
    pub solution: LayoutSolution,
}

/// 字节入口：WASM / 未落盘上传场景一次完成字体与底稿标定、解算。
pub fn auto_fit_bytes(
    font_bytes: &[u8],
    background_bytes: &[u8],
    options: AutoFitOptions,
) -> Result<AutoFitOutput, AutoFitError> {
    let font = calibrate_font_bytes(font_bytes.to_vec())?;
    let paper = paper::detect_paper_bytes(background_bytes)?;
    let solution = solver::solve_layout(&AutoFitRequest {
        font: &font,
        paper: &paper,
        options,
    });
    Ok(AutoFitOutput {
        font,
        paper,
        solution,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn system_font() -> Option<std::path::PathBuf> {
        const CANDIDATES: &[&str] = &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
            r"/System/Library/Fonts/PingFang.ttc",
            r"/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        CANDIDATES
            .iter()
            .map(std::path::PathBuf::from)
            .find(|p| p.is_file())
    }

    #[test]
    fn auto_fit_bytes_works_on_synthetic_ruled_paper() {
        let Some(font_path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let mut img = RgbImage::from_pixel(1000, 1400, Rgb([255, 255, 255]));
        for y in (100..=1300).step_by(120) {
            for x in 0..1000 {
                for dy in 0..2 {
                    img.put_pixel(x, (y + dy).min(1399), Rgb([180, 180, 180]));
                }
            }
        }
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let font_bytes = std::fs::read(font_path).unwrap();

        let out = auto_fit_bytes(&font_bytes, &png, AutoFitOptions::default()).unwrap();
        assert_eq!(out.paper.kind, PaperKind::Ruled);
        let pitch = out.paper.line_pitch.unwrap();
        assert!((out.solution.line_spacing + out.solution.font_size - pitch).abs() < 0.5);
    }
}
