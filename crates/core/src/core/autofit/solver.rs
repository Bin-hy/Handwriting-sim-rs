//! 把纸张几何与字体墨迹解算成现有像素参数。

use crate::core::autofit::{
    AutoFitRequest, FontProfile, LayoutSolution, PaperKind, PaperProfile,
};

pub fn solve_layout(req: &AutoFitRequest<'_>) -> LayoutSolution {
    let font = req.font;
    let paper = req.paper;
    let options = &req.options;

    let ink_h = font.ink_height.clamp(0.4, 1.2);
    let advance = font.advance.clamp(0.5, 1.5);
    let ascent = font.ascent.clamp(0.5, 1.5);
    let ink_ascent = font.ink_ascent.clamp(0.3, 1.3);

    let mut notes = Vec::new();
    if paper.confidence < 0.55 {
        notes.push("自动检测置信度较低，请手动微调".to_string());
    }
    if matches!(paper.kind, PaperKind::Structured | PaperKind::Unknown) {
        notes.push("结构化模板未自动适配，请手动框选或微调".to_string());
    }
    if font.cjk_coverage < 0.5 {
        notes.push("字体缺少较多中文字形，视觉字号可能偏差".to_string());
    }

    let strict_grid = paper.kind == PaperKind::Grid
        && paper.grid_pitch_x.unwrap_or(0.0) > 0.0
        && paper.grid_pitch_y.unwrap_or(0.0) > 0.0
        && !options.text_has_mixed_width
        && options.miswrite_rate <= 0.0;
    if paper.kind == PaperKind::Grid && !strict_grid {
        notes.push("文本含西文/数字或错字模拟，网格对齐可能漂移".to_string());
    }

    let mut solution = match paper.kind {
        PaperKind::Grid if paper.grid_pitch_x.unwrap_or(0.0) > 0.0 && paper.grid_pitch_y.unwrap_or(0.0) > 0.0 => {
            solve_grid(font, paper, strict_grid, ink_h, advance, ascent, ink_ascent)
        }
        PaperKind::Ruled if paper.line_pitch.unwrap_or(0.0) > 0.0 => {
            solve_ruled(font, paper, ink_h, ascent)
        }
        _ => solve_blank(font, paper, ink_h),
    };

    if options.miswrite_rate > 0.0 {
        // 错字重写会在行内额外占位，网格模式下只能降级。
        solution.strict_grid = false;
    }
    solution.notes = notes;
    solution.confidence = paper.confidence;
    solution
}

fn solve_grid(
    font: &FontProfile,
    paper: &PaperProfile,
    strict: bool,
    ink_h: f32,
    advance: f32,
    ascent: f32,
    ink_ascent: f32,
) -> LayoutSolution {
    let w = paper.width_px as f32;
    let h = paper.height_px as f32;
    let gx = paper.grid_pitch_x.unwrap_or(40.0).max(4.0);
    let gy = paper.grid_pitch_y.unwrap_or(40.0).max(4.0);
    let ox = paper
        .grid_origin_x
        .unwrap_or(paper.content.x)
        .clamp(0.0, (w - 1.0).max(0.0));
    let oy = paper
        .grid_origin_y
        .unwrap_or(paper.content.y)
        .clamp(0.0, (h - 1.0).max(0.0));

    let size_h = 0.84 * gy / ink_h;
    let size_w = 0.95 * gx / advance;
    let mut font_size = size_h.min(size_w).clamp(0.3 * gx, gx.max(1.0));
    let mut line_spacing = (gy - font_size).max(0.0);
    if line_spacing + font_size < 1.0 {
        font_size = (gy * 0.5).max(1.0);
        line_spacing = (gy - font_size).max(0.1);
    }

    let ink_px = ink_h * font_size;
    let ink_top = oy + (gy - ink_px) / 2.0;
    let line_top = ink_top - (ascent - ink_ascent) * font_size;
    let top_margin = (line_top - line_spacing).max(0.0);

    let columns = (((w - ox) / gx).floor() as usize).max(1);
    let rows = (((h - oy) / gy).floor() as usize).max(1);
    let right_margin = (w - ox - columns as f32 * gx).max(0.0);
    let last_line = line_top + (rows.saturating_sub(1)) as f32 * gy;
    let bottom_margin = (h - last_line - font_size).max(0.0);

    let word_spacing = if strict {
        (gx - advance * font_size).max(0.0)
    } else {
        (0.08 * font_size - margin_ratio(font) * font_size).max(0.0)
    };

    let (w_sigma, l_sigma, f_sigma) = if strict {
        (0.0, 0.0, 0.0)
    } else {
        (0.02 * font_size, 0.02 * font_size, 0.02 * font_size)
    };

    LayoutSolution {
        font_size,
        word_spacing,
        line_spacing,
        left_margin: ox,
        right_margin,
        top_margin,
        bottom_margin,
        word_spacing_sigma: w_sigma,
        line_spacing_sigma: l_sigma,
        font_size_sigma: f_sigma,
        perturb_x_sigma: 0.02 * font_size,
        perturb_y_sigma: 0.02 * font_size,
        perturb_theta_sigma: 0.03,
        paper_width_mm: paper.paper_width_mm,
        paper_height_mm: paper.paper_height_mm,
        strict_grid: strict,
        confidence: paper.confidence,
        notes: Vec::new(),
    }
}

fn solve_ruled(
    font: &FontProfile,
    paper: &PaperProfile,
    ink_h: f32,
    ascent: f32,
) -> LayoutSolution {
    let w = paper.width_px as f32;
    let h = paper.height_px as f32;
    let pitch = paper.line_pitch.unwrap_or(40.0).max(4.0);
    let first_line = paper.first_line_y.unwrap_or(paper.content.y);

    let mut font_size = (0.70 * pitch / ink_h).min(pitch * 0.95).max(1.0);
    let mut line_spacing = (pitch - font_size).max(0.0);
    if line_spacing + font_size < 1.0 {
        font_size = (pitch * 0.5).max(1.0);
        line_spacing = (pitch - font_size).max(0.1);
    }

    let baseline = first_line - 0.06 * pitch;
    let line_top = baseline - ascent * font_size;
    let top_margin = (line_top - line_spacing).max(0.0);

    let pad_x = w * 0.02;
    let left_margin = (paper.content.x + pad_x).clamp(0.0, w);
    let right_margin = (w - (paper.content.x + paper.content.w) + pad_x).max(0.0);
    let bottom_margin = (h - (paper.content.y + paper.content.h) + h * 0.02).max(0.0);

    let word_spacing = (0.08 * font_size - margin_ratio(font) * font_size).max(0.0);
    LayoutSolution {
        font_size,
        word_spacing,
        line_spacing,
        left_margin,
        right_margin,
        top_margin,
        bottom_margin,
        word_spacing_sigma: 0.02 * font_size,
        line_spacing_sigma: 0.02 * font_size,
        font_size_sigma: 0.02 * font_size,
        perturb_x_sigma: 0.04 * font_size,
        perturb_y_sigma: 0.04 * font_size,
        perturb_theta_sigma: 0.05,
        paper_width_mm: paper.paper_width_mm,
        paper_height_mm: paper.paper_height_mm,
        strict_grid: false,
        confidence: paper.confidence,
        notes: Vec::new(),
    }
}

fn solve_blank(
    font: &FontProfile,
    paper: &PaperProfile,
    ink_h: f32,
) -> LayoutSolution {
    let w = paper.width_px as f32;
    let h = paper.height_px as f32;
    let (target_px, pitch_px) = match (paper.paper_width_mm, paper.dpi) {
        (Some(mm), Some(dpi)) if mm > 0.0 && dpi > 0.0 => {
            (7.5 / 25.4 * dpi, 11.5 / 25.4 * dpi)
        }
        _ => (0.035 * h, 0.055 * h),
    };
    let pitch_px = pitch_px.max(8.0);
    let mut font_size = (target_px / ink_h).min(pitch_px * 0.9).max(1.0);
    let mut line_spacing = (pitch_px - font_size).max(0.0);
    if line_spacing + font_size < 1.0 {
        font_size = (pitch_px * 0.5).max(1.0);
        line_spacing = (pitch_px - font_size).max(0.1);
    }

    let pad_x = w * 0.05;
    let pad_y = h * 0.05;
    let left_margin = (paper.content.x + pad_x * 0.4).clamp(0.0, w);
    let right_margin = (w - (paper.content.x + paper.content.w) + pad_x * 0.4).max(0.0);
    let top_margin = (paper.content.y + pad_y * 0.2 - line_spacing).max(0.0);
    let bottom_margin = (h - (paper.content.y + paper.content.h) + pad_y * 0.4).max(0.0);

    let word_spacing = (0.08 * font_size - margin_ratio(font) * font_size).max(0.0);
    LayoutSolution {
        font_size,
        word_spacing,
        line_spacing,
        left_margin,
        right_margin,
        top_margin,
        bottom_margin,
        word_spacing_sigma: 0.02 * font_size,
        line_spacing_sigma: 0.02 * font_size,
        font_size_sigma: 0.02 * font_size,
        perturb_x_sigma: 0.04 * font_size,
        perturb_y_sigma: 0.04 * font_size,
        perturb_theta_sigma: 0.05,
        paper_width_mm: paper.paper_width_mm,
        paper_height_mm: paper.paper_height_mm,
        strict_grid: false,
        confidence: paper.confidence,
        notes: Vec::new(),
    }
}

fn margin_ratio(font: &FontProfile) -> f32 {
    (font.left_bearing + font.right_bearing).clamp(0.0, 0.4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::autofit::{AutoFitOptions, PaperKind, ProfileSource, RectPx};

    fn font() -> FontProfile {
        FontProfile {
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
            cjk_coverage: 1.0,
            sampled: 20,
        }
    }

    fn grid() -> PaperProfile {
        PaperProfile {
            kind: PaperKind::Grid,
            width_px: 1000,
            height_px: 1000,
            content: RectPx { x: 100.0, y: 100.0, w: 800.0, h: 800.0 },
            line_pitch: Some(100.0),
            first_line_y: Some(100.0),
            grid_pitch_x: Some(100.0),
            grid_pitch_y: Some(100.0),
            grid_origin_x: Some(100.0),
            grid_origin_y: Some(100.0),
            paper_width_mm: None,
            paper_height_mm: None,
            dpi: None,
            confidence: 0.9,
            source: ProfileSource::Detected,
        }
    }

    fn req<'a>(font: &'a FontProfile, paper: &'a PaperProfile) -> AutoFitRequest<'a> {
        AutoFitRequest { font, paper, options: AutoFitOptions::default() }
    }

    fn a4_blank() -> PaperProfile {
        PaperProfile {
            kind: PaperKind::Blank,
            width_px: 1240,
            height_px: 1754,
            content: PaperProfile::fallback_content(1240, 1754),
            line_pitch: None,
            first_line_y: None,
            grid_pitch_x: None,
            grid_pitch_y: None,
            grid_origin_x: None,
            grid_origin_y: None,
            paper_width_mm: Some(210.0),
            paper_height_mm: Some(297.0),
            dpi: Some(150.0),
            confidence: 0.7,
            source: ProfileSource::Detected,
        }
    }

    #[test]
    fn grid_uses_cell_pitch_for_lines_and_chars() {
        let f = font();
        let p = grid();
        let s = solve_layout(&req(&f, &p));
        assert!(s.strict_grid);
        assert!((s.line_spacing + s.font_size - 100.0).abs() < 0.01);
        assert!((s.word_spacing + f.advance * s.font_size - 100.0).abs() < 0.01);
        assert!(s.font_size <= 100.0);
        assert_eq!(s.word_spacing_sigma, 0.0);
    }

    #[test]
    fn ruled_snaps_total_line_spacing_to_pitch() {
        let f = font();
        let mut p = grid();
        p.kind = PaperKind::Ruled;
        p.line_pitch = Some(120.0);
        p.first_line_y = Some(100.0);
        p.grid_pitch_x = None;
        p.grid_pitch_y = None;
        let s = solve_layout(&req(&f, &p));
        assert!(!s.strict_grid);
        assert!((s.line_spacing + s.font_size - 120.0).abs() < 0.01);
        assert!(s.font_size <= 120.0);
    }

    #[test]
    fn blank_uses_physical_size() {
        let f = font();
        let p = a4_blank();
        let s = solve_layout(&req(&f, &p));
        let expected = 7.5 / 25.4 * 150.0 / 0.9;
        assert!((s.font_size - expected).abs() < 1.0, "font_size={}", s.font_size);
        assert_eq!(s.paper_width_mm, Some(210.0));
    }

    #[test]
    fn mixed_text_and_miswrite_degrade_grid() {
        let f = font();
        let p = grid();
        let mut r = req(&f, &p);
        r.options.text_has_mixed_width = true;
        let s = solve_layout(&r);
        assert!(!s.strict_grid);
        assert!(s.notes.iter().any(|n| n.contains("漂移")));

        let mut r = req(&f, &p);
        r.options.miswrite_rate = 0.05;
        let s = solve_layout(&r);
        assert!(!s.strict_grid);
    }

    #[test]
    fn structured_paper_keeps_low_confidence_and_note() {
        let f = font();
        let mut p = a4_blank();
        p.kind = PaperKind::Structured;
        p.confidence = 0.2;
        let s = solve_layout(&req(&f, &p));
        assert_eq!(s.confidence, 0.2);
        assert!(s.notes.iter().any(|n| n.contains("手动")));
    }
}
