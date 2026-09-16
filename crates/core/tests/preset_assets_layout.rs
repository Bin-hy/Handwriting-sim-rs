//! 随仓库分发的预设必须与实际资源布局自洽。
//!
//! 背景（`backgrounds/`）随仓库分发，所以预设引用的背景必须真实存在；
//! 字体（`fonts/`）按版权原因不入库、由用户自备（见 `.gitignore` 与
//! `packaging/fonts-README.txt`），因此只要求字体路径写成**相对路径**，
//! 不要求文件存在。
//!
//! 这层测试拦的是「预设数据与资源布局脱节、或把机器专有路径提交进来」；
//! 「解析基准取错」由 `src-tauri/src/assets.rs` 的策略单测覆盖
//! （它在 `_up_` 布局下取 exe 旁的资源目录）。
//!
//! 注意断言的是**预设文件里的原始字符串**：`presets::load` 会把相对路径
//! 解析成绝对路径，看解析结果无法判断原始写法是否符合便携约定。

use std::path::{Component, Path, PathBuf};

use handwrite_sim::core::presets;
use serde_json::Value;

/// 仓库根 = `crates/core/../..`（去掉 `..` 便于错误信息里直接阅读）
fn repo_root() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    std::fs::canonicalize(&dir).unwrap_or(dir)
}

/// 取预设文件里所有的字体路径原始写法（主字体 + 各角色字体）。
fn raw_font_paths(params: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(p) = params.get("font_path").and_then(Value::as_str) {
        out.push(("font_path".to_string(), p.to_string()));
    }
    if let Some(roles) = params.get("roles").and_then(Value::as_array) {
        for role in roles {
            let name = role.get("name").and_then(Value::as_str).unwrap_or("?");
            if let Some(p) = role.get("font_path").and_then(Value::as_str) {
                out.push((format!("角色「{name}」font_path"), p.to_string()));
            }
        }
    }
    out
}

#[test]
fn shipped_presets_reference_existing_backgrounds_and_portable_fonts() {
    let root = repo_root();
    let preset_dir = root.join("presets");
    assert!(preset_dir.is_dir(), "仓库应带有 presets/ 目录：{}", preset_dir.display());

    let mut checked = 0usize;
    let mut problems: Vec<String> = Vec::new();

    for entry in std::fs::read_dir(&preset_dir).expect("读取 presets/ 失败") {
        let path = entry.expect("读取 presets/ 条目失败").path();
        if path.extension().map(|e| e != "json").unwrap_or(true) {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).expect("读取预设失败");
        let value: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{name} 不是合法 JSON：{e}"));
        let params = value
            .get("params")
            .unwrap_or_else(|| panic!("{name} 缺少 params 字段"));
        checked += 1;

        // 1) 字体必须是相对路径：绝对路径意味着这份预设只能在本机用
        for (label, raw) in raw_font_paths(params) {
            if raw.is_empty() {
                continue;
            }
            if Path::new(&raw).is_absolute() {
                problems.push(format!("{name}: {label} 应为相对路径，实际 {raw}"));
            } else if Path::new(&raw)
                .components()
                .any(|c| matches!(c, Component::ParentDir))
            {
                problems.push(format!("{name}: {label} 不应越出资产根（{raw}）"));
            }
        }

        // 2) 背景随仓库分发，必须真实存在
        if let Some(raw) = params.get("background_path").and_then(Value::as_str) {
            if !raw.is_empty() {
                let resolved = presets::from_portable_path(&root, raw);
                if !Path::new(&resolved).is_file() {
                    problems.push(format!("{name}: background_path 不存在 {resolved}"));
                }
            }
        }
    }

    assert!(checked > 0, "presets/ 下没有可校验的预设");
    assert!(
        problems.is_empty(),
        "随包预设与资源布局不自洽：\n{}",
        problems.join("\n")
    );
}
