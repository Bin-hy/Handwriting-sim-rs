//! 参数预设的 JSON 读写（兼容 Python 版 presets.py 格式）。
//!
//! - 格式：`{"version": 2, "params": {...}}`，params 不含 text/paragraphs，
//!   颜色以 `color: "#RRGGBB"` 保存。
//! - 便携模式：**资产根由调用方显式传入**（桌面壳见 `src-tauri/src/assets.rs`）。
//!   位于资产根目录内的字体/背景路径保存为相对路径，载入时按同一个根解析回绝对路径。
//!   本模块不做任何环境推断——core 是库，不应该猜自己跑在哪套布局里：此前这里用
//!   `current_exe()` 自行推断根目录，壳层又有另一套「exe 旁无 presets/ 就回退仓库根」
//!   的规则，两者在「构建输出目录内直接运行」时给出不同的根，于是预设列表能正常
//!   列出、字体/背景却被解析到并不存在的 `target/<profile>/` 下。
//! - 兼容载入：`color` 与 `red/green/blue` 两种颜色写法；未知字段忽略。
//! - 跨平台：Windows 盘符/UNC 绝对路径在任何平台上都原样保留，不会被当作相对路径。

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::core::models::{HandwritingParams, HandwritingRole};

/// 单个角色序列化为 JSON 对象（font_path 转便携相对路径）。
fn role_to_preset_value(root: &Path, role: &HandwritingRole) -> Value {
    let mut v = serde_json::to_value(role).unwrap_or_else(|_| json!({}));
    if let Some(obj) = v.as_object_mut() {
        if let Some(p) = obj.get("font_path").and_then(Value::as_str) {
            obj.insert("font_path".into(), json!(to_portable_path(root, p)));
        }
    }
    v
}

/// 从 JSON 对象还原角色（font_path 解析回绝对路径；结构不合法时返回 None 跳过）。
fn role_from_preset_value(root: &Path, v: &Value) -> Option<HandwritingRole> {
    let mut v = v.clone();
    if let Some(obj) = v.as_object_mut() {
        if let Some(p) = obj.get("font_path").and_then(Value::as_str) {
            obj.insert("font_path".into(), json!(from_portable_path(root, p)));
        }
    }
    serde_json::from_value::<HandwritingRole>(v).ok()
}

/// 预设 JSON 错误。
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 解析失败：{0}")]
    Json(#[from] serde_json::Error),
    #[error("预设格式错误：{0}")]
    Format(String),
}

/// 绝对路径位于资产根目录内时转为相对路径（跨盘符/非法路径原样保留）。
///
/// `root` 由调用方注入（壳层决定自己的资产布局），本模块不猜测。
pub fn to_portable_path(root: &Path, path: &str) -> String {
    if path.is_empty() {
        return path.to_string();
    }
    if let Ok(rel) = Path::new(path).strip_prefix(root) {
        return rel.to_string_lossy().replace('\\', "/");
    }
    // 已是相对路径的输入原样保留：它的含义由载入侧用同一个根定义
    path.to_string()
}

/// 判断是否为「任何平台意义上」的绝对路径。
///
/// 预设是跨平台分发的：Windows 上保存的 `C:\Windows\Fonts\msyh.ttc` 或 `D:/bg.png`
/// 在 Linux/macOS 上 `is_absolute()` 为 false，若按相对路径处理就会被拼到资产根下，
/// 变成一个必然不存在的怪路径（`<root>/C:\Windows\Fonts\msyh.ttc`）。
fn is_absolute_any_platform(path: &str) -> bool {
    if Path::new(path).is_absolute() {
        return true;
    }
    let bytes = path.as_bytes();
    // 盘符：`C:\…` / `D:/…`
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    // UNC：`\\server\share\…`
    let unc = bytes.len() >= 2 && bytes[0] == b'\\' && bytes[1] == b'\\';
    drive || unc
}

/// 预设中的相对路径按资产根目录解析为绝对路径；绝对路径原样返回。
pub fn from_portable_path(root: &Path, path: &str) -> String {
    if path.is_empty() || is_absolute_any_platform(path) {
        return path.to_string();
    }
    // 用 components() 归一化分隔符：join 的路径含 "fonts/msyh.ttc" 这类正斜杠，
    // to_string_lossy 会保留原始分隔符，导致 Windows 上出现混合分隔符；
    // 重新收集组件可统一为平台原生分隔符（顺带吃掉 `.` 与重复分隔符）。
    root.join(path)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

/// 参数中引用但不存在的资产文件（字体/背景）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingAsset {
    /// 用途说明，如「主字体」「背景」「角色「红笔」字体」
    pub label: String,
    /// 解析后的路径（相对路径按资产根解析），便于用户直接定位
    pub path: String,
}

/// 收集参数中引用但不存在的字体/背景（供 UI 提示，避免静默失败）。
///
/// 为什么需要它：字体因版权原因不随发布包分发、背景与文档底图也可能被用户移动或
/// 清理，缺文件时渲染只会失败并报一句路径，用户难以判断是参数填错还是文件不在；
/// 更糟的是路径看起来完全正常（见本模块头部注释里的基准错位问题）。
pub fn missing_assets(root: &Path, params: &HandwritingParams) -> Vec<MissingAsset> {
    let mut out: Vec<MissingAsset> = Vec::new();
    check_asset(root, &mut out, "主字体", &params.font_path);
    check_asset(root, &mut out, "背景", &params.background_path);
    for (i, page) in params.background_pages.iter().enumerate() {
        check_asset(root, &mut out, format!("背景（第 {} 页）", i + 2), page);
    }
    for role in &params.roles {
        // 打印体角色不带字体文件，check_asset 会跳过空路径
        let name = if role.name.trim().is_empty() {
            role.id.to_string()
        } else {
            role.name.clone()
        };
        check_asset(root, &mut out, format!("角色「{name}」字体"), &role.font_path);
    }
    for (i, region) in params.regions.iter().enumerate() {
        check_asset(root, &mut out, format!("区域 {} 字体", i + 1), &region.font_path);
    }
    for (i, para) in params.paragraphs.iter().enumerate() {
        for run in para.effective_runs() {
            if let Some(font_path) = &run.style.font_path {
                check_asset(root, &mut out, format!("段落 {} 自定义字体", i + 1), font_path);
            }
        }
    }
    out
}

/// 单条引用校验：空路径跳过；同一路径被多处引用时只报一次（保留首次的说明）。
fn check_asset(root: &Path, out: &mut Vec<MissingAsset>, label: impl Into<String>, raw: &str) {
    if raw.trim().is_empty() {
        return;
    }
    let path = from_portable_path(root, raw);
    if out.iter().any(|m| m.path == path) {
        return;
    }
    if !Path::new(&path).is_file() {
        out.push(MissingAsset { label: label.into(), path });
    }
}

/// 把参数序列化为 Python 兼容预设 map（不含 text/paragraphs）。
fn to_preset_map(root: &Path, params: &HandwritingParams) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("font_path".into(), json!(to_portable_path(root, &params.font_path)));
    m.insert("background_path".into(), json!(to_portable_path(root, &params.background_path)));
    m.insert("font_size".into(), json!(params.font_size));
    m.insert("word_spacing".into(), json!(params.word_spacing));
    m.insert("line_spacing".into(), json!(params.line_spacing));
    m.insert("left_margin".into(), json!(params.left_margin));
    m.insert("right_margin".into(), json!(params.right_margin));
    m.insert("top_margin".into(), json!(params.top_margin));
    m.insert("bottom_margin".into(), json!(params.bottom_margin));
    m.insert("word_spacing_sigma".into(), json!(params.word_spacing_sigma));
    m.insert("line_spacing_sigma".into(), json!(params.line_spacing_sigma));
    m.insert("font_size_sigma".into(), json!(params.font_size_sigma));
    m.insert("perturb_x_sigma".into(), json!(params.perturb_x_sigma));
    m.insert("perturb_y_sigma".into(), json!(params.perturb_y_sigma));
    m.insert("perturb_theta_sigma".into(), json!(params.perturb_theta_sigma));
    m.insert("miswrite_rate".into(), json!(params.miswrite_rate));
    m.insert("miswrite_rewrite_mode".into(), json!(params.miswrite_rewrite_mode.as_str()));
    m.insert("miswrite_strikeout_style".into(), json!(params.miswrite_strikeout_style.as_str()));
    m.insert("end_chars".into(), json!(params.end_chars));
    m.insert("start_chars".into(), json!(params.start_chars));
    m.insert("color".into(), json!(format!("#{:02x}{:02x}{:02x}", params.fill[0], params.fill[1], params.fill[2])));
    // 多角色配置（本版新增）：老版本预设无该字段时载入侧保持默认空表
    m.insert(
        "roles".into(),
        Value::Array(params.roles.iter().map(|r| role_to_preset_value(root, r)).collect()),
    );
    m
}

/// 从 Python 兼容预设 map 载入参数（未知字段忽略，缺失字段用默认值）。
fn from_preset_map(root: &Path, data: &Map<String, Value>) -> Result<HandwritingParams, PresetError> {
    let mut p = HandwritingParams::default();
    let num = |key: &str| -> Option<f32> {
        data.get(key).and_then(|v| v.as_f64()).map(|f| f as f32)
    };
    let str_ = |key: &str| -> Option<String> {
        data.get(key).and_then(|v| v.as_str()).map(String::from)
    };
    if let Some(v) = num("font_size") { p.font_size = v; }
    if let Some(v) = num("word_spacing") { p.word_spacing = v; }
    if let Some(v) = num("line_spacing") { p.line_spacing = v; }
    if let Some(v) = num("left_margin") { p.left_margin = v; }
    if let Some(v) = num("right_margin") { p.right_margin = v; }
    if let Some(v) = num("top_margin") { p.top_margin = v; }
    if let Some(v) = num("bottom_margin") { p.bottom_margin = v; }
    if let Some(v) = num("word_spacing_sigma") { p.word_spacing_sigma = v; }
    if let Some(v) = num("line_spacing_sigma") { p.line_spacing_sigma = v; }
    if let Some(v) = num("font_size_sigma") { p.font_size_sigma = v; }
    if let Some(v) = num("perturb_x_sigma") { p.perturb_x_sigma = v; }
    if let Some(v) = num("perturb_y_sigma") { p.perturb_y_sigma = v; }
    if let Some(v) = num("perturb_theta_sigma") { p.perturb_theta_sigma = v; }
    if let Some(v) = str_("end_chars") { p.end_chars = v; }
    if let Some(v) = str_("start_chars") { p.start_chars = v; }
    if let Some(v) = num("miswrite_rate") { p.miswrite_rate = v; }
    if let Some(v) = str_("miswrite_rewrite_mode") {
        match crate::core::models::MiswriteMode::parse(&v) {
            Ok(m) => p.miswrite_rewrite_mode = m,
            Err(_) => return Err(PresetError::Format(format!("miswrite_rewrite_mode 未知：{v:?}"))),
        }
    }
    if let Some(v) = str_("miswrite_strikeout_style") {
        match crate::core::models::StrikeoutStyle::parse(&v) {
            Ok(s) => p.miswrite_strikeout_style = s,
            Err(_) => return Err(PresetError::Format(format!("miswrite_strikeout_style 未知：{v:?}"))),
        }
    }
    if let Some(v) = str_("font_path") { p.font_path = from_portable_path(root, &v); }
    if let Some(v) = str_("background_path") { p.background_path = from_portable_path(root, &v); }
    // 颜色：优先 #RRGGBB，其次 red/green/blue。
    // 用 Option 切片 + from_str_radix 安全解析：color 存在但无法解析时返回错误（对齐 Python 版 parse_color 失败抛错），
    // 避免对含多字节字符的字符串按字节切片落在字符内部导致 panic。
    if let Some(v) = str_("color") {
        let hex = v.trim_start_matches('#');
        let parse = |range: std::ops::Range<usize>| -> Result<u8, PresetError> {
            let s = hex
                .get(range)
                .ok_or_else(|| PresetError::Format(format!("color 应为 #RRGGBB，但得到 \"{v}\"")))?;
            u8::from_str_radix(s, 16)
                .map_err(|_| PresetError::Format(format!("color 应为 #RRGGBB，但得到 \"{v}\"")))
        };
        // 也要求恰好 6 个十六进制字符（含多字节字符时字节数≠字符数，避免误判）
        if hex.len() != 6 || hex.chars().count() != 6 {
            return Err(PresetError::Format(format!("color 应为 #RRGGBB，但得到 \"{v}\"")));
        }
        p.fill = [parse(0..2)?, parse(2..4)?, parse(4..6)?];
    } else {
        let rgb = |key: &str| data.get(key).and_then(|v| v.as_i64()).map(|i| i as u8).unwrap_or(0);
        p.fill = [rgb("red"), rgb("green"), rgb("blue")];
    }
    // 多角色配置：数组内结构不合法的条目跳过而非整体失败；缺失/非数组保持默认
    if let Some(Value::Array(arr)) = data.get("roles") {
        p.roles = arr.iter().filter_map(|v| role_from_preset_value(root, v)).collect();
    }
    Ok(p)
}

/// 保存为 Python 兼容 JSON 预设（`root` 为便携相对路径的基准目录）。
pub fn save(root: &Path, params: &HandwritingParams, path: &Path) -> Result<(), PresetError> {
    let data = json!({ "version": 2, "params": to_preset_map(root, params) });
    let text = serde_json::to_string_pretty(&data)?;
    std::fs::write(path, text)?;
    Ok(())
}

/// 载入 JSON 预设（兼容 Python 格式；`root` 为相对路径的解析基准）。
pub fn load(root: &Path, path: &Path) -> Result<HandwritingParams, PresetError> {
    let text = std::fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)?;
    let map = value
        .get("params")
        .and_then(Value::as_object)
        .or_else(|| value.as_object())
        .ok_or_else(|| PresetError::Format("预设顶层应为对象".into()))?;
    from_preset_map(root, map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::HandwritingParams;

    /// 资产根内的样本参数：字体/背景都位于传入的根目录下。
    ///
    /// 旧测试用 `std::env::temp_dir()` 造绝对路径、又用 `current_exe()` 当基准，
    /// 读写两侧共用同一个错的根，所以只能验证「往返对称」，验证不了基准是否正确。
    /// 现在基准由参数注入，测试可以用临时目录构造任意布局。
    fn params_in_root(root: &Path) -> HandwritingParams {
        HandwritingParams {
            font_path: root.join("fonts").join("msyh.ttc").to_string_lossy().into_owned(),
            background_path: root.join("backgrounds").join("bg.png").to_string_lossy().into_owned(),
            text: "不应被保存".into(),
            font_size: 40.0,
            fill: [12, 34, 56],
            ..HandwritingParams::default()
        }
    }

    #[test]
    fn save_load_roundtrip_excludes_text_and_paragraphs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("preset.json");
        let p = params_in_root(root);
        save(root, &p, &path).unwrap();
        let loaded = load(root, &path).unwrap();
        assert_eq!(loaded.font_size, 40.0);
        assert_eq!(loaded.fill, [12, 34, 56]);
        assert!(loaded.text.is_empty(), "预设不应包含文本");
        assert!(loaded.paragraphs.is_empty());
        assert_eq!(loaded.font_path, p.font_path);
        assert_eq!(loaded.background_path, p.background_path);
    }

    #[test]
    fn load_python_style_json_with_color() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = dir.path().join("py.json");
        std::fs::write(
            &path,
            r##"{
              "version": 2,
              "params": {
                "font_path": "fonts/msyh.ttc",
                "background_path": "D:/bg.png",
                "font_size": 48,
                "word_spacing": 6,
                "line_spacing": 60,
                "left_margin": 40,
                "right_margin": 40,
                "top_margin": 40,
                "bottom_margin": 40,
                "word_spacing_sigma": 3,
                "line_spacing_sigma": 3,
                "font_size_sigma": 3,
                "perturb_x_sigma": 3,
                "perturb_y_sigma": 3,
                "perturb_theta_sigma": 0.1,
                "end_chars": "，。！？",
                "start_chars": "",
                "color": "#ff0000",
                "unknown_field": 123
              }
            }"##,
        )
        .unwrap();
        let loaded = load(root, &path).unwrap();
        assert_eq!(loaded.font_size, 48.0);
        assert_eq!(loaded.fill, [255, 0, 0]);
        assert_eq!(loaded.end_chars, "，。！？");
        assert_eq!(loaded.perturb_theta_sigma, 0.1);
        // 相对路径按注入的根解析，绝对路径原样保留
        assert_eq!(loaded.font_path, from_portable_path(root, "fonts/msyh.ttc"));
        assert_eq!(loaded.background_path, "D:/bg.png");
    }

    #[test]
    fn load_python_style_json_with_rgb_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("py2.json");
        std::fs::write(
            &path,
            r#"{"version": 2, "params": {"red": 1, "green": 2, "blue": 3, "font_size": 20}}"#,
        )
        .unwrap();
        let loaded = load(dir.path(), &path).unwrap();
        assert_eq!(loaded.fill, [1, 2, 3]);
        assert_eq!(loaded.font_size, 20.0);
    }

    #[test]
    fn load_invalid_color_returns_format_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad_color.json");
        // "ab中c" 去掉 '#' 后四字符共 6 字节（多字节），旧实现按字节切片会 panic；
        // 新实现应安全返回 Err(PresetError::Format(_))。
        std::fs::write(
            &path,
            r##"{"version": 2, "params": {"color": "#ab中c"}}"##,
        )
        .unwrap();
        let result = load(dir.path(), &path);
        assert!(
            matches!(result, Err(PresetError::Format(_))),
            "color 含多字节字符应返回 Format 错误，实际：{result:?}"
        );
    }

    #[test]
    fn preset_roundtrips_miswrite_fields_and_old_json_defaults() {
        use crate::core::models::MiswriteMode;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("preset.json");
        let mut p = params_in_root(root);
        p.miswrite_rate = 0.12;
        p.miswrite_rewrite_mode = MiswriteMode::Rewrite;
        save(root, &p, &path).unwrap();
        let loaded = load(root, &path).unwrap();
        assert_eq!(loaded.miswrite_rate, 0.12);
        assert_eq!(loaded.miswrite_rewrite_mode, MiswriteMode::Rewrite);
        // 旧格式预设（无新字段）应回退默认值
        let old = root.join("old.json");
        std::fs::write(&old, r#"{"version": 2, "params": {"font_size": 30}}"#).unwrap();
        let legacy = load(root, &old).unwrap();
        assert_eq!(legacy.miswrite_rate, 0.0);
        assert_eq!(legacy.miswrite_rewrite_mode, MiswriteMode::Above);
    }

    /// 回归点：相对路径的解析基准只能来自注入的 `root`。
    ///
    /// 旧实现用 `current_exe()` 自行推断基准，与壳层的候选规则不一致：
    /// 构建产物目录（`pnpm tauri dev` / `pnpm tauri build --no-bundle`）里
    /// 资源在 exe 旁的 `_up_/` 下，预设列表按仓库根列出，路径却解析到
    /// 不存在的 `target/<profile>/backgrounds|fonts` 下。
    #[test]
    fn portable_path_uses_injected_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("presets")).unwrap();
        let preset = root.join("presets").join("preset.json");
        let mut p = params_in_root(root);
        p.background_path = String::new();
        save(root, &p, &preset).unwrap();

        let raw = std::fs::read_to_string(&preset).unwrap();
        assert!(raw.contains("fonts/msyh.ttc"), "根内路径应存为相对路径：{raw}");
        assert!(
            !raw.contains(&*root.to_string_lossy()),
            "根内路径不应写入绝对路径（换机器即失效）：{raw}"
        );
        assert_eq!(load(root, &preset).unwrap().font_path, p.font_path);
    }

    #[test]
    fn path_outside_root_stays_absolute() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("assets");
        std::fs::create_dir_all(&root).unwrap();
        let outside = dir.path().join("elsewhere").join("my.ttf");
        let outside_s = outside.to_string_lossy().into_owned();
        assert_eq!(
            to_portable_path(&root, &outside_s),
            outside_s,
            "根外路径应原样保留为绝对路径"
        );
        assert_eq!(from_portable_path(&root, &outside_s), outside_s);
    }

    #[test]
    fn relative_path_resolves_against_root_and_normalizes() {
        let root = Path::new("/assets-root");
        assert_eq!(
            from_portable_path(root, "fonts/msyh.ttc"),
            root.join("fonts").join("msyh.ttc").to_string_lossy()
        );
        // `.` 与重复分隔符归一化后与平台原生分隔符一致
        assert_eq!(
            from_portable_path(root, "backgrounds/./bg.png"),
            root.join("backgrounds").join("bg.png").to_string_lossy()
        );
        assert_eq!(from_portable_path(root, ""), "");
    }

    #[test]
    fn windows_absolute_paths_are_not_rerooted() {
        // 预设跨平台分发：Windows 盘符/UNC 路径在 Linux/macOS 上不是 is_absolute()，
        // 但也不该被当成相对路径拼到资产根下（那会造出必然不存在的路径）。
        let root = Path::new("/assets-root");
        assert_eq!(
            from_portable_path(root, r"C:\Windows\Fonts\msyh.ttc"),
            r"C:\Windows\Fonts\msyh.ttc"
        );
        assert_eq!(from_portable_path(root, "D:/bg.png"), "D:/bg.png");
        assert_eq!(
            from_portable_path(root, r"\\server\share\bg.png"),
            r"\\server\share\bg.png"
        );
    }

    #[test]
    fn missing_assets_reports_only_absent_files() {
        use crate::core::models::HandwritingRole;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("fonts")).unwrap();
        let ok_font = root.join("fonts").join("ok.ttf");
        std::fs::write(&ok_font, b"x").unwrap();
        let gone_font = root.join("fonts").join("gone.ttf");

        let params = HandwritingParams {
            font_path: ok_font.to_string_lossy().into_owned(),
            background_path: root.join("backgrounds").join("gone.webp").to_string_lossy().into_owned(),
            roles: vec![HandwritingRole {
                id: 2,
                name: "红笔".into(),
                font_path: gone_font.to_string_lossy().into_owned(),
                ..HandwritingRole::default()
            }],
            ..HandwritingParams::default()
        };

        let missing = missing_assets(root, &params);
        assert_eq!(missing.len(), 2, "{missing:?}");
        assert_eq!(missing[0].label, "背景");
        assert_eq!(missing[1].label, "角色「红笔」字体");
        assert!(Path::new(&missing[1].path).is_absolute());
        assert!(missing.iter().all(|m| !m.path.is_empty()));
    }

    #[test]
    fn missing_assets_resolves_relative_paths_and_dedups() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // 预设里可能残留相对路径（旧写入侧不归一化），校验时按同一个根解析
        let params = HandwritingParams {
            font_path: "fonts/same.ttf".into(),
            background_path: "fonts/same.ttf".into(),
            ..HandwritingParams::default()
        };
        let missing = missing_assets(root, &params);
        assert_eq!(missing.len(), 1, "同一路径多处引用只应报一次：{missing:?}");
        assert_eq!(
            missing[0].path,
            root.join("fonts").join("same.ttf").to_string_lossy()
        );
    }

    #[test]
    fn test_presets_includes_strikeout_style() {
        use crate::core::models::StrikeoutStyle;
        let p = HandwritingParams {
            miswrite_strikeout_style: StrikeoutStyle::Cross,
            ..HandwritingParams::default()
        };
        let root = Path::new("/assets-root");
        let map = to_preset_map(root, &p);
        assert_eq!(map.get("miswrite_strikeout_style").unwrap().as_str().unwrap(), "cross");

        let loaded = from_preset_map(root, &map).unwrap();
        assert_eq!(loaded.miswrite_strikeout_style, StrikeoutStyle::Cross);
    }

    #[test]
    fn preset_roundtrips_roles_and_tolerates_legacy() {
        use crate::core::models::{HandwritingRole, StrikeoutStyle};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("preset.json");
        let mut p = params_in_root(root);
        p.roles = vec![
            HandwritingRole {
                id: 2,
                name: "红笔".into(),
                highlight: Some("pink".into()),
                font_path: root.join("hong.ttf").to_string_lossy().into_owned(),
                printed: false,
                font_size: Some(36.0),
                fill: Some([200, 30, 30]),
                word_spacing: Some(4.0),
                miswrite_strikeout_style: Some(StrikeoutStyle::Cross),
                ..HandwritingRole::default()
            },
            HandwritingRole {
                id: 3,
                name: "打印体 B".into(),
                printed: true,
                font_path: String::new(),
                ..HandwritingRole::default()
            },
        ];
        save(root, &p, &path).unwrap();
        let loaded = load(root, &path).unwrap();
        assert_eq!(loaded.roles, p.roles, "预设应完整往返角色配置");

        // 旧版预设（无 roles 字段）→ 空角色表
        let old = root.join("old.json");
        std::fs::write(&old, r#"{"version": 2, "params": {"font_size": 30}}"#).unwrap();
        let legacy = load(root, &old).unwrap();
        assert!(legacy.roles.is_empty());

        // roles 数组内混入非法条目：跳过而不整体失败
        let bad = root.join("bad.json");
        std::fs::write(
            &bad,
            r#"{"version": 2, "params": {"roles": [123, {"id": 7, "name": "ok", "font_path": ""}]}}"#,
        )
        .unwrap();
        let mixed = load(root, &bad).unwrap();
        assert_eq!(mixed.roles.len(), 1);
        assert_eq!(mixed.roles[0].name, "ok");
    }
}
