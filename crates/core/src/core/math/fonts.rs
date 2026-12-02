//! KaTeX 字库与字形选择。
//!
//! 规则：
//! - 普通字母/数字/希腊字母优先用当前手写字体；
//! - 手写字体缺字或 advance 与 KaTeX 度量差异过大时，优先回退内置手写符号字体；
//! - 内置手写符号字体也没有的字形，再回退 KaTeX；
//! - Size/AMS/花体/Script/Fraktur/Typewriter 等数学专用字形同样先查内置手写符号字体；
//! - `CJK-Regular` 用手写字体；首版不做系统字体发现。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ratex_font::{get_char_metrics, FontId};
use ratex_types::DisplayItem;

use crate::core::font::FontFace;
use crate::core::math::MathSymbolStyle;

/// 内置手写数学符号字体（由 scripts/generate_handwrite_math_font.py 生成）。
const HANDWRITE_MATH_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/HandwriteMath-Regular.ttf");
const HANDWRITE_MATH_SLANTED: &[u8] =
    include_bytes!("../../../assets/fonts/HandwriteMath-Slanted.ttf");
const HANDWRITE_MATH_BOLD: &[u8] =
    include_bytes!("../../../assets/fonts/HandwriteMath-Bold.ttf");
const HANDWRITE_MATH_NEAT: &[u8] =
    include_bytes!("../../../assets/fonts/HandwriteMath-Neat.ttf");
const HANDWRITE_MATH_CASUAL: &[u8] =
    include_bytes!("../../../assets/fonts/HandwriteMath-Casual.ttf");

/// 手写字体宽度 / KaTeX advance 的可接受区间。
const WIDTH_RATIO_MIN: f64 = 0.8;
const WIDTH_RATIO_MAX: f64 = 1.25;

/// 懒加载的 KaTeX 字体集合（进程内共享；字体缺字/加载失败也缓存为 None）。
#[derive(Default)]
pub struct KaTeXFonts {
    fonts: Mutex<HashMap<String, Option<Arc<FontFace>>>>,
}

impl KaTeXFonts {
    pub fn get(&self, font: &str) -> Option<Arc<FontFace>> {
        {
            let cache = self.fonts.lock().unwrap();
            if let Some(entry) = cache.get(font) {
                return entry.clone();
            }
        }
        let loaded = load_katex_font(font);
        let mut cache = self.fonts.lock().unwrap();
        cache.insert(font.to_string(), loaded.clone());
        loaded
    }
}

fn load_katex_font(font: &str) -> Option<Arc<FontFace>> {
    let filename = format!("KaTeX_{font}.ttf");
    let bytes = ratex_katex_fonts::ttf_bytes(&filename)?.into_owned();
    FontFace::from_bytes(bytes, 1.0).ok().map(Arc::new)
}

/// 内置手写数学符号字体；每种风格进程内只解析一次。
fn handwrite_math_font(style: MathSymbolStyle) -> Option<Arc<FontFace>> {
    static REGULAR: OnceLock<Option<Arc<FontFace>>> = OnceLock::new();
    static SLANTED: OnceLock<Option<Arc<FontFace>>> = OnceLock::new();
    static BOLD: OnceLock<Option<Arc<FontFace>>> = OnceLock::new();
    static NEAT: OnceLock<Option<Arc<FontFace>>> = OnceLock::new();
    static CASUAL: OnceLock<Option<Arc<FontFace>>> = OnceLock::new();
    let (cell, bytes) = match style {
        MathSymbolStyle::Regular => (&REGULAR, HANDWRITE_MATH_REGULAR),
        MathSymbolStyle::Slanted => (&SLANTED, HANDWRITE_MATH_SLANTED),
        MathSymbolStyle::Bold => (&BOLD, HANDWRITE_MATH_BOLD),
        MathSymbolStyle::Neat => (&NEAT, HANDWRITE_MATH_NEAT),
        MathSymbolStyle::Casual => (&CASUAL, HANDWRITE_MATH_CASUAL),
    };
    cell.get_or_init(|| {
        FontFace::from_bytes(bytes.to_vec(), 1.0)
            .ok()
            .map(Arc::new)
    })
    .clone()
}

/// 选中的字形来源。
pub enum GlyphFont<'a> {
    User(&'a FontFace),
    HandwriteMath(Arc<FontFace>),
    KaTeX(Arc<FontFace>),
}

impl GlyphFont<'_> {
    pub fn font(&self) -> &FontFace {
        match self {
            Self::User(font) => font,
            Self::HandwriteMath(font) => font.as_ref(),
            Self::KaTeX(font) => font.as_ref(),
        }
    }
}

pub struct GlyphPick<'a> {
    pub font: GlyphFont<'a>,
    pub ch: char,
    /// true 表示来自内置 KaTeX 字体。
    pub fallback: bool,
}

/// 为 DisplayList 的一个 GlyphPath 选择字体。None 表示两套字体都缺字。
pub fn pick_glyph<'a>(
    item: &DisplayItem,
    user_font: &'a FontFace,
    katex: &KaTeXFonts,
    symbol_style: MathSymbolStyle,
) -> Option<GlyphPick<'a>> {
    let DisplayItem::GlyphPath {
        font, char_code, ..
    } = item
    else {
        return None;
    };
    let ch = char::from_u32(*char_code)?;
    let font_id = FontId::parse(font).unwrap_or(FontId::MainRegular);
    let katex_font = || {
        katex.get(font).map(|font| GlyphPick {
            font: GlyphFont::KaTeX(font),
            ch,
            fallback: true,
        })
    };
    let handwrite_math = || {
        let font = handwrite_math_font(symbol_style)?;
        if font.has_glyph(ch) {
            Some(GlyphPick {
                font: GlyphFont::HandwriteMath(font),
                ch,
                fallback: true,
            })
        } else {
            None
        }
    };

    match font_id {
        // 数学专用字形：优先内置手写符号字体，缺字符再退 KaTeX。
        FontId::Size1Regular
        | FontId::Size2Regular
        | FontId::Size3Regular
        | FontId::Size4Regular
        | FontId::AmsRegular
        | FontId::CaligraphicRegular
        | FontId::FrakturRegular
        | FontId::FrakturBold
        | FontId::ScriptRegular
        | FontId::TypewriterRegular => handwrite_math().or_else(katex_font),
        // CJK：`\text{中文}` 优先手写字体；缺字不找系统字体。
        FontId::CjkRegular => {
            if user_font.has_glyph(ch) {
                Some(GlyphPick {
                    font: GlyphFont::User(user_font),
                    ch,
                    fallback: false,
                })
            } else {
                None
            }
        }
        FontId::CjkFallback | FontId::EmojiFallback => None,
        // 普通数学字母/数字：用户手写字体优先，其次内置手写符号，最后 KaTeX。
        _ => {
            if user_font.has_glyph(ch) && width_ratio_ok(user_font, ch, *char_code, font_id) {
                Some(GlyphPick {
                    font: GlyphFont::User(user_font),
                    ch,
                    fallback: false,
                })
            } else {
                handwrite_math().or_else(katex_font)
            }
        }
    }
}

fn width_ratio_ok(user_font: &FontFace, ch: char, char_code: u32, font_id: FontId) -> bool {
    let Some(katex) = get_char_metrics(font_id, char_code) else {
        return true;
    };
    if katex.width <= 0.0 {
        return true;
    }
    let user_width = f64::from(user_font.glyph_width(ch, 1.0));
    ratio_ok(user_width, katex.width)
}

fn ratio_ok(user_width: f64, katex_width: f64) -> bool {
    if katex_width <= 0.0 || user_width <= 0.0 {
        return true;
    }
    let ratio = user_width / katex_width;
    (WIDTH_RATIO_MIN..=WIDTH_RATIO_MAX).contains(&ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_font() -> FontFace {
        let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Main-Regular.ttf")
            .expect("内置 KaTeX 字体缺失")
            .into_owned();
        FontFace::from_bytes(bytes, 36.0).expect("字体解析失败")
    }

    fn user_font_size4() -> FontFace {
        let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Size4-Regular.ttf")
            .expect("内置 KaTeX 字体缺失")
            .into_owned();
        FontFace::from_bytes(bytes, 36.0).expect("字体解析失败")
    }

    fn glyph(font: &str, ch: char) -> DisplayItem {
        DisplayItem::GlyphPath {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            font: font.to_string(),
            char_code: u32::from(ch),
            color: ratex_types::Color::BLACK,
        }
    }

    #[test]
    fn user_font_preferred_for_matching_letters() {
        let user = user_font();
        let katex = KaTeXFonts::default();
        let picked = pick_glyph(&glyph("Main-Regular", 'x'), &user, &katex, MathSymbolStyle::Regular).unwrap();
        assert!(!picked.fallback);
        assert!(matches!(picked.font, GlyphFont::User(_)));
    }

    #[test]
    fn size_fonts_use_katex() {
        let user = user_font();
        let katex = KaTeXFonts::default();
        let picked = pick_glyph(&glyph("Size4-Regular", '('), &user, &katex, MathSymbolStyle::Regular).unwrap();
        assert!(picked.fallback);
        assert!(matches!(picked.font, GlyphFont::KaTeX(_)));
    }

    #[test]
    fn common_symbols_use_handwrite_math() {
        let user = user_font_size4();
        let katex = KaTeXFonts::default();
        for (font, ch) in [
            ("Size2-Regular", '∑'),
            ("Size2-Regular", '∫'),
            ("Size2-Regular", '√'),
            ("Main-Regular", '∞'),
            ("Main-Regular", '→'),
            ("Math-Italic", 'α'),
        ] {
            let picked = pick_glyph(&glyph(font, ch), &user, &katex, MathSymbolStyle::Regular).unwrap_or_else(|| {
                panic!("{font} {ch} 应有字形来源");
            });
            assert!(
                matches!(picked.font, GlyphFont::HandwriteMath(_)),
                "{font} {ch} 应使用内置手写符号字体"
            );
        }
    }

    #[test]
    fn handwrite_math_font_covers_expected_symbols() {
        let font = handwrite_math_font(MathSymbolStyle::Regular).expect("内置手写符号字体应可加载");
        for ch in "∑∏∫∞≤≥≠≈±×÷→←↔⇒∈∉⊂⊃⊆⊇∪∩∅∀∃¬∧∨∂∇√°αβγδθλμπσφω".chars() {
            assert!(font.has_glyph(ch), "内置手写符号字体缺字：{ch}");
        }
    }

    #[test]
    fn handwrite_math_font_symbols_rasterize() {
        let font = handwrite_math_font(MathSymbolStyle::Regular).expect("内置手写符号字体应可加载");
        let (w, h) = (220usize, 220usize);
        for ch in "∑∏∫∞≤≥≠≈≡±×÷·→←↔⇒↦∈∉⊂⊃⊆⊇∪∩∅∀∃¬∧∨∂∇√°′″αβγδθλμπσφω".chars() {
            let mut mask = vec![false; w * h];
            font.rasterize(ch, 110.0, 40.0, 165.0, &mut mask, w, h);
            assert!(mask.iter().any(|&b| b), "字形未产生墨迹：{ch}");
        }
    }

    #[test]
    fn all_symbol_styles_load_and_rasterize() {
        let (w, h) = (100usize, 100usize);
        for style in [
            MathSymbolStyle::Regular,
            MathSymbolStyle::Slanted,
            MathSymbolStyle::Bold,
            MathSymbolStyle::Neat,
            MathSymbolStyle::Casual,
        ] {
            let font = handwrite_math_font(style).expect("内置手写符号字体应可加载");
            for ch in "∑∫√∞α→".chars() {
                assert!(font.has_glyph(ch), "{style:?} 缺字：{ch}");
                let mut mask = vec![false; w * h];
                font.rasterize(ch, 60.0, 15.0, 80.0, &mut mask, w, h);
                assert!(mask.iter().any(|&b| b), "{style:?} 字形无墨迹：{ch}");
            }
        }
    }

    #[test]
    fn missing_cjk_returns_none() {
        let user = user_font();
        let katex = KaTeXFonts::default();
        assert!(pick_glyph(&glyph("CJK-Regular", '中'), &user, &katex, MathSymbolStyle::Regular).is_none());
    }

    #[test]
    fn ratio_threshold() {
        assert!(ratio_ok(1.0, 1.0));
        assert!(ratio_ok(0.8, 1.0));
        assert!(ratio_ok(1.25, 1.0));
        assert!(!ratio_ok(0.79, 1.0));
        assert!(!ratio_ok(1.26, 1.0));
    }
}
