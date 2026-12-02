//! DisplayList → 布尔掩码。
//!
//! RaTeX 坐标约定：em 单位、y 向下、原点左上、baseline = height。
//! 放置公式时把左上角对齐到 `top_y = baseline_y - height * em_px`。

use std::collections::HashSet;

use ratex_types::{DisplayItem, PathCommand};

use crate::core::font::FontFace;

use super::fonts::pick_glyph;
use super::formula::FormulaLayout;
use super::{MathContext, MathWarning, MathWarningKind};
const PATH_STROKE_EM: f32 = 0.045;

/// 公式在页面/区域内的放置参数。
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    /// 公式左边界（像素）。
    pub origin_x: f32,
    /// 公式基线（像素）。
    pub baseline_y: f32,
    /// 公式字号（像素）。
    pub font_size: f32,
    /// 超宽/超高时的整体缩放（1.0 为原始大小）。
    pub scale: f32,
}

/// 把公式墨迹写入掩码；返回是否产生了任何墨迹。
#[allow(clippy::too_many_arguments)]
pub fn render_formula(
    layout: &FormulaLayout,
    placement: Placement,
    user_font: &FontFace,
    ctx: &MathContext,
    mask: &mut [bool],
    width: usize,
    height: usize,
    source: &str,
    span: Option<(usize, usize)>,
    warnings: &mut Vec<MathWarning>,
) -> bool {
    let em_px = placement.font_size * placement.scale;
    if !em_px.is_finite() || em_px <= 0.0 {
        return false;
    }
    let top_y = placement.baseline_y - layout.list.height as f32 * em_px;
    let mut missing = HashSet::new();

    for item in &layout.list.items {
        match item {
            DisplayItem::GlyphPath {
                x,
                y,
                scale,
                font,
                char_code,
                ..
            } => {
                if *char_code == 0 {
                    continue;
                }
                let Some(ch) = char::from_u32(*char_code) else {
                    continue;
                };
                if ch == ' ' {
                    continue;
                }
                let Some(picked) = pick_glyph(item, user_font, &ctx.katex, ctx.symbol_style) else {
                    if missing.insert(*char_code) {
                        warnings.push(MathWarning::new(
                            span,
                            source,
                            MathWarningKind::MissingGlyph,
                            format!("字符 U+{char_code:04X} 在字体 {font} 中缺失，已跳过"),
                        ));
                    }
                    continue;
                };
                let px = placement.origin_x + *x as f32 * em_px;
                let py = top_y + *y as f32 * em_px;
                let glyph_px = em_px * *scale as f32;
                picked
                    .font
                    .font()
                    .rasterize(picked.ch, glyph_px, px, py, mask, width, height);
            }
            DisplayItem::Line {
                x,
                y,
                width: line_width,
                thickness,
                dashed,
                ..
            } => {
                let x0 = placement.origin_x + *x as f32 * em_px;
                let cy = top_y + *y as f32 * em_px;
                let w = *line_width as f32 * em_px;
                let th = (*thickness as f32 * em_px).max(1.0);
                draw_horizontal_line(mask, width, height, x0, cy, w, th, *dashed);
            }
            DisplayItem::Rect {
                x,
                y,
                width: rect_w,
                height: rect_h,
                ..
            } => {
                let x0 = placement.origin_x + *x as f32 * em_px;
                let y0 = top_y + *y as f32 * em_px;
                fill_rect(
                    mask,
                    width,
                    height,
                    x0,
                    y0,
                    *rect_w as f32 * em_px,
                    *rect_h as f32 * em_px,
                );
            }
            DisplayItem::Path {
                x,
                y,
                commands,
                fill,
                ..
            } => {
                let base_x = placement.origin_x + *x as f32 * em_px;
                let base_y = top_y + *y as f32 * em_px;
                render_path(mask, width, height, base_x, base_y, em_px, commands, *fill);
            }
        }
    }

    mask.iter().any(|&b| b)
}

#[allow(clippy::too_many_arguments)]
fn draw_horizontal_line(
    mask: &mut [bool],
    width: usize,
    height: usize,
    x: f32,
    y: f32,
    line_width: f32,
    thickness: f32,
    dashed: bool,
) {
    let th = thickness.max(1.0);
    let half = th / 2.0;
    if !dashed {
        fill_rect(mask, width, height, x, y - half, line_width, th);
        return;
    }
    let dash = (th * 3.0).max(3.0);
    let mut cursor = 0.0f32;
    while cursor < line_width {
        let seg = dash.min(line_width - cursor);
        fill_rect(mask, width, height, x + cursor, y - half, seg, th);
        cursor += dash * 2.0;
    }
}

fn fill_rect(mask: &mut [bool], width: usize, height: usize, x: f32, y: f32, w: f32, h: f32) {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return;
    }
    let x0 = x.floor() as isize;
    let y0 = y.floor() as isize;
    let x1 = (x + w).ceil() as isize;
    let y1 = (y + h).ceil() as isize;
    for yy in y0.max(0)..=y1.min(height as isize - 1) {
        for xx in x0.max(0)..=x1.min(width as isize - 1) {
            mask[yy as usize * width + xx as usize] = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_path(
    mask: &mut [bool],
    width: usize,
    height: usize,
    base_x: f32,
    base_y: f32,
    em_px: f32,
    commands: &[PathCommand],
    fill: bool,
) {
    let subpaths = flatten_subpaths(commands, base_x, base_y, em_px);
    if fill {
        // 每个子路径独立 even-odd 填充：KaTeX 的拉伸箭头/大括号由多个
        // 绕向相反的子路径拼成，合并填充会互相抵消。
        for (points, _closed) in &subpaths {
            if points.len() >= 3 {
                fill_polygon_even_odd(mask, width, height, points);
            }
        }
        return;
    }
    let stroke = (PATH_STROKE_EM * em_px).max(1.0);
    for (points, closed) in &subpaths {
        for pair in points.windows(2) {
            draw_thick_segment(mask, width, height, pair[0], pair[1], stroke);
        }
        if *closed && points.len() > 2 {
            draw_thick_segment(
                mask,
                width,
                height,
                points[points.len() - 1],
                points[0],
                stroke,
            );
        }
    }
}

/// 把 SVG 风格命令展平成像素坐标子路径：(points, closed)。
fn flatten_subpaths(
    commands: &[PathCommand],
    base_x: f32,
    base_y: f32,
    em_px: f32,
) -> Vec<(Vec<(f32, f32)>, bool)> {
    let tx = |cx: f64| base_x + cx as f32 * em_px;
    let ty = |cy: f64| base_y + cy as f32 * em_px;
    let mut out: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut closed = false;

    for cmd in commands {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), closed));
                }
                cur.push((tx(*x), ty(*y)));
                closed = false;
            }
            PathCommand::LineTo { x, y } => {
                cur.push((tx(*x), ty(*y)));
            }
            PathCommand::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let Some(&start) = cur.last() else {
                    continue;
                };
                let p1 = (tx(*x1), ty(*y1));
                let p2 = (tx(*x2), ty(*y2));
                let p3 = (tx(*x), ty(*y));
                flatten_cubic(&mut cur, start, p1, p2, p3);
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                let Some(&start) = cur.last() else {
                    continue;
                };
                let p1 = (tx(*x1), ty(*y1));
                let p2 = (tx(*x), ty(*y));
                flatten_quad(&mut cur, start, p1, p2);
            }
            PathCommand::Close => {
                closed = true;
                if let Some(&first) = cur.first() {
                    if cur.last().copied() != Some(first) {
                        cur.push(first);
                    }
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push((cur, closed));
    }
    out
}

fn flatten_cubic(
    out: &mut Vec<(f32, f32)>,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
) {
    const STEPS: usize = 16;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let mt = 1.0 - t;
        let x = mt * mt * mt * p0.0
            + 3.0 * mt * mt * t * p1.0
            + 3.0 * mt * t * t * p2.0
            + t * t * t * p3.0;
        let y = mt * mt * mt * p0.1
            + 3.0 * mt * mt * t * p1.1
            + 3.0 * mt * t * t * p2.1
            + t * t * t * p3.1;
        out.push((x, y));
    }
}

fn flatten_quad(out: &mut Vec<(f32, f32)>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) {
    const STEPS: usize = 8;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let mt = 1.0 - t;
        let x = mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0;
        let y = mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1;
        out.push((x, y));
    }
}

fn fill_polygon_even_odd(mask: &mut [bool], width: usize, height: usize, poly: &[(f32, f32)]) {
    if poly.len() < 3 {
        return;
    }
    let min_y = poly
        .iter()
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min)
        .floor() as isize;
    let max_y = poly
        .iter()
        .map(|p| p.1)
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as isize;
    let mut xs: Vec<f32> = Vec::new();

    for yy in min_y.max(0)..=max_y.min(height as isize - 1) {
        let sy = yy as f32 + 0.5;
        xs.clear();
        for edge in 0..poly.len() {
            let (a, b) = (poly[edge], poly[(edge + 1) % poly.len()]);
            if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                let t = (sy - a.1) / (b.1 - a.1);
                xs.push(a.0 + t * (b.0 - a.0));
            }
        }
        if xs.len() < 2 {
            continue;
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let start = pair[0].round() as isize;
            let end = pair[1].round() as isize;
            for xx in start.max(0)..=end.min(width as isize - 1) {
                mask[yy as usize * width + xx as usize] = true;
            }
        }
    }
}

fn draw_thick_segment(
    mask: &mut [bool],
    width: usize,
    height: usize,
    a: (f32, f32),
    b: (f32, f32),
    thickness: f32,
) {
    let r = (thickness / 2.0).max(0.75);
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    let steps = (len * 2.0).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        stamp_disc(mask, width, height, a.0 + dx * t, a.1 + dy * t, r);
    }
}

fn stamp_disc(mask: &mut [bool], width: usize, height: usize, cx: f32, cy: f32, r: f32) {
    let x0 = (cx - r).floor() as isize;
    let x1 = (cx + r).ceil() as isize;
    let y0 = (cy - r).floor() as isize;
    let y1 = (cy + r).ceil() as isize;
    let r2 = r * r;
    for yy in y0.max(0)..=y1.min(height as isize - 1) {
        for xx in x0.max(0)..=x1.min(width as isize - 1) {
            let dx = xx as f32 - cx;
            let dy = yy as f32 - cy;
            if dx * dx + dy * dy <= r2 {
                mask[yy as usize * width + xx as usize] = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::font::FontFace;
    use crate::core::math::formula::layout_formula;

    fn with_ctx<R>(f: impl FnOnce(&FontFace, &mut MathContext) -> R) -> R {
        let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Main-Regular.ttf")
            .expect("内置 KaTeX 字体缺失")
            .into_owned();
        let font = FontFace::from_bytes(bytes, 36.0).expect("字体解析失败");
        let mut ctx = MathContext::new();
        f(&font, &mut ctx)
    }

    #[test]
    fn glyphs_produce_ink() {
        with_ctx(|font, ctx| {
            let layout = layout_formula("x^2", false, font, "embedded-katex", ctx).unwrap();
            let (w, h) = (400usize, 400usize);
            let mut mask = vec![false; w * h];
            let mut warnings = Vec::new();
            let inked = render_formula(
                &layout,
                Placement {
                    origin_x: 50.0,
                    baseline_y: 200.0,
                    font_size: 36.0,
                    scale: 1.0,
                },
                font,
                ctx,
                &mut mask,
                w,
                h,
                "x^2",
                None,
                &mut warnings,
            );
            assert!(inked);
            assert!(warnings.is_empty());
        });
    }

    #[test]
    fn out_of_bounds_does_not_panic() {
        with_ctx(|font, ctx| {
            let layout = layout_formula("x^2", false, font, "embedded-katex", ctx).unwrap();
            let (w, h) = (50usize, 50usize);
            let mut mask = vec![false; w * h];
            let mut warnings = Vec::new();
            render_formula(
                &layout,
                Placement {
                    origin_x: -10_000.0,
                    baseline_y: -10_000.0,
                    font_size: 36.0,
                    scale: 1.0,
                },
                font,
                ctx,
                &mut mask,
                w,
                h,
                "x^2",
                None,
                &mut warnings,
            );
            assert!(!mask.iter().any(|&b| b));
        });
    }

    #[test]
    fn missing_cjk_reports_warning() {
        with_ctx(|font, ctx| {
            let layout = layout_formula(r"\text{中}", false, font, "embedded-katex", ctx).unwrap();
            let (w, h) = (400usize, 400usize);
            let mut mask = vec![false; w * h];
            let mut warnings = Vec::new();
            render_formula(
                &layout,
                Placement {
                    origin_x: 50.0,
                    baseline_y: 200.0,
                    font_size: 36.0,
                    scale: 1.0,
                },
                font,
                ctx,
                &mut mask,
                w,
                h,
                r"\text{中}",
                Some((0, 8)),
                &mut warnings,
            );
            assert!(warnings
                .iter()
                .any(|w| w.kind == MathWarningKind::MissingGlyph));
        });
    }

    fn render_source(src: &str, display: bool) -> Vec<bool> {
        with_ctx(|font, ctx| {
            let layout = layout_formula(src, display, font, "embedded-katex", ctx).unwrap();
            let (w, h) = (500usize, 500usize);
            let mut mask = vec![false; w * h];
            let mut warnings = Vec::new();
            render_formula(
                &layout,
                Placement {
                    origin_x: 50.0,
                    baseline_y: 250.0,
                    font_size: 36.0,
                    scale: 1.0,
                },
                font,
                ctx,
                &mut mask,
                w,
                h,
                src,
                None,
                &mut warnings,
            );
            mask
        })
    }

    #[test]
    fn fraction_bar_draws_horizontal_run() {
        let mask = render_source(r"\frac{1}{2}", true);
        let w = 500usize;
        let longest = mask
            .chunks(w)
            .map(|row| {
                let mut best = 0usize;
                let mut run = 0usize;
                for &b in row {
                    if b {
                        run += 1;
                        best = best.max(run);
                    } else {
                        run = 0;
                    }
                }
                best
            })
            .max()
            .unwrap_or(0);
        assert!(longest >= 10, "分式横线应形成长水平墨迹，实际 {longest}");
    }

    #[test]
    fn sqrt_and_large_delimiter_produce_ink() {
        assert!(render_source(r"\sqrt{x+1}", true).iter().any(|&b| b));
        assert!(render_source(r"\left(\frac{a}{b}\right)", true)
            .iter()
            .any(|&b| b));
    }

    #[test]
    fn builtin_handwrite_symbols_rasterize() {
        for src in [
            r"\sum_{i=1}^{n} i",
            r"\int_0^1 x\,dx",
            r"\sqrt{x}",
            r"\alpha+\beta",
            r"\nabla f",
            r"\infty",
        ] {
            let mask = render_source(src, true);
            assert!(mask.iter().any(|&b| b), "{src} 应产生墨迹");
        }
    }

    #[test]
    fn fill_polygon_even_odd_fills_square() {
        let (w, h) = (50usize, 50usize);
        let mut mask = vec![false; w * h];
        let poly = [(10.0, 10.0), (30.0, 10.0), (30.0, 30.0), (10.0, 30.0)];
        fill_polygon_even_odd(&mut mask, w, h, &poly);
        assert!(mask[20 * w + 20], "正方形内部应被填充");
        assert!(!mask[5 * w + 5], "正方形外部不应被填充");
    }
}
