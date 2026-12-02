//! 排版：逐字符绘制、行/字/字号高斯扰动、end_chars/start_chars 换行规则。
//!
//! 对应 Python 版 `engine_fast._layout_page` 的逻辑翻译。
//! 随机数消耗顺序保持与 Python 版一致（逐字符：行扰动 → 字号扰动 → 字距扰动），
//! 便于未来用 golden 样本做迁移验收。

use rand::Rng;
// rand 0.10 起 `random`/`random_range`/`random_bool` 等消费型方法
// 从 `Rng` 拆到扩展 trait `RngExt`，需显式引入。
use rand::RngExt;
use rand_distr::{Distribution, Normal};

use crate::core::font::FontFace;
use crate::core::math::{MathContext, MathWarning};
use crate::core::models::{Align, HandwritingParams, MiswriteMode, Paragraph, StrikeoutStyle};

/// 字体解析器函数类型别名。
pub type FontResolver<'a, 'f> = dyn Fn(&str) -> Option<&'f FontFace> + 'a;

/// 单个样式层的扰动与颜色参数。
#[derive(Debug, Clone, PartialEq)]
pub struct PerturbStyle {
    pub fill: [u8; 3],
    pub printed: bool,
    pub perturb_x_sigma: f32,
    pub perturb_y_sigma: f32,
    pub perturb_theta_sigma: f32,
}

impl PerturbStyle {
    pub fn new(fill: [u8; 3], printed: bool, px: f32, py: f32, pt: f32) -> Self {
        if printed {
            Self {
                fill,
                printed: true,
                perturb_x_sigma: 0.0,
                perturb_y_sigma: 0.0,
                perturb_theta_sigma: 0.0,
            }
        } else {
            Self {
                fill,
                printed: false,
                perturb_x_sigma: px,
                perturb_y_sigma: py,
                perturb_theta_sigma: pt,
            }
        }
    }

    pub fn is_printed(&self) -> bool {
        self.printed
            || (self.perturb_x_sigma == 0.0
                && self.perturb_y_sigma == 0.0
                && self.perturb_theta_sigma == 0.0)
    }

    pub fn matches(&self, other: &PerturbStyle) -> bool {
        self.fill == other.fill
            && self.is_printed() == other.is_printed()
            && (self.perturb_x_sigma - other.perturb_x_sigma).abs() < 1e-5
            && (self.perturb_y_sigma - other.perturb_y_sigma).abs() < 1e-5
            && (self.perturb_theta_sigma - other.perturb_theta_sigma).abs() < 1e-5
    }
}

/// 图层来源：普通文字与公式墨迹分开扰动，避免改变文字的随机序列。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Text,
    Math,
}

/// 单个样式层的掩码数据。
#[derive(Debug, Clone)]
pub struct StyledLayer {
    pub style: PerturbStyle,
    pub kind: LayerKind,
    pub mask: Vec<bool>,
}

/// 一行排版结果，包含组合掩码与各样式分层。
#[derive(Debug, Clone)]
pub struct StyledLine {
    /// 组合掩码（所有 layer 叠加，兼容已有测试与快速空判断）。
    pub mask: Option<Vec<bool>>,
    /// 相对该行绘制基线的垂直偏移。
    pub offset: f32,
    /// 该行垂直推进量；无公式时等于 line_spacing。
    pub advance: f32,
    /// 该行产生的公式提示。
    pub warnings: Vec<MathWarning>,
    /// 各样式分层。
    pub layers: Vec<StyledLayer>,
}

/// 一页排版结果，包含该页所有样式分层。
#[derive(Debug, Clone)]
pub struct StyledPage {
    pub layers: Vec<StyledLayer>,
    pub warnings: Vec<MathWarning>,
}

impl StyledPage {
    /// 合并所有图层为单一布尔掩码（用于测试或单一背景渲染）。
    pub fn to_combined_mask(&self, width: usize, height: usize) -> Vec<bool> {
        let mut mask = vec![false; width * height];
        for layer in &self.layers {
            for (idx, &b) in layer.mask.iter().enumerate() {
                if b && idx < mask.len() {
                    mask[idx] = true;
                }
            }
        }
        mask
    }

    /// 合并指定来源的图层为单一布尔掩码。
    pub fn to_combined_mask_for(&self, kind: LayerKind, width: usize, height: usize) -> Vec<bool> {
        let mut mask = vec![false; width * height];
        for layer in self.layers.iter().filter(|l| l.kind == kind) {
            for (idx, &b) in layer.mask.iter().enumerate() {
                if b && idx < mask.len() {
                    mask[idx] = true;
                }
            }
        }
        mask
    }
}

/// 一页排版结果。
pub struct LayoutResult {
    /// `width * height` 的普通文字前景掩码（逐行）。
    pub mask: Vec<bool>,
    /// 公式墨迹掩码；无公式时为空。
    pub math_mask: Vec<bool>,
    /// 本页消费的字符数（含换行符）。
    pub consumed: usize,
    /// 公式相关提示。
    pub warnings: Vec<MathWarning>,
}

/// 在掩码中画一条带厚度的线段（删除线 / 符号图形基元）。逐行 bool 掩码，越界自动忽略。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_thick_line(
    mask: &mut [bool],
    width: usize,
    height: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
) {
    let r = thickness / 2.0;
    let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let cx = x0 + (x1 - x0) * t;
        let cy = y0 + (y1 - y0) * t;
        let x_lo = (cx - r).floor() as isize;
        let x_hi = (cx + r).ceil() as isize;
        let y_lo = (cy - r).floor() as isize;
        let y_hi = (cy + r).ceil() as isize;
        for yy in y_lo..=y_hi {
            for xx in x_lo..=x_hi {
                if xx >= 0 && yy >= 0 && (xx as usize) < width && (yy as usize) < height {
                    mask[(yy as usize) * width + (xx as usize)] = true;
                }
            }
        }
    }
}

const COMMON_CHINESE_CHARS: &[char] = &[
    '的', '一', '是', '在', '了', '不', '和', '有', '大', '这', '主', '中', '人', '国', '为', '以', '我', '分', '们', '行',
    '产', '作', '本', '经', '发', '社', '工', '己', '等', '均', '部', '样', '出', '门', '家', '理', '学', '对', '里', '后',
    '小', '多', '下', '心', '然', '事', '资', '力', '么', '得', '之', '都', '平', '因', '起', '只', '没', '生', '量', '建',
    '长', '现', '前', '性', '那', '系', '各', '进', '最', '及', '外', '治', '与', '公', '向', '情', '老', '正', '路', '解',
    '问', '反', '政', '化', '无', '其', '期', '高', '强', '使', '教', '定', '重', '社', '特', '立', '体', '政', '代', '通',
    '度', '意', '见', '指', '表', '命', '战', '民', '保', '机', '关', '各', '党', '建', '议', '写', '论', '设', '合', '名',
    '同', '由', '接', '收', '改', '新', '想', '打', '放', '儿', '加', '用', '及', '那', '此', '实', '决', '求', '美', '品',
    '书', '样', '要', '治', '法', '务', '制', '度', '清', '楚', '确', '认', '真', '实', '各', '部', '委', '局', '厅', '所'
];

pub(crate) fn get_wrong_char(ch: char, rng: &mut impl Rng) -> char {
    if ch.is_ascii_uppercase() {
        let mut wrong_ch = ch;
        while wrong_ch == ch {
            wrong_ch = (b'A' + rng.random_range(0..26)) as char;
        }
        wrong_ch
    } else if ch.is_ascii_lowercase() {
        let mut wrong_ch = ch;
        while wrong_ch == ch {
            wrong_ch = (b'a' + rng.random_range(0..26)) as char;
        }
        wrong_ch
    } else if ch.is_ascii_digit() {
        let mut wrong_ch = ch;
        while wrong_ch == ch {
            wrong_ch = (b'0' + rng.random_range(0..10)) as char;
        }
        wrong_ch
    } else if ('\u{4e00}'..='\u{9fa5}').contains(&ch) {
        let mut wrong_ch = ch;
        while wrong_ch == ch {
            let idx = rng.random_range(0..COMMON_CHINESE_CHARS.len());
            wrong_ch = COMMON_CHINESE_CHARS[idx];
        }
        wrong_ch
    } else {
        ch
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_bezier_line(
    mask: &mut [bool],
    width: usize,
    height: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    waviness: f32,
    rng: &mut impl Rng,
) {
    let mx = (x0 + x1) / 2.0;
    let my = (y0 + y1) / 2.0;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = -dy / len;
    let ny = dx / len;

    let offset = if waviness <= 0.0 { 0.0 } else { rng.random_range(-waviness..=waviness) };
    let cx = mx + nx * offset;
    let cy = my + ny * offset;

    let mut prev_x = x0;
    let mut prev_y = y0;
    for step in 1..=5 {
        let t = step as f32 / 5.0;
        let mt = 1.0 - t;
        let curr_x = mt * mt * x0 + 2.0 * mt * t * cx + t * t * x1;
        let curr_y = mt * mt * y0 + 2.0 * mt * t * cy + t * t * y1;
        draw_thick_line(mask, width, height, prev_x, prev_y, curr_x, curr_y, thickness);
        prev_x = curr_x;
        prev_y = curr_y;
    }
}

/// 对错字字符绘制删除线（与可选的上方小字重写）。
/// `y_top` 为该字符的行顶坐标（同 layout_page/placed 的 y 语义），`angle` 为删除线倾角（rad）；
/// `draw_small` 为 true 时在正上方略偏右补画小一号重写（Above 模式）。
#[allow(clippy::too_many_arguments)]
fn draw_miswrite(
    mask: &mut [bool],
    width: usize,
    height: usize,
    font: &FontFace,
    wrong_ch: char,
    correct_ch: char,
    x: f32,
    y_top: f32,
    size: f32,
    angle: f32,
    draw_small: bool,
    style: StrikeoutStyle,
    rng: &mut impl Rng,
) {
    use rand::SeedableRng;
    let seed = rng.random::<u64>();
    let mut local_rng = rand::rngs::StdRng::seed_from_u64(seed);
    let rng = &mut local_rng;

    let wrong_advance = font.glyph_width(wrong_ch, size);
    let mid_x = x + wrong_advance / 2.0; // Centered on typo character
    let mid_y = y_top + font.ascent(size) * 0.45;
    
    let (ct, st) = (angle.cos(), angle.sin());
    let half_w = wrong_advance * 0.55;
    let half_h = size * 0.4;
    let thickness = (size * 0.035).max(1.5);
    let waviness = size * 0.08;

    match style {
        StrikeoutStyle::Line => {
            let rx = half_w * ct;
            let ry = half_w * st;
            draw_bezier_line(mask, width, height, mid_x - rx, mid_y - ry, mid_x + rx, mid_y + ry, thickness, waviness, rng);
        }
        StrikeoutStyle::DoubleLine => {
            let rx = half_w * ct;
            let ry = half_w * st;
            
            // Draw top parallel line
            let offset_y = size * 0.1;
            draw_bezier_line(mask, width, height, mid_x - rx, mid_y - ry - offset_y, mid_x + rx, mid_y + ry - offset_y, thickness, waviness, rng);
            // Draw bottom parallel line
            draw_bezier_line(mask, width, height, mid_x - rx, mid_y - ry + offset_y, mid_x + rx, mid_y + ry + offset_y, thickness, waviness, rng);
        }
        StrikeoutStyle::Slash => {
            // Draw single diagonal slash
            let x0 = mid_x + half_w * 0.7;
            let y0 = mid_y - half_h;
            let x1 = mid_x - half_w * 0.7;
            let y1 = mid_y + half_h;
            draw_bezier_line(mask, width, height, x0, y0, x1, y1, thickness, waviness, rng);
        }
        StrikeoutStyle::Cross => {
            // Diagonal line 1
            let x0_1 = mid_x - half_w * 0.7;
            let y0_1 = mid_y - half_h;
            let x1_1 = mid_x + half_w * 0.7;
            let y1_1 = mid_y + half_h;
            draw_bezier_line(mask, width, height, x0_1, y0_1, x1_1, y1_1, thickness, waviness, rng);
            
            // Diagonal line 2
            let x0_2 = mid_x + half_w * 0.7;
            let y0_2 = mid_y - half_h;
            let x1_2 = mid_x - half_w * 0.7;
            let y1_2 = mid_y + half_h;
            draw_bezier_line(mask, width, height, x0_2, y0_2, x1_2, y1_2, thickness, waviness, rng);
        }
    }

    if draw_small {
        // Rewrite height adjusted closer to y_top with slight random perturbation
        let small = (size * 0.6).max(1.0);
        let rx_offset = rng.random_range(-size * 0.03..=size * 0.03);
        let ry_offset = rng.random_range(-size * 0.03..=size * 0.03);
        let small_x = x + wrong_advance * 0.45 + rx_offset;
        let small_baseline =
            (y_top - size * 0.45 + font.ascent(small) + ry_offset).max(font.ascent(small));
        font.rasterize(
            correct_ch,
            small,
            small_x,
            small_baseline,
            mask,
            width,
            height,
        );
    }
}

/// 排版一页文字，返回前景掩码与本页消费的字符数。
///
/// 坐标约定：`y` 为行**顶部**坐标（与 Python 版 `_layout_page` 一致），
/// 光栅化时通过 `ascent` 换算为基线坐标。
pub fn layout_page(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    text: &str,
    start: usize,
    width: usize,
    height: usize,
) -> LayoutResult {
    layout_text(params, font, rng, text, start, width, height, false)
}

/// 泛化排版：在任意 `width × height` 画布内排版文字（对应 Python 版
/// `_layout_text`）。页面路径传背景尺寸；区域路径传框选矩形宽高并置
/// `force_first_line = true`——矩形再矮也至少排一行，否则矮区域一个字都画不出。
#[allow(clippy::too_many_arguments)]
pub fn layout_text(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    text: &str,
    start: usize,
    width: usize,
    height: usize,
    force_first_line: bool,
) -> LayoutResult {
    if !params.math_enabled {
        return layout_text_plain(
            params,
            font,
            rng,
            text,
            start,
            width,
            height,
            force_first_line,
        );
    }
    let scanned = crate::core::math::scan::scan(text, true);
    if !scanned.has_formula {
        return layout_text_plain(
            params,
            font,
            rng,
            text,
            start,
            width,
            height,
            force_first_line,
        );
    }
    layout_text_math(
        params,
        font,
        rng,
        start,
        width,
        height,
        force_first_line,
        &scanned,
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_text_plain(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    text: &str,
    start: usize,
    width: usize,
    height: usize,
    force_first_line: bool,
) -> LayoutResult {
    let width_f = width as f32;
    let mut mask = vec![false; width * height];

    let chars: Vec<char> = text.chars().collect();
    if start >= chars.len() {
        // 纯背景预览（无文字）时不加载字体也合法：这里 font 由调用方提供，
        // 直接返回空掩码即可
        return LayoutResult {
            mask,
            math_mask: Vec::new(),
            consumed: start,
            warnings: Vec::new(),
        };
    }
    let text_len = chars.len();
    let line_spacing = params.total_line_spacing();
    let end_chars = params.end_chars.as_str();
    let start_chars = params.start_chars.as_str();

    let normal_line = Normal::new(0.0, f64::from(params.line_spacing_sigma)).unwrap();
    let normal_word = Normal::new(0.0, f64::from(params.word_spacing_sigma)).unwrap();
    let normal_font = Normal::new(0.0, f64::from(params.font_size_sigma)).unwrap();
    let normal_strike = Normal::new(0.0, 0.15).unwrap();

    let mut i = start;
    let mut y = if force_first_line {
        if height as f32 > params.font_size * 1.8 || params.top_margin > 0.0 {
            params.top_margin
        } else {
            ((height as f32 - params.font_size) / 2.0).max(0.0)
        }
    } else {
        params.first_line_y()
    };
    let mut first_line = true;

    while y <= height as f32 - params.bottom_margin - params.font_size
        || (force_first_line && first_line)
    {
        first_line = false;
        let mut x = params.left_margin;
        let line_start_i = i;
        loop {
            if i >= text_len {
                return LayoutResult {
                    mask,
                    math_mask: Vec::new(),
                    consumed: i,
                    warnings: Vec::new(),
                };
            }
            let ch = chars[i];
            if ch == '\n' {
                i += 1;
                break;
            }
            // 换行规则：末尾禁止字符 / 行首禁止字符（与 Python 版一致）
            // 保护：必须至少放置了一个字符后，才允许根据边距或禁止字符换行，避免行首直接 break 导致死循环
            if i > line_start_i {
                if x > width_f - params.right_margin - 2.0 * params.font_size
                    && start_chars.contains(ch)
                {
                    break;
                }
                if x > width_f - params.right_margin - params.font_size && !end_chars.contains(ch) {
                    break;
                }
            }

            // 行纵向扰动（每字符独立，与 Python 版 rand.gauss 顺序一致）
            let yj = y + normal_line.sample(rng) as f32;

            // 字号扰动
            let mut size = params.font_size;
            if params.font_size_sigma > 0.0 {
                size = (params.font_size + normal_font.sample(rng) as f32).round().max(0.0);
            }
            let size = size.max(1.0);

            let word_noise = normal_word.sample(rng) as f32;

            // 写错字模拟：判定只影响渲染，不参与换行；rate=0 时不消耗 RNG（零回归）
            let mut is_miswrite = false;
            let mut wrong_ch = ch;
            let mut angle = 0.0;
            if params.miswrite_rate > 0.0 && rng.random_bool(f64::from(params.miswrite_rate)) {
                is_miswrite = true;
                wrong_ch = get_wrong_char(ch, rng);
                angle = normal_strike.sample(rng) as f32;
            }

            let offset = font.glyph_width(wrong_ch, size);
            let baseline_y = yj + font.ascent(size);
            font.rasterize(
                wrong_ch,
                size,
                x.round(),
                baseline_y,
                &mut mask,
                width,
                height,
            );

            let char_x = x;
            x += params.word_spacing + offset + word_noise;

            i += 1;

            if is_miswrite {
                match params.miswrite_rewrite_mode {
                    MiswriteMode::Above => {
                        draw_miswrite(&mut mask, width, height, font, wrong_ch, ch, char_x, yj, size, angle, true, params.miswrite_strikeout_style, rng);
                    }
                    MiswriteMode::Rewrite => {
                        draw_miswrite(&mut mask, width, height, font, wrong_ch, ch, char_x, yj, size, angle, false, params.miswrite_strikeout_style, rng);
                        font.rasterize(ch, size, x.round(), baseline_y, &mut mask, width, height);
                        x += font.glyph_width(ch, size) + params.word_spacing;
                    }
                }
            }

            if i >= text_len {
                return LayoutResult {
                    mask,
                    math_mask: Vec::new(),
                    consumed: i,
                    warnings: Vec::new(),
                };
            }
        }
        if i == line_start_i && i < text_len {
            i += 1;
        }
        y += line_spacing;
    }
    LayoutResult {
        mask,
        math_mask: Vec::new(),
        consumed: i,
        warnings: Vec::new(),
    }
}

fn formula_line_advance(raw_h: f32, scale: f32, line_spacing: f32, font_size: f32) -> f32 {
    raw_h * scale + (line_spacing - font_size).max(0.0)
}

fn atom_char_len(atom: &crate::core::math::scan::Atom) -> usize {
    match atom {
        crate::core::math::scan::Atom::Text(_) | crate::core::math::scan::Atom::Newline => 1,
        crate::core::math::scan::Atom::Formula(f) => f.source_chars,
    }
}

/// 空消费一次主 RNG，顺序与逐字符排版一致；用于公式区间保持随机序列。
fn consume_text_rng(
    params: &HandwritingParams,
    rng: &mut impl Rng,
    normal_line: &Normal<f64>,
    normal_word: &Normal<f64>,
    normal_font: &Normal<f64>,
    normal_strike: &Normal<f64>,
) {
    let _ = normal_line.sample(rng);
    if params.font_size_sigma > 0.0 {
        let _ = normal_font.sample(rng);
    }
    let _ = normal_word.sample(rng);
    if params.miswrite_rate > 0.0 && rng.random_bool(f64::from(params.miswrite_rate)) {
        let _ = normal_strike.sample(rng);
    }
}

#[allow(clippy::too_many_arguments)]
fn place_text_char(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    ch: char,
    x: &mut f32,
    y: f32,
    mask: &mut [bool],
    width: usize,
    height: usize,
    normal_line: &Normal<f64>,
    normal_word: &Normal<f64>,
    normal_font: &Normal<f64>,
    normal_strike: &Normal<f64>,
) {
    let yj = y + normal_line.sample(rng) as f32;
    let mut size = params.font_size;
    if params.font_size_sigma > 0.0 {
        size = (params.font_size + normal_font.sample(rng) as f32)
            .round()
            .max(0.0);
    }
    let size = size.max(1.0);
    let word_noise = normal_word.sample(rng) as f32;

    let mut is_miswrite = false;
    let mut wrong_ch = ch;
    let mut angle = 0.0;
    if params.miswrite_rate > 0.0 && rng.random_bool(f64::from(params.miswrite_rate)) {
        is_miswrite = true;
        wrong_ch = get_wrong_char(ch, rng);
        angle = normal_strike.sample(rng) as f32;
    }

    let offset = font.glyph_width(wrong_ch, size);
    let baseline_y = yj + font.ascent(size);
    font.rasterize(wrong_ch, size, x.round(), baseline_y, mask, width, height);

    let char_x = *x;
    *x += params.word_spacing + offset + word_noise;

    if is_miswrite {
        match params.miswrite_rewrite_mode {
            MiswriteMode::Above => {
                draw_miswrite(
                    mask,
                    width,
                    height,
                    font,
                    wrong_ch,
                    ch,
                    char_x,
                    yj,
                    size,
                    angle,
                    true,
                    params.miswrite_strikeout_style,
                    rng,
                );
            }
            MiswriteMode::Rewrite => {
                draw_miswrite(
                    mask,
                    width,
                    height,
                    font,
                    wrong_ch,
                    ch,
                    char_x,
                    yj,
                    size,
                    angle,
                    false,
                    params.miswrite_strikeout_style,
                    rng,
                );
                font.rasterize(ch, size, x.round(), baseline_y, mask, width, height);
                *x += font.glyph_width(ch, size) + params.word_spacing;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn place_raw_text(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    raw: &str,
    x: &mut f32,
    y: f32,
    mask: &mut [bool],
    width: usize,
    height: usize,
    normal_line: &Normal<f64>,
    normal_word: &Normal<f64>,
    normal_font: &Normal<f64>,
    normal_strike: &Normal<f64>,
) {
    for ch in raw.chars() {
        if ch == '\n' {
            continue;
        }
        place_text_char(
            params,
            font,
            rng,
            ch,
            x,
            y,
            mask,
            width,
            height,
            normal_line,
            normal_word,
            normal_font,
            normal_strike,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_text_math(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    start: usize,
    width: usize,
    height: usize,
    force_first_line: bool,
    scanned: &crate::core::math::scan::ScanOutput,
) -> LayoutResult {
    use crate::core::math::scan::Atom;
    use crate::core::math::{formula, raster};

    let width_f = width as f32;
    let height_f = height as f32;
    let mut mask = vec![false; width * height];
    let mut math_mask = vec![false; width * height];
    let mut warnings = scanned.warnings.clone();
    let line_spacing = params.total_line_spacing();
    let end_chars = params.end_chars.as_str();
    let start_chars = params.start_chars.as_str();

    let normal_line = Normal::new(0.0, f64::from(params.line_spacing_sigma)).unwrap();
    let normal_word = Normal::new(0.0, f64::from(params.word_spacing_sigma)).unwrap();
    let normal_font = Normal::new(0.0, f64::from(params.font_size_sigma)).unwrap();
    let normal_strike = Normal::new(0.0, 0.15).unwrap();

    // 把字符索引 start 映射到 atom 边界；公式不可拆分，落在公式内部时从公式之后开始。
    let mut atom_idx = 0usize;
    let mut consumed_chars = 0usize;
    while atom_idx < scanned.atoms.len() && consumed_chars < start {
        consumed_chars += atom_char_len(&scanned.atoms[atom_idx]);
        atom_idx += 1;
    }
    let mut i = consumed_chars;

    let mut y = if force_first_line {
        if height_f > params.font_size * 1.8 || params.top_margin > 0.0 {
            params.top_margin
        } else {
            ((height_f - params.font_size) / 2.0).max(0.0)
        }
    } else {
        params.first_line_y()
    };
    let mut first_line = true;
    let mut math_ctx = MathContext::with_style(params.math_symbol_style);

    while y <= height_f - params.bottom_margin - params.font_size
        || (force_first_line && first_line)
    {
        first_line = false;
        let mut x = params.left_margin;
        let line_start_atom = atom_idx;
        let mut line_has_content = false;
        let mut line_advance = line_spacing;

        loop {
            let Some(atom) = scanned.atoms.get(atom_idx) else {
                return LayoutResult {
                    mask,
                    math_mask,
                    consumed: i,
                    warnings,
                };
            };
            match atom {
                Atom::Newline => {
                    atom_idx += 1;
                    i += 1;
                    break;
                }
                Atom::Text(ch) => {
                    if line_has_content {
                        if x > width_f - params.right_margin - 2.0 * params.font_size
                            && start_chars.contains(*ch)
                        {
                            break;
                        }
                        if x > width_f - params.right_margin - params.font_size
                            && !end_chars.contains(*ch)
                        {
                            break;
                        }
                    }
                    place_text_char(
                        params,
                        font,
                        rng,
                        *ch,
                        &mut x,
                        y,
                        &mut mask,
                        width,
                        height,
                        &normal_line,
                        &normal_word,
                        &normal_font,
                        &normal_strike,
                    );
                    line_has_content = true;
                    atom_idx += 1;
                    i += 1;
                }
                Atom::Formula(f) => {
                    // 保持开关公式前后的主 RNG 序列一致。
                    for _ in 0..f.source_chars {
                        consume_text_rng(
                            params,
                            rng,
                            &normal_line,
                            &normal_word,
                            &normal_font,
                            &normal_strike,
                        );
                    }

                    let layout = match formula::layout_formula(
                        &f.source,
                        f.display,
                        font,
                        &params.font_path,
                        &mut math_ctx,
                    ) {
                        Ok(layout) => layout,
                        Err(mut warning) => {
                            warning.span = warning.span.or(Some(f.span));
                            warnings.push(warning);
                            // 解析失败：按完整原文（含定界符）回退
                            place_raw_text(
                                params,
                                font,
                                rng,
                                &f.raw,
                                &mut x,
                                y,
                                &mut mask,
                                width,
                                height,
                                &normal_line,
                                &normal_word,
                                &normal_font,
                                &normal_strike,
                            );
                            line_has_content = true;
                            atom_idx += 1;
                            i += f.source_chars.max(1);
                            continue;
                        }
                    };

                    let fsize = params.font_size;
                    let raw_w = layout.list.width as f32 * fsize;
                    let raw_h = (layout.list.height + layout.list.depth) as f32 * fsize;

                    if f.display {
                        if line_has_content {
                            // 独立公式必须从新行开始；当前行结束，下一轮再排公式。
                            break;
                        }
                        let avail_w = (width_f - params.left_margin - params.right_margin).max(1.0);
                        let avail_h =
                            (height_f - y - params.bottom_margin - params.font_size).max(1.0);
                        let scale = (avail_w / raw_w.max(1.0))
                            .min(avail_h / raw_h.max(1.0))
                            .min(1.0);
                        if scale < 0.5 {
                            warnings.push(MathWarning::new(
                                Some(f.span),
                                &f.source,
                                crate::core::math::MathWarningKind::Scaled,
                                "独立公式超出可用区域，已回退原文".to_string(),
                            ));
                            place_raw_text(
                                params,
                                font,
                                rng,
                                &f.raw,
                                &mut x,
                                y,
                                &mut mask,
                                width,
                                height,
                                &normal_line,
                                &normal_word,
                                &normal_font,
                                &normal_strike,
                            );
                        } else {
                            if scale < 0.999 {
                                warnings.push(MathWarning::new(
                                    Some(f.span),
                                    &f.source,
                                    crate::core::math::MathWarningKind::Scaled,
                                    format!("公式已缩放至 {:.0}%", scale * 100.0),
                                ));
                            }
                            let origin_x =
                                ((width_f - raw_w * scale) / 2.0).max(params.left_margin);
                            let baseline = y + font.ascent(fsize);
                            raster::render_formula(
                                &layout,
                                raster::Placement {
                                    origin_x,
                                    baseline_y: baseline,
                                    font_size: fsize,
                                    scale,
                                },
                                font,
                                &math_ctx,
                                &mut math_mask,
                                width,
                                height,
                                &f.source,
                                Some(f.span),
                                &mut warnings,
                            );
                            line_advance = line_advance.max(formula_line_advance(
                                raw_h,
                                scale,
                                line_spacing,
                                params.font_size,
                            ));
                        }
                        atom_idx += 1;
                        i += f.source_chars.max(1);
                        break;
                    }

                    if line_has_content && x + raw_w > width_f - params.right_margin {
                        break;
                    }
                    let avail_w = (width_f - params.right_margin - x).max(1.0);
                    let avail_h = (height_f - y - params.bottom_margin - params.font_size).max(1.0);
                    let scale = (avail_w / raw_w.max(1.0))
                        .min(avail_h / raw_h.max(1.0))
                        .min(1.0);
                    if scale < 0.5 {
                        warnings.push(MathWarning::new(
                            Some(f.span),
                            &f.source,
                            crate::core::math::MathWarningKind::Scaled,
                            "行内公式超出可用区域，已回退原文".to_string(),
                        ));
                        place_raw_text(
                            params,
                            font,
                            rng,
                            &f.raw,
                            &mut x,
                            y,
                            &mut mask,
                            width,
                            height,
                            &normal_line,
                            &normal_word,
                            &normal_font,
                            &normal_strike,
                        );
                    } else {
                        if scale < 0.999 {
                            warnings.push(MathWarning::new(
                                Some(f.span),
                                &f.source,
                                crate::core::math::MathWarningKind::Scaled,
                                format!("公式已缩放至 {:.0}%", scale * 100.0),
                            ));
                        }
                        let baseline = y + font.ascent(fsize);
                        raster::render_formula(
                            &layout,
                            raster::Placement {
                                origin_x: x,
                                baseline_y: baseline,
                                font_size: fsize,
                                scale,
                            },
                            font,
                            &math_ctx,
                            &mut math_mask,
                            width,
                            height,
                            &f.source,
                            Some(f.span),
                            &mut warnings,
                        );
                        x += raw_w * scale + params.word_spacing;
                        line_advance = line_advance.max(formula_line_advance(
                                raw_h,
                                scale,
                                line_spacing,
                                params.font_size,
                            ));
                    }
                    line_has_content = true;
                    atom_idx += 1;
                    i += f.source_chars.max(1);
                }
            }
        }

        if atom_idx == line_start_atom && atom_idx < scanned.atoms.len() {
            // 防御：行首没有任何进展时强制消费一个 atom，避免死循环。
            let len = atom_char_len(&scanned.atoms[atom_idx]);
            atom_idx += 1;
            i += len;
        }
        y += line_advance.max(line_spacing);
    }

    LayoutResult {
        mask,
        math_mask,
        consumed: i,
        warnings,
    }
}

/// 行带分组：把行聚合 bool 数组按连续段分组，返回 [start, end) 列表。
fn split_text_rows(rows: &[bool]) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, &v) in rows.iter().enumerate() {
        if v && start.is_none() {
            start = Some(idx);
        } else if !v && start.is_some() {
            groups.push((start.unwrap(), idx));
            start = None;
        }
    }
    if let Some(s) = start {
        groups.push((s, rows.len()));
    }
    groups
}

/// 渲染单个段落（分层样式支持），返回逐行 `StyledLine`。
pub fn layout_paragraph_styled<'f>(
    params: &HandwritingParams,
    default_font: &'f FontFace,
    font_resolver: Option<&FontResolver<'_, 'f>>,
    rng: &mut impl Rng,
    paragraph: &Paragraph,
    width: usize,
) -> Vec<StyledLine> {

    let width_f = width as f32;
    // 段落画布高度由调用方按内容决定；这里不限制公式高度缩放。
    let height_f = f32::INFINITY;
    let line_spacing = params.total_line_spacing();
    let end_chars = params.end_chars.as_str();
    let start_chars = params.start_chars.as_str();

    let effective_runs = paragraph.effective_runs();

    struct ResolvedChar<'a> {
        ch: Option<char>,
        formula: Option<crate::core::math::scan::FormulaAtom>,
        font: &'a FontFace,
        font_path: String,
        font_size: f32,
        style: PerturbStyle,
        word_spacing: f32,
        word_spacing_sigma: f32,
        line_spacing_sigma: f32,
        font_size_sigma: f32,
        miswrite_rate: f32,
        miswrite_strikeout_style: StrikeoutStyle,
    }

    let mut resolved_chars: Vec<ResolvedChar> = Vec::new();
    let mut math_warnings = Vec::new();

    for run in &effective_runs {
        let style = &run.style;
        let role = params.roles.iter().find(|r| r.id == style.role_id);

        let is_printed = style.printed || role.is_some_and(|r| r.printed) || style.role_id == 1;
        let font_size = style
            .font_size
            .or_else(|| role.and_then(|r| r.font_size))
            .unwrap_or(params.font_size);
        let font_path = style
            .font_path
            .as_deref()
            .filter(|p| !p.is_empty())
            .or_else(|| role.map(|r| r.font_path.as_str()).filter(|p| !p.is_empty()))
            .unwrap_or(&params.font_path);
        let font = if let Some(resolver) = font_resolver {
            resolver(font_path).unwrap_or(default_font)
        } else {
            default_font
        };
        let fill = style
            .fill
            .or_else(|| role.and_then(|r| r.fill))
            .unwrap_or(params.fill);
        let word_spacing = role
            .and_then(|r| r.word_spacing)
            .unwrap_or(params.word_spacing);

        let (
            word_spacing_sigma,
            line_spacing_sigma,
            font_size_sigma,
            perturb_x_sigma,
            perturb_y_sigma,
            perturb_theta_sigma,
            miswrite_rate,
            miswrite_strikeout_style,
        ) = if is_printed {
            (
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                role.and_then(|r| r.miswrite_strikeout_style)
                    .unwrap_or(params.miswrite_strikeout_style),
            )
        } else {
            (
                role.and_then(|r| r.word_spacing_sigma)
                    .unwrap_or(params.word_spacing_sigma),
                role.and_then(|r| r.line_spacing_sigma)
                    .unwrap_or(params.line_spacing_sigma),
                role.and_then(|r| r.font_size_sigma)
                    .unwrap_or(params.font_size_sigma),
                role.and_then(|r| r.perturb_x_sigma)
                    .unwrap_or(params.perturb_x_sigma),
                role.and_then(|r| r.perturb_y_sigma)
                    .unwrap_or(params.perturb_y_sigma),
                role.and_then(|r| r.perturb_theta_sigma)
                    .unwrap_or(params.perturb_theta_sigma),
                role.and_then(|r| r.miswrite_rate)
                    .unwrap_or(params.miswrite_rate),
                role.and_then(|r| r.miswrite_strikeout_style)
                    .unwrap_or(params.miswrite_strikeout_style),
            )
        };

        let perturb_style = PerturbStyle::new(
            fill,
            is_printed,
            perturb_x_sigma,
            perturb_y_sigma,
            perturb_theta_sigma,
        );

        let scanned = crate::core::math::scan::scan(&run.text, params.math_enabled);
        math_warnings.extend(scanned.warnings);
        for atom in scanned.atoms {
            let (ch, formula) = match atom {
                crate::core::math::scan::Atom::Text(ch) => (Some(ch), None),
                crate::core::math::scan::Atom::Newline => (Some('\n'), None),
                crate::core::math::scan::Atom::Formula(f) => (None, Some(f)),
            };
            resolved_chars.push(ResolvedChar {
                ch,
                formula,
                font,
                font_path: font_path.to_string(),
                font_size,
                style: perturb_style.clone(),
                word_spacing,
                word_spacing_sigma,
                line_spacing_sigma,
                font_size_sigma,
                miswrite_rate,
                miswrite_strikeout_style,
            });
        }
    }

    if resolved_chars.is_empty() || width == 0 {
        return Vec::new();
    }

    let text_len = resolved_chars.len();
    let normal_strike = Normal::new(0.0, 0.15).unwrap();

    struct Placed<'a> {
        ch: char,
        correct_ch: char,
        font: &'a FontFace,
        x: f32,
        y: f32,
        size: f32,
        line: usize,
        miswrite: bool,
        angle: f32,
        rewrite_x: f32,
        style: PerturbStyle,
        strikeout_style: StrikeoutStyle,
    }

    struct PlacedFormula<'a> {
        layout: crate::core::math::formula::FormulaLayout,
        origin_x: f32,
        baseline_y: f32,
        size: f32,
        scale: f32,
        width: f32,
        line: usize,
        display: bool,
        style: PerturbStyle,
        font: &'a FontFace,
        source: String,
        span: (usize, usize),
    }

    let mut placed: Vec<Placed> = Vec::new();
    let mut placed_formulas: Vec<PlacedFormula> = Vec::new();
    let mut line_x_ends: Vec<f32> = Vec::new();
    let mut line_ys: Vec<f32> = Vec::new();
    let mut line_advances: Vec<f32> = Vec::new();
    let mut display_lines: Vec<bool> = Vec::new();
    let mut i = 0;
    let mut y = line_spacing - params.font_size;
    let mut math_ctx = MathContext::with_style(params.math_symbol_style);

    #[allow(clippy::too_many_arguments)]
    fn place_text_char<'a, R: Rng>(
        params: &HandwritingParams,
        normal_strike: &Normal<f64>,
        rng: &mut R,
        sc: &ResolvedChar<'a>,
        placed: &mut Vec<Placed<'a>>,
        ch: char,
        x: &mut f32,
        y: f32,
        line: usize,
    ) {
        let yj = if sc.line_spacing_sigma > 0.0 {
            let dist = Normal::new(0.0, f64::from(sc.line_spacing_sigma)).unwrap();
            y + dist.sample(rng) as f32
        } else {
            y
        };

        let mut size = sc.font_size;
        if sc.font_size_sigma > 0.0 {
            let dist = Normal::new(0.0, f64::from(sc.font_size_sigma)).unwrap();
            size = (sc.font_size + dist.sample(rng) as f32).round().max(0.0);
        }
        let size = size.max(1.0);

        let word_noise = if sc.word_spacing_sigma > 0.0 {
            let dist = Normal::new(0.0, f64::from(sc.word_spacing_sigma)).unwrap();
            dist.sample(rng) as f32
        } else {
            0.0
        };

        let mut is_miswrite = false;
        let mut wrong_ch = ch;
        let mut angle = 0.0;
        if sc.miswrite_rate > 0.0 && rng.random_bool(f64::from(sc.miswrite_rate)) {
            is_miswrite = true;
            wrong_ch = get_wrong_char(ch, rng);
            angle = normal_strike.sample(rng) as f32;
        }

        let offset = sc.font.glyph_width(wrong_ch, size);
        let mut rewrite_x = 0.0;
        let x_next = *x + sc.word_spacing + offset + word_noise;

        if is_miswrite && params.miswrite_rewrite_mode == MiswriteMode::Rewrite {
            rewrite_x = x_next;
        }

        placed.push(Placed {
            ch: wrong_ch,
            correct_ch: ch,
            font: sc.font,
            x: *x,
            y: yj,
            size,
            line,
            miswrite: is_miswrite,
            angle,
            rewrite_x,
            style: sc.style.clone(),
            strikeout_style: sc.miswrite_strikeout_style,
        });

        *x = x_next;

        if is_miswrite && params.miswrite_rewrite_mode == MiswriteMode::Rewrite {
            *x += sc.font.glyph_width(ch, size) + sc.word_spacing;
        }
    }

    while i < text_len {
        line_ys.push(y);
        line_advances.push(line_spacing);
        display_lines.push(false);
        let line_idx = line_ys.len() - 1;
        let mut x = params.left_margin
            + (if i == 0 {
                paragraph.first_line_indent
            } else {
                0.0
            });
        let line_start_i = i;
        while i < text_len {
            let sc = &resolved_chars[i];
            let Some(ch) = sc.ch else {
                let f = sc.formula.as_ref().unwrap();
                let fsize = sc.font_size;
                let layout = match crate::core::math::formula::layout_formula(
                    &f.source,
                    f.display,
                    sc.font,
                    &sc.font_path,
                    &mut math_ctx,
                ) {
                    Ok(layout) => layout,
                    Err(mut warning) => {
                        warning.span = warning.span.or(Some(f.span));
                        math_warnings.push(warning);
                        for raw_ch in f.raw.chars() {
                            if raw_ch == '\n' {
                                continue;
                            }
                            place_text_char(
                                params,
                                &normal_strike,
                                rng,
                                sc,
                                &mut placed,
                                raw_ch,
                                &mut x,
                                y,
                                line_idx,
                            );
                        }
                        i += f.source_chars.max(1);
                        continue;
                    }
                };

                let raw_w = layout.list.width as f32 * fsize;
                let raw_h = (layout.list.height + layout.list.depth) as f32 * fsize;
                let avail_w = (width_f - params.right_margin - x).max(1.0);
                let avail_h = (height_f - y - params.bottom_margin - params.font_size).max(1.0);
                let scale = if f.display {
                    let w = (width_f - params.left_margin - params.right_margin).max(1.0);
                    (w / raw_w.max(1.0)).min(avail_h / raw_h.max(1.0)).min(1.0)
                } else {
                    (avail_w / raw_w.max(1.0))
                        .min(avail_h / raw_h.max(1.0))
                        .min(1.0)
                };

                if f.display && i > line_start_i {
                    break;
                }

                if scale < 0.5 {
                    math_warnings.push(MathWarning::new(
                        Some(f.span),
                        &f.source,
                        crate::core::math::MathWarningKind::Scaled,
                        "公式超出可用区域，已回退原文".to_string(),
                    ));
                    for raw_ch in f.raw.chars() {
                        if raw_ch == '\n' {
                            continue;
                        }
                        place_text_char(
                            params,
                            &normal_strike,
                            rng,
                            sc,
                            &mut placed,
                            raw_ch,
                            &mut x,
                            y,
                            line_idx,
                        );
                    }
                    i += f.source_chars.max(1);
                    continue;
                }

                if scale < 0.999 {
                    math_warnings.push(MathWarning::new(
                        Some(f.span),
                        &f.source,
                        crate::core::math::MathWarningKind::Scaled,
                        format!("公式已缩放至 {:.0}%", scale * 100.0),
                    ));
                }

                // 保持开关公式前后的主 RNG 序列一致。
                if sc.line_spacing_sigma > 0.0 {
                    let _ = Normal::new(0.0, f64::from(sc.line_spacing_sigma))
                        .unwrap()
                        .sample(rng);
                }
                if sc.font_size_sigma > 0.0 {
                    let _ = Normal::new(0.0, f64::from(sc.font_size_sigma))
                        .unwrap()
                        .sample(rng);
                }
                if sc.word_spacing_sigma > 0.0 {
                    let _ = Normal::new(0.0, f64::from(sc.word_spacing_sigma))
                        .unwrap()
                        .sample(rng);
                }
                if sc.miswrite_rate > 0.0 && rng.random_bool(f64::from(sc.miswrite_rate)) {
                    let _ = normal_strike.sample(rng);
                }

                let origin_x = if f.display {
                    ((width_f - raw_w * scale) / 2.0).max(params.left_margin)
                } else {
                    x
                };
                placed_formulas.push(PlacedFormula {
                    layout,
                    origin_x,
                    baseline_y: y + sc.font.ascent(fsize),
                    size: fsize,
                    scale,
                    width: raw_w * scale,
                    line: line_idx,
                    display: f.display,
                    style: sc.style.clone(),
                    font: sc.font,
                    source: f.source.clone(),
                    span: f.span,
                });
                if f.display {
                    display_lines[line_idx] = true;
                    line_advances[line_idx] =
                        line_advances[line_idx].max(formula_line_advance(
                            raw_h,
                            scale,
                            line_spacing,
                            params.font_size,
                        ));
                } else {
                    x += raw_w * scale + sc.word_spacing;
                    line_advances[line_idx] =
                        line_advances[line_idx].max(formula_line_advance(
                            raw_h,
                            scale,
                            line_spacing,
                            params.font_size,
                        ));
                }
                i += f.source_chars.max(1);
                if f.display {
                    break;
                }
                continue;
            };

            if ch == '\n' {
                i += 1;
                break;
            }
            // 换行规则：当前行必须至少放置了 1 个字符后，才允许根据边距或禁止字符换行，避免行首直接 break 导致死循环
            if i > line_start_i {
                if x > width_f - params.right_margin - 2.0 * sc.font_size
                    && start_chars.contains(ch)
                {
                    break;
                }
                if x > width_f - params.right_margin - sc.font_size && !end_chars.contains(ch) {
                    break;
                }
            }

            place_text_char(
                params,
                &normal_strike,
                rng,
                sc,
                &mut placed,
                ch,
                &mut x,
                y,
                line_idx,
            );
            i += 1;
        }
        if i == line_start_i {
            i += 1;
        }
        line_x_ends.push(x);
        y += line_advances[line_idx].max(line_spacing);
    }

    if line_ys.is_empty() {
        return Vec::new();
    }

    // 右对齐：按每行逻辑宽度平移到右边距；独立公式始终居中，不参与右移。
    let shifts: Option<Vec<f32>> = if paragraph.align == Align::Right {
        let right_x = width_f - params.right_margin;
        Some(
            line_x_ends
                .iter()
                .enumerate()
                .map(|(li, xe)| {
                    if display_lines.get(li).copied().unwrap_or(false) {
                        0.0
                    } else {
                        right_x - xe
                    }
                })
                .collect(),
        )
    } else {
        None
    };

    // 居中：按行计算中心偏移；独立公式已居中，不再二次平移。
    let center_shifts: Option<Vec<f32>> = if paragraph.align == Align::Center {
        let mut min_x = vec![f32::MAX; line_ys.len()];
        let mut max_x = vec![f32::MIN; line_ys.len()];
        for item in &placed {
            let w = item.font.glyph_width(item.ch, item.size);
            min_x[item.line] = min_x[item.line].min(item.x);
            let mut right_w = item.x + w;
            if item.miswrite && params.miswrite_rewrite_mode == MiswriteMode::Rewrite {
                let rw = item.font.glyph_width(item.correct_ch, item.size);
                right_w = right_w.max(item.rewrite_x + rw);
            }
            max_x[item.line] = max_x[item.line].max(right_w);
        }
        for item in &placed_formulas {
            min_x[item.line] = min_x[item.line].min(item.origin_x);
            max_x[item.line] = max_x[item.line].max(item.origin_x + item.width);
        }
        Some(
            (0..line_ys.len())
                .map(|li| {
                    if display_lines.get(li).copied().unwrap_or(false) || min_x[li] > max_x[li] {
                        0.0
                    } else {
                        (width_f - (max_x[li] - min_x[li])) / 2.0 - min_x[li]
                    }
                })
                .collect(),
        )
    } else {
        None
    };

    // 阶段二：按段落实际高度创建画布并绘制
    let canvas_h =
        (y + params.font_size + 4.0 * params.line_spacing_sigma + 4.0).max(1.0) as usize;

    let mut unique_styles: Vec<PerturbStyle> = Vec::new();
    for item in &placed {
        if !unique_styles.iter().any(|s| s.matches(&item.style)) {
            unique_styles.push(item.style.clone());
        }
    }
    for item in &placed_formulas {
        if !unique_styles.iter().any(|s| s.matches(&item.style)) {
            unique_styles.push(item.style.clone());
        }
    }

    let mut style_masks: Vec<Vec<bool>> = vec![vec![false; width * canvas_h]; unique_styles.len()];
    let mut math_style_masks: Vec<Vec<bool>> =
        vec![vec![false; width * canvas_h]; unique_styles.len()];

    for item in &placed {
        let shift = match (&shifts, &center_shifts) {
            (Some(s), _) => s[item.line],
            (None, Some(c)) => c[item.line],
            (None, None) => 0.0,
        };
        let dx = item.x + shift;
        let baseline_y = item.y + item.font.ascent(item.size);

        let style_idx = unique_styles
            .iter()
            .position(|s| s.matches(&item.style))
            .unwrap();
        let target_mask = &mut style_masks[style_idx];

        item.font.rasterize(
            item.ch,
            item.size,
            dx,
            baseline_y,
            target_mask,
            width,
            canvas_h,
        );
        if item.miswrite {
            draw_miswrite(
                target_mask,
                width,
                canvas_h,
                item.font,
                item.ch,
                item.correct_ch,
                dx,
                item.y,
                item.size,
                item.angle,
                params.miswrite_rewrite_mode == MiswriteMode::Above,
                item.strikeout_style,
                rng,
            );
            if params.miswrite_rewrite_mode == MiswriteMode::Rewrite {
                item.font.rasterize(
                    item.correct_ch,
                    item.size,
                    item.rewrite_x + shift,
                    baseline_y,
                    target_mask,
                    width,
                    canvas_h,
                );
            }
        }
    }

    for item in &placed_formulas {
        let shift = if item.display {
            0.0
        } else {
            match (&shifts, &center_shifts) {
                (Some(s), _) => s[item.line],
                (None, Some(c)) => c[item.line],
                (None, None) => 0.0,
            }
        };
        let style_idx = unique_styles
            .iter()
            .position(|s| s.matches(&item.style))
            .unwrap();
        crate::core::math::raster::render_formula(
            &item.layout,
            crate::core::math::raster::Placement {
                origin_x: item.origin_x + shift,
                baseline_y: item.baseline_y,
                font_size: item.size,
                scale: item.scale,
            },
            item.font,
            &math_ctx,
            &mut math_style_masks[style_idx],
            width,
            canvas_h,
            &item.source,
            Some(item.span),
            &mut math_warnings,
        );
    }

    let mut combined_mask = vec![false; width * canvas_h];
    for s_mask in style_masks.iter().chain(math_style_masks.iter()) {
        for (idx, &b) in s_mask.iter().enumerate() {
            if b {
                combined_mask[idx] = true;
            }
        }
    }

    let rows: Vec<bool> = combined_mask
        .chunks(width)
        .map(|r| r.iter().any(|&b| b))
        .collect();
    let bands = split_text_rows(&rows);
    let mut bi = 0usize;
    let off_max = 0.8 * line_spacing;
    let mut lines: Vec<StyledLine> = Vec::new();

    for (li, &yk) in line_ys.iter().enumerate() {
        let adv = line_advances.get(li).copied().unwrap_or(line_spacing);
        if bi < bands.len() && (bands[bi].0 as f32) < yk + adv / 2.0 {
            let s0 = bands[bi].0;
            let mut e = bands[bi].1;
            bi += 1;
            while bi < bands.len() && (bands[bi].0 as f32) < yk + adv / 2.0 {
                e = bands[bi].1;
                bi += 1;
            }
            let off_min = -0.85 * params.font_size - 0.25 * line_spacing;
            let off = ((s0 as f32 - yk).max(off_min)).min(off_max);

            let mut line_layers: Vec<StyledLayer> = Vec::new();
            for (idx, style) in unique_styles.iter().enumerate() {
                let slice = style_masks[idx][s0 * width..e * width].to_vec();
                if slice.iter().any(|&b| b) {
                    line_layers.push(StyledLayer {
                        style: style.clone(),
                        kind: LayerKind::Text,
                        mask: slice,
                    });
                }
                let math_slice = math_style_masks[idx][s0 * width..e * width].to_vec();
                if math_slice.iter().any(|&b| b) {
                    line_layers.push(StyledLayer {
                        style: style.clone(),
                        kind: LayerKind::Math,
                        mask: math_slice,
                    });
                }
            }
            let comb_slice = combined_mask[s0 * width..e * width].to_vec();
            lines.push(StyledLine {
                mask: Some(comb_slice),
                offset: off,
                advance: adv,
                warnings: Vec::new(),
                layers: line_layers,
            });
        } else {
            lines.push(StyledLine {
                mask: None,
                offset: 0.0,
                advance: adv,
                warnings: Vec::new(),
                layers: Vec::new(),
            });
        }
    }

    if let Some(first) = lines.first_mut() {
        first.warnings = math_warnings;
    } else if !math_warnings.is_empty() {
        lines.push(StyledLine {
            mask: None,
            offset: 0.0,
            advance: line_spacing,
            warnings: math_warnings,
            layers: Vec::new(),
        });
    }
    lines
}

/// 渲染单个段落，返回逐行 [(该行墨迹裁剪掩码, 相对该行绘制基线的偏移)]。
/// 空行对应 (None, 0.0)。画布按段落自身高度创建（不受页高裁剪）。
pub fn layout_paragraph(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    paragraph: &Paragraph,
    width: usize,
) -> Vec<(Option<Vec<bool>>, f32)> {
    layout_paragraph_styled(params, font, None, rng, paragraph, width)
        .into_iter()
        .map(|l| (l.mask, l.offset))
        .collect()
}

/// 全部段落 → 逐行流式分页（分层样式支持），返回各页 `StyledPage`。
pub fn layout_paragraphs_styled<'f>(
    params: &HandwritingParams,
    default_font: &'f FontFace,
    font_resolver: Option<&FontResolver<'_, 'f>>,
    rng: &mut impl Rng,
    paragraphs: &[Paragraph],
    width: usize,
    height: usize,
) -> Vec<StyledPage> {

    let line_spacing = params.total_line_spacing();
    let lead = line_spacing - params.font_size;
    let limit = height as f32 - params.bottom_margin - params.font_size;

    let mut all_lines: Vec<StyledLine> = Vec::new();
    for para in paragraphs {
        let mut lines =
            layout_paragraph_styled(params, default_font, font_resolver, rng, para, width);
        if lines.is_empty() {
            lines.push(StyledLine {
                mask: None,
                offset: 0.0,
                advance: line_spacing,
                warnings: Vec::new(),
                layers: Vec::new(),
            });
        }
        all_lines.extend(lines);
    }

    let mut pages: Vec<StyledPage> = Vec::new();
    let mut current_layers: Vec<StyledLayer> = Vec::new();
    let mut current_warnings: Vec<MathWarning> = Vec::new();
    let mut page_has_ink = false;
    let mut draw_y = params.top_margin + lead;

    for line in all_lines {
        let advance = line.advance.max(line_spacing);
        // 用行推进量判断底部：无公式时 advance == line_spacing，语义与原实现一致。
        if page_has_ink && draw_y + advance - line_spacing > limit {
            pages.push(StyledPage {
                layers: std::mem::take(&mut current_layers),
                warnings: std::mem::take(&mut current_warnings),
            });
            page_has_ink = false;
            draw_y = params.top_margin + lead;
        }
        current_warnings.extend(line.warnings);
        if line.mask.is_some() {
            let row0 = (draw_y + line.offset).round() as isize;
            for line_layer in line.layers {
                let layer_idx = if let Some(pos) = current_layers
                    .iter()
                    .position(|l| l.style.matches(&line_layer.style) && l.kind == line_layer.kind)
                {
                    pos
                } else {
                    current_layers.push(StyledLayer {
                        style: line_layer.style.clone(),
                        kind: line_layer.kind,
                        mask: vec![false; width * height],
                    });
                    current_layers.len() - 1
                };

                let dst_mask = &mut current_layers[layer_idx].mask;
                for (by, row) in line_layer.mask.chunks(width).enumerate() {
                    let ty = row0 + by as isize;
                    if ty < 0 || ty >= height as isize {
                        continue;
                    }
                    let dst_row = &mut dst_mask[ty as usize * width..(ty as usize + 1) * width];
                    for (x, &b) in row.iter().enumerate() {
                        if b {
                            dst_row[x] = true;
                            page_has_ink = true;
                        }
                    }
                }
            }
        }
        draw_y += advance;
    }

    if page_has_ink || pages.is_empty() {
        pages.push(StyledPage {
            layers: current_layers,
            warnings: current_warnings,
        });
    }
    pages
}

/// 全部段落 → 逐行流式分页，返回各页前景掩码（对齐 Python `_paragraph_pages`）。
pub fn layout_paragraphs(
    params: &HandwritingParams,
    font: &FontFace,
    rng: &mut impl Rng,
    paragraphs: &[Paragraph],
    width: usize,
    height: usize,
) -> Vec<Vec<bool>> {
    layout_paragraphs_styled(params, font, None, rng, paragraphs, width, height)
        .into_iter()
        .map(|page| page.to_combined_mask(width, height))
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{MiswriteMode, TextRun, TextRunStyle};
    use rand::SeedableRng;
    use std::path::PathBuf;


    fn system_font() -> Option<PathBuf> {
        const CANDIDATES: &[&str] = &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
            r"/System/Library/Fonts/PingFang.ttc",
            r"/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        CANDIDATES.iter().map(|p| PathBuf::from(p.trim())).find(|p| p.is_file())
    }

    /// 行带内主带起点（密度法）：主带行墨迹密度高（整行汉字），错字小字带与
    /// 删除线行密度显著更低。msyh 修正到 upem 基准后小字带与主带会垂直接触
    /// （与 Python/FreeType 行为一致），不能再用"连续墨迹段"分离测量。
    fn main_band_start(band: &[bool], width: usize) -> usize {
        let density: Vec<usize> = band
            .chunks(width)
            .map(|r| r.iter().filter(|&&b| b).count())
            .collect();
        let max_d = density.iter().copied().max().unwrap_or(0);
        density
            .iter()
            .position(|&d| d * 5 >= max_d * 2)
            .unwrap_or(0)
    }

    fn params() -> HandwritingParams {
        HandwritingParams {
            text: "你好世界，测试排版。".into(),
            ..HandwritingParams::default()
        }
    }

    #[test]
    fn layout_produces_foreground_and_consumes() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let p = params();
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let result = layout_page(&p, &font, &mut rng, &p.text, 0, 600, 400);
        assert!(result.consumed > 0, "应消费至少一个字符");
        assert!(result.consumed <= p.text.chars().count());
        assert!(result.mask.iter().any(|&b| b), "排版应产生前景像素");
    }

    #[test]
    fn layout_respects_end_chars_wrap() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 40.0).unwrap();
        // 极窄画布：每行最多一个字符
        let mut p = params();
        p.end_chars = "".into(); // 全部字符都不可放行尾 → 每行一个字符
        p.font_size = 40.0;
        p.word_spacing = 0.0;
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.left_margin = 2.0;
        p.right_margin = 2.0;
        p.top_margin = 2.0;
        p.bottom_margin = 2.0;
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let result = layout_page(&p, &font, &mut rng, "甲乙丙丁戊己", 0, 60, 600);
        // 6 个字符应全部消费（每个字符占一行）
        assert_eq!(result.consumed, 6);
    }

    #[test]
    fn same_seed_same_layout() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let p = params();
        let a = layout_page(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(42), &p.text, 0, 600, 400);
        let b = layout_page(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(42), &p.text, 0, 600, 400);
        assert_eq!(a.mask, b.mask);
        assert_eq!(a.consumed, b.consumed);
    }

    fn para() -> Paragraph {
        Paragraph {
            text: "第一行文字，第二行测试。".into(),
            align: Align::Left,
            first_line_indent: 0.0,
            font_family: None,
            runs: Vec::new(),
        }
    }

    #[test]
    fn layout_paragraph_produces_lines() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let lines = layout_paragraph(&p, &font, &mut rng, &para(), 600);
        assert!(!lines.is_empty(), "应产生至少一行");
        assert!(lines.iter().any(|(m, _)| m.is_some()), "应存在非空行墨迹");
    }

    #[test]
    fn layout_paragraph_first_line_indent_only() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        let mut pa = para();
        pa.first_line_indent = 50.0;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let lines = layout_paragraph(&p, &font, &mut rng, &pa, 600);
        let first = lines[0].0.as_ref().expect("首行应有墨迹");
        let first_min_x = first
            .chunks(600)
            .enumerate()
            .filter(|(_, row)| row.iter().any(|&b| b))
            .flat_map(|(_, row)| row.iter().position(|&b| b))
            .min()
            .unwrap();
        assert!(first_min_x >= 50, "首行应缩进：{first_min_x}");
    }

    #[test]
    fn layout_paragraph_right_align_pushes_to_right_edge() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.right_margin = 30.0;
        let mut pa = para();
        pa.align = Align::Right;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let lines = layout_paragraph(&p, &font, &mut rng, &pa, 600);
        let first = lines[0].0.as_ref().expect("首行应有墨迹");
        let (mut max_x, mut min_x) = (0usize, usize::MAX);
        for row in first.chunks(600) {
            for (x, &b) in row.iter().enumerate() {
                if b {
                    max_x = max_x.max(x);
                    min_x = min_x.min(x);
                }
            }
        }
        assert!(
            max_x >= 600 - 30 - 40,
            "右对齐行应贴近右缘，实际 max_x={max_x}"
        );
        assert!(min_x > 0, "右对齐行不应从左边距开始：min_x={min_x}");
    }

    #[test]
    fn layout_paragraph_empty_text_yields_no_lines() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let p = params();
        let mut pa = para();
        pa.text = String::new();
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        assert!(layout_paragraph(&p, &font, &mut rng, &pa, 600).is_empty());
    }

    #[test]
    fn layout_paragraphs_streams_across_pages() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        let mut paras = vec![para(), para()];
        paras[1].text = "第二段内容，足够长以触发跨页。".into();
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let pages = layout_paragraphs(&p, &font, &mut rng, &paras, 300, 250);
        // 跨平台字形度量差异可能导致行数浮动，页数也因此可能浮动，故放宽为至少两页
        assert!(pages.len() >= 2, "矮画布应产生至少两页，实际 {}", pages.len());
        assert!(pages[0].iter().any(|&b| b), "首页应有墨迹");
        assert!(pages[1].iter().any(|&b| b), "第二页应有墨迹");
    }

    /// 错字率>0 时输出应比关闭时产生更多前景（删除线/重写墨迹），
    /// 且消费额外 RNG 后同 seed 应逐像素稳定复现。错字率=0 不消耗额外 RNG
    /// 由 rate=0 短路 random_bool 结构性保证；本测试断言墨迹增量与确定性。
    #[test]
    fn miswrite_adds_ink_and_rate_zero_is_stable() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.miswrite_rate = 0.5;
        p.miswrite_rewrite_mode = MiswriteMode::Above;
        let text = "今天天气很好，我们去公园散步。".to_string();
        let a = layout_page(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &text, 0, 600, 400);
        let b = layout_page(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &text, 0, 600, 400);
        assert_eq!(a.consumed, b.consumed);
        assert_eq!(a.mask, b.mask, "同 seed 应逐像素一致");
        let ink_a = a.mask.iter().filter(|&&v| v).count();
        assert!(ink_a > 0, "应存在前景");

        // 错字率=0 时 rate=0 短路 random_bool，不消耗额外 RNG（结构性保证）；
        // 此处仅断言墨迹增量：0.5 的墨迹量大于 0.0 的墨迹量（删除线/重写增加前景）。
        let mut p0 = p.clone();
        p0.miswrite_rate = 0.0;
        let zero = layout_page(&p0, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &text, 0, 600, 400);
        assert!(
            ink_a > zero.mask.iter().filter(|&&v| v).count(),
            "错字效果应增加前景像素"
        );
    }

    /// Rewrite 模式：重写字符画在错字右侧（x 推进），墨迹分布明显更宽。
    #[test]
    fn miswrite_rewrite_mode_draws_extra_glyph() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.miswrite_rate = 1.0; // 全部字符错字 → 每个字符都重写一遍
        p.miswrite_rewrite_mode = MiswriteMode::Rewrite;
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        let text = "甲乙丙".to_string();
        let r = layout_page(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &text, 0, 600, 400);
        assert_eq!(r.consumed, 3);
        // Rewrite 模式不画上方小字：首行行顶之上不应有墨迹（只有删除线+内联重写）
        let top_ink_row = r.mask
            .chunks(600)
            .enumerate()
            .find(|(_, row)| row.iter().any(|&b| b))
            .map(|(i, _)| i)
            .unwrap();
        assert!(
            top_ink_row >= p.first_line_y() as usize,
            "Rewrite 不应在行顶上方画小字：首个墨迹行 {top_ink_row}"
        );
        // 3 个错字 + 3 个重写 = 6 个字形宽度（约 36px 每字），比只排 3 字明显更宽
        let last_ink_x = r.mask.chunks(600).flat_map(|row| row.iter().rposition(|&b| b)).max().unwrap();
        let mut p0 = p.clone();
        p0.miswrite_rate = 0.0;
        let r0 = layout_page(&p0, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &text, 0, 600, 400);
        let last_ink_x0 = r0.mask.chunks(600).flat_map(|row| row.iter().rposition(|&b| b)).max().unwrap();
        assert!(last_ink_x > last_ink_x0 + 30, "Rewrite 应把最右墨迹推到更远处：{last_ink_x} vs {last_ink_x0}");
    }

    /// 段落路径：错字率>0 增加前景；同 seed 两次渲染逐像素一致。
    #[test]
    fn paragraph_miswrite_adds_ink_and_is_deterministic() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.miswrite_rate = 0.8;
        p.miswrite_rewrite_mode = MiswriteMode::Above;
        let mut pa = para();
        pa.text = "今天天气很好，我们去公园散步。".into();
        let a = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        let b = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        assert_eq!(a.len(), b.len());
        for ((ma, _), (mb, _)) in a.iter().zip(b.iter()) {
            assert_eq!(ma, mb, "同 seed 应逐像素一致");
        }
        let ink_a: usize = a.iter().filter_map(|(m, _)| m.as_ref()).map(|m| m.iter().filter(|&&v| v).count()).sum();
        let mut p0 = p.clone();
        p0.miswrite_rate = 0.0;
        let z = layout_paragraph(&p0, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        let ink_z: usize = z.iter().filter_map(|(m, _)| m.as_ref()).map(|m| m.iter().filter(|&&v| v).count()).sum();
        assert!(ink_a > ink_z, "错字效果应增加前景像素：{ink_a} vs {ink_z}");
    }

    /// 段落路径：Above 模式首行小字带悬浮于行顶上方，行带切片起点 s0 须锚定网格
    /// （off = s0 - yk0），否则整行墨迹相对网格下移（s_main 锚点回归）。
    #[test]
    fn paragraph_miswrite_keeps_line_grid_position() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.miswrite_rate = 0.8;
        p.miswrite_rewrite_mode = MiswriteMode::Above;
        let mut pa = para();
        pa.text = "今天天气很好，我们去公园散步。".into();
        let lines = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        let (band, off) = &lines[0];
        let band = band.as_ref().expect("首行应有墨迹");
        assert!(band.iter().any(|&b| b), "首行应有墨迹");
        assert!(*off <= 0.0, "小字带顶应在网格顶或之上：off={off}");
        // 主行带位置（密度法）：主带行墨迹密度高，与小字带垂直接触时也能定位
        let main_start = main_band_start(band, 600) as f32;
        let main_top = *off + main_start;
        // 基线（错字率=0）：主内容顶的页面位置
        let mut p0 = p.clone();
        p0.miswrite_rate = 0.0;
        let base = layout_paragraph(&p0, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        let (base_band, base_off) = &base[0];
        let base_band = base_band.as_ref().expect("基线首行应有墨迹");
        let base_main_top = *base_off + main_band_start(base_band, 600) as f32;
        assert!(
            (main_top - base_main_top).abs() < 3.0,
            "错字不应移动行主体位置：off={off} main_top={main_top} base={base_main_top}"
        );
    }

    /// 段落 Rewrite 模式：重写字符紧邻错字、不被下一字符覆盖，后续字符随之右移。
    /// 旧实现只把重写画在错字后一格（被下一字符覆盖），仅最末字符的重写幸存，
    /// 最右墨迹只比单排布局多出约一个字形槽位（w+ws≈41）；修复后三个错字各
    /// 推进一槽，最右墨迹超出单排布局两个以上字形槽位。
    #[test]
    fn paragraph_miswrite_rewrite_not_covered() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.miswrite_rate = 1.0;
        p.miswrite_rewrite_mode = MiswriteMode::Rewrite;
        let mut pa = para();
        pa.text = "甲乙丙".into();
        let lines = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &pa, 600);
        let all_ink = lines.iter().filter_map(|(m, _)| m.as_ref()).collect::<Vec<_>>();
        let last_ink_x = all_ink.iter().flat_map(|m| m.chunks(600).flat_map(|row| row.iter().rposition(|&b| b))).max().unwrap();
        let mut p0 = p.clone();
        p0.miswrite_rate = 0.0;
        let base = layout_paragraph(&p0, &font, &mut rand::rngs::StdRng::seed_from_u64(7), &pa, 600);
        let base_last_x = base.iter().filter_map(|(m, _)| m.as_ref()).flat_map(|m| m.chunks(600).flat_map(|row| row.iter().rposition(|&b| b))).max().unwrap();
        assert!(
            last_ink_x > base_last_x + 60,
            "Rewrite 应把最右墨迹推到更远处：{last_ink_x} vs {base_last_x}"
        );
    }

    /// 居中段落：上方小字带必须与锚定字符同移——与左对齐渲染相比主带整体平移 c 时，
    /// 小字带相对主带的偏移应保持不变（独立居中会把小字带单独甩到行中心）。
    #[test]
    fn paragraph_center_keeps_floats_with_anchor() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let mut p = params();
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;
        p.miswrite_rate = 0.15;
        p.miswrite_rewrite_mode = MiswriteMode::Above;
        let mut pa = para();
        pa.text = "今天天气很好我们去公园散步。".into();
        pa.align = Align::Center;
        let centered = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        pa.align = Align::Left;
        let left = layout_paragraph(&p, &font, &mut rand::rngs::StdRng::seed_from_u64(9), &pa, 600);
        // 首行带分析（密度法）：主带起点之上的行 = 小字带（含删除线），
        // 主带起点起 = 主带。分别求 x 范围（段序：小字带在上、主带在下）。
        let analyze = |lines: &[(Option<Vec<bool>>, f32)]| -> (f32, f32, f32, f32) {
            let band = lines[0].0.as_ref().expect("首行应有墨迹");
            let ms = main_band_start(band, 600);
            let extent = |from: usize, to: usize| -> (f32, f32) {
                let (mut min_x, mut max_x) = (usize::MAX, 0usize);
                for (x, &b) in band[from * 600..to.min(band.len() / 600) * 600].iter().enumerate() {
                    if b {
                        min_x = min_x.min(x % 600);
                        max_x = max_x.max(x % 600);
                    }
                }
                (min_x as f32, max_x as f32)
            };
            let (f_mn, f_mx) = extent(0, ms);
            let (m_mn, m_mx) = extent(ms, usize::MAX);
            (f_mn, f_mx, m_mn, m_mx)
        };
        let (fc_mn, fc_mx, mc_mn, mc_mx) = analyze(&centered);
        let (fl_mn, fl_mx, ml_mn, ml_mx) = analyze(&left);
        // 小字带应存在（主带之上有墨迹）
        assert!(
            fc_mx > fc_mn && fl_mx > fl_mn,
            "应存在小字带墨迹：centered=({fc_mn},{fc_mx}) left=({fl_mn},{fl_mx})"
        );
        // 小字带中心相对主带中心的偏移在两种对齐下应一致（锚定不随对齐改变）
        let rel_c = (fc_mn + fc_mx) / 2.0 - (mc_mn + mc_mx) / 2.0;
        let rel_l = (fl_mn + fl_mx) / 2.0 - (ml_mn + ml_mx) / 2.0;
        assert!(
            (rel_c - rel_l).abs() <= 3.0,
            "小字带应随主带同移：rel_c={rel_c} rel_l={rel_l}"
        );
    }

    #[test]
    fn test_wrong_character_generation() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let ch = '中';
        let wrong = get_wrong_char(ch, &mut rng);
        assert_ne!(ch, wrong);
        assert!(('\u{4e00}'..='\u{9fa5}').contains(&wrong));

        let ch_eng = 'A';
        let wrong_eng = get_wrong_char(ch_eng, &mut rng);
        assert_ne!(ch_eng, wrong_eng);
        assert!(wrong_eng.is_ascii_uppercase());
    }

    #[test]
    fn test_draw_bezier_line() {
        let mut mask = vec![false; 100 * 100];
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        draw_bezier_line(&mut mask, 100, 100, 10.0, 10.0, 90.0, 90.0, 2.0, 5.0, &mut rng);
        assert!(mask.iter().any(|&b| b), "draw_bezier_line should modify mask");
    }

    #[test]
    fn test_mixed_runs_layout_and_wrapping() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 30.0).unwrap();
        let p = HandwritingParams {
            font_size: 30.0,
            word_spacing: 5.0,
            line_spacing: 40.0,
            left_margin: 20.0,
            right_margin: 20.0,
            word_spacing_sigma: 0.0,
            font_size_sigma: 0.0,
            line_spacing_sigma: 0.0,
            perturb_x_sigma: 2.0,
            perturb_y_sigma: 2.0,
            perturb_theta_sigma: 0.05,
            fill: [0, 0, 0],
            ..HandwritingParams::default()
        };

        let para = Paragraph {
            text: String::new(),
            align: Align::Left,
            first_line_indent: 0.0,
            font_family: None,
            runs: vec![
                TextRun::new(
                    "【题目】",
                    TextRunStyle {
                        role_id: 1,
                        printed: true,
                        fill: Some([0, 0, 0]),
                        ..Default::default()
                    },
                ),
                TextRun::new(
                    "这是手写回答内容，足够长以至于必然会在窄画布上产生换行。",
                    TextRunStyle {
                        role_id: 0,
                        printed: false,
                        fill: Some([26, 26, 140]),
                        ..Default::default()
                    },
                ),
            ],
        };

        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let lines = layout_paragraph_styled(&p, &font, None, &mut rng, &para, 300);
        assert!(lines.len() >= 2, "长段落应产生多行，实际 {}", lines.len());

        // 首行应同时包含印刷层和手写层
        let first_line = &lines[0];
        assert_eq!(first_line.layers.len(), 2, "首行应包含印刷与手写 2 个样式层");

        let printed_layer = first_line.layers.iter().find(|l| l.style.printed).expect("应有印刷层");
        assert_eq!(printed_layer.style.fill, [0, 0, 0]);
        assert_eq!(printed_layer.style.perturb_x_sigma, 0.0);
        assert!(printed_layer.mask.iter().any(|&b| b), "印刷层应有墨迹");

        let hand_layer = first_line.layers.iter().find(|l| !l.style.printed).expect("应有手写层");
        assert_eq!(hand_layer.style.fill, [26, 26, 140]);
        assert!(hand_layer.style.perturb_x_sigma > 0.0);
        assert!(hand_layer.mask.iter().any(|&b| b), "手写层应有墨迹");
    }

    #[test]
    fn test_multi_role_and_multi_font_resolution() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 30.0).unwrap();
        let mut p = HandwritingParams {
            font_size: 30.0,
            word_spacing: 5.0,
            line_spacing: 40.0,
            fill: [0, 0, 0],
            roles: vec![
                crate::core::models::HandwritingRole {
                    id: 1,
                    name: "印刷体".into(),
                    font_path: path.to_string_lossy().into_owned(),
                    printed: true,
                    font_size: Some(28.0),
                    fill: Some([0, 0, 0]),
                    ..Default::default()
                },
                crate::core::models::HandwritingRole {
                    id: 2,
                    name: "批注".into(),
                    font_path: path.to_string_lossy().into_owned(),
                    printed: false,
                    font_size: Some(24.0),
                    fill: Some([255, 0, 0]),
                    ..Default::default()
                },
            ],
            ..HandwritingParams::default()
        };
        p.word_spacing_sigma = 0.0;
        p.font_size_sigma = 0.0;
        p.line_spacing_sigma = 0.0;

        let para = Paragraph {
            text: String::new(),
            align: Align::Left,
            first_line_indent: 0.0,
            font_family: None,
            runs: vec![
                TextRun::new("印刷标题", TextRunStyle { role_id: 1, ..Default::default() }),
                TextRun::new("红字批注", TextRunStyle { role_id: 2, ..Default::default() }),
                TextRun::new("默认手写", TextRunStyle { role_id: 0, fill: Some([0, 255, 0]), ..Default::default() }),
            ],
        };

        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let lines = layout_paragraph_styled(&p, &font, None, &mut rng, &para, 600);
        assert!(!lines.is_empty());

        let line = &lines[0];
        assert_eq!(line.layers.len(), 3, "应生成 3 个不同样式的层");

        let r1 = line.layers.iter().find(|l| l.style.fill == [0, 0, 0]).unwrap();
        assert!(r1.style.printed);

        let r2 = line.layers.iter().find(|l| l.style.fill == [255, 0, 0]).unwrap();
        assert!(!r2.style.printed);

        let r3 = line.layers.iter().find(|l| l.style.fill == [0, 255, 0]).unwrap();
        assert!(!r3.style.printed);
    }

    #[test]
    fn test_small_region_layout_produces_visible_ink() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font = FontFace::load(&path, 36.0).unwrap();
        let p = HandwritingParams {
            font_size: 36.0,
            line_spacing: 97.0, // 模拟页面预设的极大行间距
            left_margin: 0.0,
            right_margin: 0.0,
            top_margin: 0.0,
            bottom_margin: 0.0,
            ..HandwritingParams::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        // 单行矮区域：宽 200，高 44，字号 36
        let res = layout_text(&p, &font, &mut rng, "思想汇报", 0, 200, 44, true);
        assert_eq!(res.consumed, 4, "应消费全部 4 个字符");
        assert!(
            res.mask.iter().any(|&b| b),
            "矮区域 (h=44, font_size=36) 应在包围盒 [0, 44) 内部生成有效前景像素"
        );

        let has_ink_in_bounds = res.mask.chunks(200).enumerate().any(|(y, row)| {
            y < 44 && row.iter().any(|&b| b)
        });
        assert!(has_ink_in_bounds, "前景像素必须落在 [0, 44) 范围内");
    }

    #[test]
    fn test_multiline_region_renders_with_clean_line_spacing() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font_size = 30.0;
        let font = FontFace::load(&path, font_size).unwrap();
        let p = HandwritingParams {
            font_size,
            line_spacing: 12.0, // 自然行间距
            left_margin: 0.0,
            right_margin: 0.0,
            top_margin: 0.0,
            bottom_margin: 0.0,
            word_spacing_sigma: 0.0,
            line_spacing_sigma: 0.0,
            font_size_sigma: 0.0,
            ..HandwritingParams::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let text = "第一行测试内容\n第二行排版内容\n第三行验证内容";
        // 多行区域：宽 300，高 150，字号 30 (> 30 * 1.8 = 54)
        let res = layout_text(&p, &font, &mut rng, text, 0, 300, 150, true);
        assert_eq!(res.consumed, text.chars().count(), "多行区域应消费全部字符");

        // 统计各行的墨迹行垂直分布，验证行与行之间有清晰的分隔，无重叠
        let rows: Vec<bool> = res
            .mask
            .chunks(300)
            .map(|r| r.iter().any(|&b| b))
            .collect();
        let bands = split_text_rows(&rows);
        assert_eq!(bands.len(), 3, "3 行文本应产生 3 个独立的墨迹带，且互不重叠");
        for i in 0..bands.len() - 1 {
            let gap = bands[i + 1].0 as i32 - bands[i].1 as i32;
            assert!(gap >= 0, "相邻行之间应有正间距，无重叠像素");
        }
    }

    #[test]
    fn test_narrow_width_never_infinite_loops() {
        let Some(path) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let font_size = 40.0;
        let font = std::sync::Arc::new(FontFace::load(&path, font_size).unwrap());
        let p = HandwritingParams {
            font_size,
            line_spacing: 10.0,
            left_margin: 0.0,
            right_margin: 0.0,
            top_margin: 0.0,
            bottom_margin: 0.0,
            ..HandwritingParams::default()
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let paragraphs = vec![Paragraph {
            text: "极窄宽度防止死循环测试".to_string(),
            align: Align::Left,
            first_line_indent: 0.0,
            font_family: None,
            runs: Vec::new(),
        }];

        // 测试段落排版在极小宽度（8px，远小于 40px 字号）下能正常终止且不卡死
        let pages = layout_paragraphs_styled(&p, &font, None, &mut rng, &paragraphs, 8, 32);
        assert!(
            !pages.is_empty(),
            "极窄宽度应正常完成排版返回页面，不发生死循环"
        );

        // 测试文本排版在极小宽度（8px）下也能正常终止
        let res = layout_text(
            &p,
            &font,
            &mut rng,
            "极窄宽度防止死循环测试",
            0,
            8,
            32,
            true,
        );
        assert!(res.consumed > 0, "文本排版在极窄宽度下应推进消费字符");
    }

    fn embedded_katex_font() -> FontFace {
        let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Main-Regular.ttf")
            .expect("内置 KaTeX 字体缺失")
            .into_owned();
        FontFace::from_bytes(bytes, 36.0).expect("字体解析失败")
    }

    fn math_params(text: &str) -> HandwritingParams {
        HandwritingParams {
            text: text.to_string(),
            font_path: "embedded-katex".into(),
            math_enabled: true,
            ..HandwritingParams::default()
        }
    }

    #[test]
    fn inline_formula_writes_math_mask() {
        let font = embedded_katex_font();
        let p = math_params("a $x^2$ b");
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let res = layout_text(&p, &font, &mut rng, &p.text, 0, 600, 400, false);
        assert!(res.math_mask.iter().any(|&b| b), "公式应产生掩码墨迹");
        assert!(res.warnings.is_empty(), "合法公式不应产生警告");
        assert!(res.mask.iter().any(|&b| b), "普通文字应产生掩码墨迹");
    }

    #[test]
    fn no_formula_fast_path_is_pixel_identical() {
        let font = embedded_katex_font();
        let text = "abc";
        let with_math = math_params(text);
        let mut without_math = with_math.clone();
        without_math.math_enabled = false;

        let mut rng_a = rand::rngs::StdRng::seed_from_u64(11);
        let mut rng_b = rand::rngs::StdRng::seed_from_u64(11);
        let a = layout_text(&with_math, &font, &mut rng_a, text, 0, 400, 200, false);
        let b = layout_text(&without_math, &font, &mut rng_b, text, 0, 400, 200, false);
        assert_eq!(a.mask, b.mask);
        assert_eq!(a.consumed, b.consumed);
        assert!(a.math_mask.is_empty());
    }

    #[test]
    fn invalid_formula_falls_back_to_text() {
        let font = embedded_katex_font();
        let p = math_params(r"a $\frac{1}{$ b");
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let res = layout_text(&p, &font, &mut rng, &p.text, 0, 600, 400, false);
        assert!(res
            .warnings
            .iter()
            .any(|w| w.kind == crate::core::math::MathWarningKind::Parse));
        assert!(res.mask.iter().any(|&b| b), "回退原文应有墨迹");
        assert_eq!(res.consumed, p.text.chars().count());
    }

    #[test]
    fn paragraph_formula_lives_in_math_layer() {
        let font = embedded_katex_font();
        let p = math_params("");
        let paragraph = Paragraph {
            text: "a $x^2$ b".into(),
            align: Align::Left,
            first_line_indent: 0.0,
            font_family: None,
            runs: Vec::new(),
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let lines = layout_paragraph_styled(&p, &font, None, &mut rng, &paragraph, 600);
        assert!(!lines.is_empty());
        assert!(lines
            .iter()
            .flat_map(|l| l.layers.iter())
            .any(|l| l.kind == LayerKind::Math && l.mask.iter().any(|&b| b)));
        assert!(lines.iter().any(|l| l.warnings.is_empty()));
    }

    #[test]
    fn display_formula_renders_on_own_line() {
        let font = embedded_katex_font();
        let p = math_params(r"a $$\frac{1}{2}$$ b");
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let res = layout_text(&p, &font, &mut rng, &p.text, 0, 600, 400, false);
        assert!(res.math_mask.iter().any(|&b| b), "独立公式应产生墨迹");
        assert!(res.mask.iter().any(|&b| b), "前后文字应产生墨迹");
        assert!(res.warnings.is_empty());
    }

    #[test]
    fn math_symbol_style_changes_output() {
        let font = embedded_katex_font();
        let mut regular = math_params(r"$\sum_{i=1}^{n} i$");
        regular.math_symbol_style = crate::core::math::MathSymbolStyle::Regular;
        let mut bold = regular.clone();
        bold.math_symbol_style = crate::core::math::MathSymbolStyle::Bold;

        let mut rng_a = rand::rngs::StdRng::seed_from_u64(7);
        let mut rng_b = rand::rngs::StdRng::seed_from_u64(7);
        let a = layout_text(&regular, &font, &mut rng_a, &regular.text, 0, 600, 400, false);
        let b = layout_text(&bold, &font, &mut rng_b, &bold.text, 0, 600, 400, false);
        assert!(a.math_mask.iter().any(|&v| v));
        assert!(b.math_mask.iter().any(|&v| v));
        assert_ne!(a.math_mask, b.math_mask, "不同符号风格应产生不同墨迹");
    }
}
