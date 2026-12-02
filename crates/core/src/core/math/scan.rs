//! 公式定界符扫描：把正文切成 Text / Newline / Formula 原子。
//!
//! 支持 `$...$`、`$$...$$`、`\(...\)`、`\[...\]`，`\$` 转义为字面美元符号。
//! 未配对或空公式按普通文字处理，保证整篇文档不因输入错误中断。

use super::{MathWarning, MathWarningKind};

/// 单个公式源码长度上限（字符数）。超过后回退原文并提示。
pub const MAX_FORMULA_CHARS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Atom {
    Text(char),
    Newline,
    Formula(FormulaAtom),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaAtom {
    /// 不含定界符的公式源码；公式内换行已规范化为空格。
    pub source: String,
    /// 含定界符的完整原文，解析失败时按原文回退。
    pub raw: String,
    pub display: bool,
    /// 公式内容的字节区间（不含定界符），用于错误定位。
    pub span: (usize, usize),
    /// 完整定界符区间的字节偏移。
    pub full_span: (usize, usize),
    /// 原文完整区间内非换行字符数；用于空消费主 RNG，保持随机序列。
    pub source_chars: usize,
}

#[derive(Debug, Default)]
pub struct ScanOutput {
    pub atoms: Vec<Atom>,
    pub warnings: Vec<MathWarning>,
    pub has_formula: bool,
}

/// 扫描一段文本。`math_enabled == false` 时所有字符按普通文字返回。
pub fn scan(text: &str, math_enabled: bool) -> ScanOutput {
    if !math_enabled {
        return ScanOutput {
            atoms: text
                .chars()
                .map(|c| {
                    if c == '\n' {
                        Atom::Newline
                    } else {
                        Atom::Text(c)
                    }
                })
                .collect(),
            warnings: Vec::new(),
            has_formula: false,
        };
    }

    let mut out = ScanOutput::default();
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        match bytes[i] {
            b'\n' => {
                out.atoms.push(Atom::Newline);
                i += 1;
            }
            b'\\' => {
                if i + 1 >= len {
                    push_char(&mut out, text, i);
                    i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
                    continue;
                }
                match bytes[i + 1] {
                    b'$' => {
                        out.atoms.push(Atom::Text('$'));
                        i += 2;
                    }
                    b'(' => {
                        if let Some(close) = text[i + 2..].find("\\)") {
                            let content_start = i + 2;
                            let content_end = content_start + close;
                            i = take_formula(&mut out, text, i, content_start, content_end, false);
                        } else {
                            push_char(&mut out, text, i);
                            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
                        }
                    }
                    b'[' => {
                        if let Some(close) = text[i + 2..].find("\\]") {
                            let content_start = i + 2;
                            let content_end = content_start + close;
                            i = take_formula(&mut out, text, i, content_start, content_end, true);
                        } else {
                            push_char(&mut out, text, i);
                            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
                        }
                    }
                    _ => {
                        push_char(&mut out, text, i);
                        i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
                    }
                }
            }
            b'$' => {
                if i + 1 < len && bytes[i + 1] == b'$' {
                    if let Some(close) = text[i + 2..].find("$$") {
                        let content_start = i + 2;
                        let content_end = content_start + close;
                        i = take_formula(&mut out, text, i, content_start, content_end, true);
                    } else {
                        // 未配对的 $$：第一个 $ 按普通文字，第二个 $ 下一轮再判断
                        out.atoms.push(Atom::Text('$'));
                        i += 1;
                    }
                } else if let Some(content_end) = find_inline_close(text, i + 1) {
                    i = take_formula(&mut out, text, i, i + 1, content_end, false);
                } else {
                    out.atoms.push(Atom::Text('$'));
                    i += 1;
                }
            }
            _ => {
                push_char(&mut out, text, i);
                i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            }
        }
    }

    out
}

fn push_char(out: &mut ScanOutput, text: &str, byte: usize) {
    let ch = text[byte..].chars().next().unwrap_or('\u{fffd}');
    if ch == '\n' {
        out.atoms.push(Atom::Newline);
    } else {
        out.atoms.push(Atom::Text(ch));
    }
}

/// 找到下一个未转义的 `$`（返回其字节位置）。
fn find_inline_close(text: &str, mut byte: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    while byte < bytes.len() {
        match bytes[byte] {
            b'\\' => {
                // 跳过转义字符，避免把 \$ 当作闭合定界符
                byte += 1;
                if byte < bytes.len() {
                    byte += text[byte..].chars().next().map(char::len_utf8).unwrap_or(1);
                }
            }
            b'$' => return Some(byte),
            _ => {
                byte += text[byte..].chars().next().map(char::len_utf8).unwrap_or(1);
            }
        }
    }
    None
}

/// 把 full_start..full_end 的公式写入原子；返回新的扫描位置。
fn take_formula(
    out: &mut ScanOutput,
    text: &str,
    full_start: usize,
    content_start: usize,
    content_end: usize,
    display: bool,
) -> usize {
    let full_end = if display || text[full_start..].starts_with("\\(") {
        content_end + 2
    } else {
        content_end + 1
    };

    let content = &text[content_start..content_end];
    let source = content.replace("\r\n", " ").replace(['\n', '\r'], " ");
    let source_chars = text[full_start..full_end]
        .chars()
        .filter(|c| *c != '\n')
        .count();

    if source.trim().is_empty() || content.chars().count() > MAX_FORMULA_CHARS {
        if content.chars().count() > MAX_FORMULA_CHARS {
            out.warnings.push(MathWarning::new(
                Some((content_start, content_end)),
                &source,
                MathWarningKind::TooLarge,
                format!("公式超过 {MAX_FORMULA_CHARS} 字符，已按原文渲染"),
            ));
        }
        // 空公式/超限公式：整段定界符按普通文字输出
        for ch in text[full_start..full_end].chars() {
            if ch == '\n' {
                out.atoms.push(Atom::Newline);
            } else {
                out.atoms.push(Atom::Text(ch));
            }
        }
        return full_end;
    }

    out.atoms.push(Atom::Formula(FormulaAtom {
        source,
        raw: text[full_start..full_end].to_string(),
        display,
        span: (content_start, content_end),
        full_span: (full_start, full_end),
        source_chars,
    }));
    out.has_formula = true;
    full_end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only_formula(out: &ScanOutput) -> &FormulaAtom {
        out.atoms
            .iter()
            .find_map(|a| match a {
                Atom::Formula(f) => Some(f),
                _ => None,
            })
            .expect("应找到公式")
    }

    #[test]
    fn scans_inline_formula() {
        let out = scan("设 $x^2$ 为", true);
        assert!(out.has_formula);
        let f = only_formula(&out);
        assert_eq!(f.source, "x^2");
        assert!(!f.display);
        assert!(matches!(out.atoms.first(), Some(Atom::Text('设'))));
        assert!(matches!(out.atoms.last(), Some(Atom::Text('为'))));
    }

    #[test]
    fn scans_display_formula() {
        let out = scan("$$\\frac{1}{2}$$", true);
        let f = only_formula(&out);
        assert!(f.display);
        assert_eq!(f.source, "\\frac{1}{2}");
    }

    #[test]
    fn scans_paren_and_bracket_delimiters() {
        let a = scan("\\(x\\)", true);
        assert_eq!(only_formula(&a).source, "x");
        let b = scan("\\[x\\]", true);
        assert!(only_formula(&b).display);
    }

    #[test]
    fn escaped_dollar_is_literal() {
        let out = scan("价格 \\$5", true);
        assert!(!out.has_formula);
        let text: String = out
            .atoms
            .iter()
            .filter_map(|a| match a {
                Atom::Text(c) => Some(*c),
                _ => None,
            })
            .collect();
        assert_eq!(text, "价格 $5");
    }

    #[test]
    fn unpaired_dollar_is_literal() {
        let out = scan("只有 $ 一个", true);
        assert!(!out.has_formula);
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn newline_inside_formula_becomes_space() {
        let out = scan("$x\n+ y$", true);
        let f = only_formula(&out);
        assert_eq!(f.source, "x + y");
        assert!(!out.atoms.iter().any(|a| matches!(a, Atom::Newline)));
    }

    #[test]
    fn empty_formula_is_literal() {
        let out = scan("$$$$", true);
        assert!(!out.has_formula);
        assert_eq!(out.atoms.len(), 4);
    }

    #[test]
    fn disabled_math_scans_everything_as_text() {
        let out = scan("$x^2$", false);
        assert!(!out.has_formula);
        assert!(out.atoms.iter().all(|a| !matches!(a, Atom::Formula(_))));
    }

    #[test]
    fn too_long_formula_falls_back_with_warning() {
        let src = format!("${}$", "x".repeat(MAX_FORMULA_CHARS + 1));
        let out = scan(&src, true);
        assert!(!out.has_formula);
        assert_eq!(out.warnings[0].kind, MathWarningKind::TooLarge);
    }
}
