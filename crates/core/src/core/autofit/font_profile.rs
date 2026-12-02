//! 字体探测：用现有光栅化器测量与字号无关的墨迹度量。

use crate::core::autofit::FontProfile;
use crate::core::font::FontFace;

const CJK_SAMPLES: &[char] = &['国', '永', '字', '一', '十', '口', '田', '人', '中', '大', '小'];
const LATIN_SAMPLES: &[char] = &['A', 'B', 'C', 'a', 'b', 'c', '0', '1', '2', '3'];
const PUNCT_SAMPLES: &[char] = &['，', '。', '、', '；', '：'];

#[derive(Debug, Clone)]
struct CharMeasure {
    ink_h: f32,
    ink_w: f32,
    advance: f32,
    left_bearing: f32,
    right_bearing: f32,
    ink_ascent: f32,
    descender: f32,
    density: f32,
    slant: f32,
    ink_px: usize,
}

/// 测量字体；结果与字号无关（比例均除以探测字号）。
pub fn measure_font(font: &FontFace, probe_px: f32) -> FontProfile {
    let probe = probe_px.max(32.0);
    let side = (probe * 3.0).ceil() as usize;
    let baseline = probe * 2.0;
    let origin_x = probe;

    let cjk: Vec<CharMeasure> = CJK_SAMPLES
        .iter()
        .filter(|ch| font.has_glyph(**ch))
        .filter_map(|ch| measure_char(font, *ch, probe, side, baseline, origin_x))
        .collect();
    let latin: Vec<CharMeasure> = LATIN_SAMPLES
        .iter()
        .filter(|ch| font.has_glyph(**ch))
        .filter_map(|ch| measure_char(font, *ch, probe, side, baseline, origin_x))
        .collect();
    let punct: Vec<CharMeasure> = PUNCT_SAMPLES
        .iter()
        .filter(|ch| font.has_glyph(**ch))
        .filter_map(|ch| measure_char(font, *ch, probe, side, baseline, origin_x))
        .collect();

    let coverage = cjk.len() as f32 / CJK_SAMPLES.len() as f32;
    let body: Vec<&CharMeasure> = if cjk.len() >= 3 {
        cjk.iter().collect()
    } else {
        latin.iter().chain(punct.iter()).collect()
    };
    if body.is_empty() {
        return FontProfile {
            ascent: font.ascent(probe) / probe,
            cjk_coverage: coverage,
            ..FontProfile::default()
        };
    }

    let slanted = body
        .iter()
        .max_by_key(|m| m.ink_px)
        .map(|m| m.slant)
        .unwrap_or(0.0);

    FontProfile {
        ink_height: median(body.iter().map(|m| m.ink_h).collect()).unwrap_or(0.9),
        ink_width: median(body.iter().map(|m| m.ink_w).collect()).unwrap_or(0.9),
        advance: median(body.iter().map(|m| m.advance).collect()).unwrap_or(1.0),
        left_bearing: median(body.iter().map(|m| m.left_bearing).collect()).unwrap_or(0.0),
        right_bearing: median(body.iter().map(|m| m.right_bearing).collect()).unwrap_or(0.0),
        ink_ascent: median(body.iter().map(|m| m.ink_ascent).collect()).unwrap_or(0.8),
        descender: body
            .iter()
            .map(|m| m.descender)
            .fold(0.0_f32, f32::max),
        ascent: font.ascent(probe) / probe,
        density: median(body.iter().map(|m| m.density).collect()).unwrap_or(0.25),
        slant: slanted.clamp(-0.5, 0.5),
        cjk_coverage: coverage,
        sampled: cjk.len() + latin.len() + punct.len(),
    }
}

fn measure_char(
    font: &FontFace,
    ch: char,
    probe: f32,
    side: usize,
    baseline: f32,
    origin_x: f32,
) -> Option<CharMeasure> {
    let mut mask = vec![false; side * side];
    font.rasterize(
        ch,
        probe,
        origin_x.round(),
        baseline,
        &mut mask,
        side,
        side,
    );

    let mut min_x = usize::MAX;
    let mut max_x = 0usize;
    let mut min_y = usize::MAX;
    let mut max_y = 0usize;
    let mut ink_px = 0usize;
    let mut row_sum = vec![0u32; side];
    let mut row_weight = vec![0u64; side];
    for y in 0..side {
        let row = &mask[y * side..(y + 1) * side];
        for (x, &hit) in row.iter().enumerate() {
            if !hit {
                continue;
            }
            ink_px += 1;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            row_sum[y] += 1;
            row_weight[y] += x as u64;
        }
    }
    if ink_px == 0 || min_x == usize::MAX {
        return None;
    }

    let ink_w = (max_x + 1 - min_x) as f32;
    let ink_h = (max_y + 1 - min_y) as f32;
    let advance = font.glyph_width(ch, probe);
    let left_bearing = (min_x as f32 - origin_x).max(0.0);
    let right_bearing = (origin_x + advance - (max_x + 1) as f32).max(0.0);
    let density = ink_px as f32 / (ink_w * ink_h).max(1.0);

    Some(CharMeasure {
        ink_h: ink_h / probe,
        ink_w: ink_w / probe,
        advance: advance / probe,
        left_bearing: left_bearing / probe,
        right_bearing: right_bearing / probe,
        ink_ascent: (baseline - min_y as f32) / probe,
        descender: ((max_y + 1) as f32 - baseline).max(0.0) / probe,
        density,
        slant: row_slant(&row_sum, &row_weight),
        ink_px,
    })
}

/// 逐行墨迹质心对 y 的回归斜率，用作倾斜估计。
fn row_slant(row_sum: &[u32], row_weight: &[u64]) -> f32 {
    let mut n = 0.0_f64;
    let mut sum_y = 0.0_f64;
    let mut sum_x = 0.0_f64;
    let mut sum_yy = 0.0_f64;
    let mut sum_yx = 0.0_f64;
    for (y, (&count, &weight)) in row_sum.iter().zip(row_weight.iter()).enumerate() {
        if count == 0 {
            continue;
        }
        let x = weight as f64 / count as f64;
        let y = y as f64;
        n += 1.0;
        sum_y += y;
        sum_x += x;
        sum_yy += y * y;
        sum_yx += y * x;
    }
    if n < 4.0 {
        return 0.0;
    }
    let var = sum_yy - sum_y * sum_y / n;
    if var.abs() < 1.0 {
        return 0.0;
    }
    let cov = sum_yx - sum_y * sum_x / n;
    (cov / var) as f32
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = values.len() / 2;
    if values.len().is_multiple_of(2) {
        Some((values[mid - 1] + values[mid]) / 2.0)
    } else {
        Some(values[mid])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::autofit::PROBE_PX;
    use std::path::PathBuf;

    fn system_font() -> Option<PathBuf> {
        const CANDIDATES: &[&str] = &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
            r"/System/Library/Fonts/PingFang.ttc",
            r"/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        CANDIDATES
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }

    #[test]
    fn measures_cjk_font_with_reasonable_ratios() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, PROBE_PX).unwrap();
        let p = measure_font(&font, PROBE_PX);
        assert!(p.ink_height > 0.4 && p.ink_height < 1.2, "ink_height={}", p.ink_height);
        assert!(p.advance > 0.5 && p.advance < 1.6, "advance={}", p.advance);
        assert!(p.cjk_coverage >= 0.5, "coverage={}", p.cjk_coverage);
        assert!(p.sampled > 0);
    }

    #[test]
    fn invalid_font_bytes_return_error() {
        assert!(FontFace::from_bytes(vec![0, 1, 2, 3], PROBE_PX).is_err());
    }
}
