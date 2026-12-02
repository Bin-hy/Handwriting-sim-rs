//! 公式解析、布局与缓存。
//!
//! RaTeX 的 DisplayList 坐标单位是 em、y 向下、原点左上、baseline = height；
//! 本模块只负责产出 DisplayList，像素换算在 `raster`。

use std::collections::HashMap;
use std::sync::Arc;

use ratex_layout::{
    layout_with_fallback_metrics, to_display_list, validate_layout, FallbackGlyphMetrics,
    LayoutOptions,
};
use ratex_types::{DisplayList, MathStyle};

use super::{MathContext, MathWarning, MathWarningKind};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FormulaKey {
    pub source: String,
    pub display: bool,
    pub font_path: String,
}

#[derive(Debug, Clone)]
pub struct FormulaLayout {
    pub list: DisplayList,
}

/// 解析并排版一个公式；失败返回可恢复提示，结果（含失败）按字体/源码缓存。
pub fn layout_formula(
    source: &str,
    display: bool,
    user_font: &crate::core::font::FontFace,
    font_path: &str,
    ctx: &mut MathContext,
) -> Result<FormulaLayout, MathWarning> {
    let key = FormulaKey {
        source: source.to_string(),
        display,
        font_path: font_path.to_string(),
    };
    if let Some(cached) = ctx.cache.get(&key) {
        return cached.clone();
    }
    let result = layout_uncached(source, display, user_font);
    ctx.cache.insert(key, result.clone());
    result
}

fn layout_uncached(
    source: &str,
    display: bool,
    user_font: &crate::core::font::FontFace,
) -> Result<FormulaLayout, MathWarning> {
    if source.trim().is_empty() {
        return Err(MathWarning::new(
            None,
            source,
            MathWarningKind::Unsupported,
            "空公式",
        ));
    }

    let ast = ratex_parser::parse(source)
        .map_err(|e| MathWarning::new(None, source, MathWarningKind::Parse, e.message))?;

    let mut metrics: HashMap<char, FallbackGlyphMetrics> = HashMap::new();
    for ch in source.chars() {
        if let Some((width, height, depth)) = user_font.glyph_metrics(ch, 1.0) {
            metrics.insert(
                ch,
                FallbackGlyphMetrics {
                    width: f64::from(width),
                    height: f64::from(height),
                    depth: f64::from(depth),
                },
            );
        }
    }

    let style = if display {
        MathStyle::Display
    } else {
        MathStyle::Text
    };
    let options = LayoutOptions {
        style,
        ..LayoutOptions::default()
    };
    let tree = layout_with_fallback_metrics(&ast, &options, Arc::new(metrics));

    validate_layout(&tree)
        .map_err(|e| MathWarning::new(None, source, MathWarningKind::TooLarge, e))?;

    Ok(FormulaLayout {
        list: to_display_list(&tree),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::font::FontFace;

    fn with_ctx<R>(f: impl FnOnce(&FontFace, &mut MathContext) -> R) -> R {
        let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Main-Regular.ttf")
            .expect("内置 KaTeX 字体缺失")
            .into_owned();
        let font = FontFace::from_bytes(bytes, 36.0).expect("字体解析失败");
        let mut ctx = MathContext::new();
        f(&font, &mut ctx)
    }

    fn item_count(src: &str, display: bool) -> usize {
        with_ctx(|font, ctx| {
            layout_formula(src, display, font, "embedded-katex", ctx)
                .expect("公式应排版成功")
                .list
                .items
                .len()
        })
    }

    #[test]
    fn lays_out_common_constructs() {
        assert!(item_count("x^2", false) > 0);
        assert!(item_count(r"\frac{1}{2}", false) > 0);
        assert!(item_count(r"\sqrt{x+1}", false) > 0);
        assert!(item_count(r"\sum_{i=1}^{n} i", false) > 0);
        assert!(item_count(r"\int_0^1 x\,dx", false) > 0);
        assert!(item_count(r"\begin{matrix} a & b \\ c & d \end{matrix}", true) > 0);
        assert!(
            item_count(
                r"f(x)=\begin{cases} 1 & x>0 \\ 0 & x\le 0 \end{cases}",
                true
            ) > 0
        );
    }

    #[test]
    fn display_list_has_positive_box() {
        with_ctx(|font, ctx| {
            let layout =
                layout_formula(r"\frac{a+b}{c}", true, font, "embedded-katex", ctx).unwrap();
            assert!(layout.list.width > 0.0);
            assert!(layout.list.height > 0.0);
            assert!(layout.list.height + layout.list.depth > 0.0);
        });
    }

    #[test]
    fn invalid_formula_returns_parse_warning() {
        with_ctx(|font, ctx| {
            let err = layout_formula(r"\frac{1}{", false, font, "embedded-katex", ctx).unwrap_err();
            assert_eq!(err.kind, MathWarningKind::Parse);
            assert!(!err.message.is_empty());
        });
    }

    #[test]
    fn cache_returns_same_result() {
        with_ctx(|font, ctx| {
            let a = layout_formula("x^2", false, font, "embedded-katex", ctx).unwrap();
            let b = layout_formula("x^2", false, font, "embedded-katex", ctx).unwrap();
            assert_eq!(a.list.items.len(), b.list.items.len());
            assert_eq!(ctx.cache.len(), 1);
        });
    }
}
