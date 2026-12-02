//! LaTeX 数学公式手写渲染。
//!
//! 职责边界：
//! - `scan`：把正文切成 Text / Formula 原子；
//! - `formula`：RaTeX 解析、布局与缓存；
//! - `fonts`：手写字体优先 + KaTeX 字库兜底；
//! - `raster`：DisplayList → 现有布尔前景掩码。

pub mod fonts;
pub mod formula;
pub mod raster;
pub mod scan;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// 内置手写数学符号字体风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MathSymbolStyle {
    #[default]
    Regular,
    Slanted,
    Bold,
    Neat,
    Casual,
}

impl MathSymbolStyle {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Slanted,
            2 => Self::Bold,
            3 => Self::Neat,
            4 => Self::Casual,
            _ => Self::Regular,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::Regular => 0,
            Self::Slanted => 1,
            Self::Bold => 2,
            Self::Neat => 3,
            Self::Casual => 4,
        }
    }
}

/// 公式相关的可恢复提示。渲染继续，提示随预览/导出结果返回。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MathWarning {
    /// 原文字节区间；None 表示来自区域/非文本路径。
    pub span: Option<(usize, usize)>,
    /// 公式原文（截断后），便于前端定位。
    pub source: String,
    pub kind: MathWarningKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MathWarningKind {
    /// 解析或布局失败。
    Parse,
    /// 语法可解析但当前渲染不支持。
    Unsupported,
    /// 手写字体与 KaTeX 字库都缺字。
    MissingGlyph,
    /// 触发了超宽/超高缩放。
    Scaled,
    /// 公式长度/输出量超限。
    TooLarge,
    /// 公式跨富文本分段。
    CrossStyle,
    /// 光栅化阶段失败。
    Render,
}

impl MathWarning {
    pub fn new(
        span: Option<(usize, usize)>,
        source: &str,
        kind: MathWarningKind,
        message: impl Into<String>,
    ) -> Self {
        let mut source = source.to_string();
        if source.chars().count() > 200 {
            source = source.chars().take(200).collect::<String>() + "…";
        }
        Self {
            span,
            source,
            kind,
            message: message.into(),
        }
    }
}

/// 一次渲染内共享的公式上下文：KaTeX 字库 + 布局缓存。
///
/// 不持有用户字体：同一个上下文可服务正文、多个角色/区域的不同字体；
/// 字体由调用方在解析/渲染时传入，缓存键包含字体路径。
pub struct MathContext {
    pub katex: fonts::KaTeXFonts,
    pub symbol_style: MathSymbolStyle,
    pub cache: HashMap<formula::FormulaKey, Result<formula::FormulaLayout, MathWarning>>,
}

impl MathContext {
    pub fn new() -> Self {
        Self::with_style(MathSymbolStyle::Regular)
    }

    pub fn with_style(symbol_style: MathSymbolStyle) -> Self {
        Self {
            katex: fonts::KaTeXFonts::default(),
            symbol_style,
            cache: HashMap::new(),
        }
    }
}

impl Default for MathContext {
    fn default() -> Self {
        Self::new()
    }
}
