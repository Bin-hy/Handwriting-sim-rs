//! 资产根目录策略（**唯一真源**）。
//!
//! 预设 JSON 里的字体/背景写的是相对路径，解析基准就是这里的「资产根」。
//! 这段策略必须只有一份：核心库 `handwrite_sim::core::presets` 改为通过参数接收
//! 根目录、自身不做任何环境推断。此前 core 用 `current_exe()` 自行推断、本层又有
//! 另一套「exe 旁没有 presets/ 就回退仓库根」的规则，两者在
//! 「构建输出目录内直接运行」时给出不同的根：预设列表能列出来（按仓库根），
//! 字体/背景却被解析到并不存在的 `target/<profile>/backgrounds` 与
//! `target/<profile>/fonts`——`tauri.conf.json` 的 `resources` 引用的是
//! `src-tauri/` 之外的目录，Tauri 会把它们放在构建产物目录的 `_up_/` 下。
//!
//! 现在只有一处判断，候选顺序确定、可解释、可单测（见文件末尾）。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use handwrite_sim::core::presets;

/// 显式覆盖资产根（自定义布局、自动化测试用）。
pub const ENV_OVERRIDE: &str = "HANDWRITE_SIM_ASSETS_ROOT";

/// 进程内只解析一次：避免运行期目录被增删导致「列预设」与「解析预设路径」
/// 用了两个不同的根——那正是本次修复要消灭的那类不一致。
static ROOT: OnceLock<(PathBuf, &'static str)> = OnceLock::new();

fn resolved() -> &'static (PathBuf, &'static str) {
    ROOT.get_or_init(|| pick_root(env_override(), exe_dir().as_deref(), dev_root().as_deref()))
}

/// 资产根目录（预设/背景/字体的解析基准）。
pub fn root() -> &'static Path {
    resolved().0.as_path()
}

/// 命中的候选说明（日志与自检展示，便于用户贴出来排查）。
pub fn root_source() -> &'static str {
    resolved().1
}

/// 预设目录。
pub fn presets_dir() -> PathBuf {
    root().join("presets")
}

fn env_override() -> Option<PathBuf> {
    std::env::var_os(ENV_OVERRIDE)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

/// 开发构建下的工作区根：`pnpm tauri dev` 时直接读工作区里的 `presets/`，
/// 便于实时改预设而不用重新拷贝资源。
///
/// release 构建不提供该候选：发布二进制不该把**构建机上**的路径当运行期基准，
/// 既无意义（用户机器上没有那个目录），也会把构建环境路径写进分发包。
#[cfg(debug_assertions)]
fn dev_root() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    Some(std::fs::canonicalize(&dir).unwrap_or(dir))
}

#[cfg(not(debug_assertions))]
fn dev_root() -> Option<PathBuf> {
    None
}

/// 候选顺序（第一个含 `presets/` 的目录胜出）：
///
/// 1. `$HANDWRITE_SIM_ASSETS_ROOT` —— 显式指定，不做存在性校验（用户说了算）
/// 2. exe 旁 —— 便携包布局（README：exe + `presets/` + `backgrounds/` + `fonts/`）
/// 3. 仓库根 —— 仅开发构建，见 [`dev_root`]
/// 4. `exe/_up_` —— Tauri 把 `src-tauri/` 之外的 `resources` 落在这里；
///    `pnpm tauri dev` 与 `pnpm tauri build --no-bundle` 的产物目录都是这个形态
/// 5. 兜底 exe 目录 —— 此时预设列表为空并打日志，**不再**回退到构建机路径
///
/// 便携布局优先于构建产物布局：真实发布形态不该被构建残留影响。
fn pick_root(
    env_override: Option<PathBuf>,
    exe_dir: Option<&Path>,
    dev_root: Option<&Path>,
) -> (PathBuf, &'static str) {
    if let Some(dir) = env_override {
        return (dir, "环境变量 HANDWRITE_SIM_ASSETS_ROOT");
    }
    if let Some(dir) = exe_dir {
        if has_presets(dir) {
            return (dir.to_path_buf(), "exe 旁（便携包）");
        }
    }
    if let Some(dir) = dev_root {
        if has_presets(dir) {
            return (dir.to_path_buf(), "仓库根（开发构建）");
        }
    }
    if let Some(dir) = exe_dir {
        let up = dir.join("_up_");
        if has_presets(&up) {
            return (up, "构建产物资源目录（_up_）");
        }
    }
    (
        exe_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")),
        "兜底：exe 目录（未找到 presets/）",
    )
}

fn has_presets(dir: &Path) -> bool {
    dir.join("presets").is_dir()
}

/// `handwrite-sim --check-assets`：无界面自检。
///
/// 打印资产根与每个预设的资源解析结果，存在缺失（或无法载入）时返回非零退出码。
/// 用途：本地排查「预设路径指向不存在的文件」、让用户贴出可诊断的输出、CI 里对
/// 便携布局与构建产物布局各跑一次。GUI 程序无法在 CI 里点开，但自检不需要 GUI。
pub fn self_check() -> i32 {
    let root = root();
    println!("资产根目录: {}（命中：{}）", root.display(), root_source());
    let dir = presets_dir();
    println!("预设目录: {}", dir.display());

    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().map(|e| e == "json").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    println!("预设数量: {}", files.len());

    let mut bad = 0usize;
    for path in &files {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match presets::load(root, path) {
            Ok(params) => {
                let missing = presets::missing_assets(root, &params);
                if missing.is_empty() {
                    println!("  [ok]   {name}");
                } else {
                    bad += 1;
                    for m in missing {
                        println!("  [缺失] {name} → {}：{}", m.label, m.path);
                    }
                }
            }
            Err(e) => {
                bad += 1;
                println!("  [错误] {name} → {e}");
            }
        }
    }

    if files.is_empty() {
        println!("提示：该目录下没有预设文件，请确认 exe 旁是否有 presets/（便携包），");
        println!("      或设置 {ENV_OVERRIDE} 指向资源目录。");
    }
    if bad == 0 {
        println!("全部预设引用的字体/背景均存在");
        0
    } else {
        println!("{bad} 个预设存在缺失或无法载入的资源");
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 建一个含 `presets/` 的目录，模拟一套资源布局。
    fn layout(base: &Path, name: &str) -> PathBuf {
        let dir = base.join(name);
        std::fs::create_dir_all(dir.join("presets")).unwrap();
        dir
    }

    /// 回归点：`pnpm tauri dev` / `pnpm tauri build --no-bundle` 的产物目录里，
    /// 资源在 exe 旁的 `_up_/` 下。旧实现判定「exe 旁没有 presets/ ⇒ 非便携模式」
    /// 后回退仓库根，而 core 仍按 exe 目录解析相对路径，于是预设能列出、
    /// 字体/背景却指向不存在的 `target/<profile>/`。
    #[test]
    fn picks_up_dir_for_tauri_build_output() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("target/release");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let up = layout(&exe_dir, "_up_");

        let (root, source) = pick_root(None, Some(&exe_dir), None);
        assert_eq!(root, up);
        assert!(source.contains("_up_"), "命中来源应可诊断：{source}");
    }

    /// 便携包布局优先：真实发布形态（exe + presets/）不该被构建残留影响。
    #[test]
    fn portable_dir_wins_over_up_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = layout(tmp.path(), "portable");
        layout(&exe_dir, "_up_");

        let (root, source) = pick_root(None, Some(&exe_dir), None);
        assert_eq!(root, exe_dir);
        assert!(source.contains("便携包"), "{source}");
    }

    /// 开发构建读工作区（实时改预设），该候选优先于构建产物里的资源副本。
    #[test]
    fn dev_root_wins_over_up_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("target/debug");
        std::fs::create_dir_all(&exe_dir).unwrap();
        layout(&exe_dir, "_up_");
        let repo = layout(tmp.path(), "repo");

        let (root, source) = pick_root(None, Some(&exe_dir), Some(&repo));
        assert_eq!(root, repo);
        assert!(source.contains("开发构建"), "{source}");
    }

    /// 显式指定优先于一切，且不要求目录存在（用户说了算）。
    #[test]
    fn env_override_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = layout(tmp.path(), "portable");
        let custom = tmp.path().join("custom-assets");

        let (root, _) = pick_root(Some(custom.clone()), Some(&exe_dir), None);
        assert_eq!(root, custom);
    }

    /// 什么候选都没有时兜底为 exe 目录（预设列表为空），
    /// 而不是回退到构建机上的仓库路径。
    #[test]
    fn falls_back_to_exe_dir_when_nothing_found() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("nowhere");
        std::fs::create_dir_all(&exe_dir).unwrap();

        let (root, source) = pick_root(None, Some(&exe_dir), None);
        assert_eq!(root, exe_dir);
        assert!(source.contains("兜底"), "{source}");
    }

    /// release 二进制不得依赖 `CARGO_MANIFEST_DIR`：那是构建机的路径。
    #[test]
    fn dev_root_only_available_in_debug_builds() {
        #[cfg(debug_assertions)]
        assert!(dev_root().is_some(), "开发构建应提供工作区根候选");
        #[cfg(not(debug_assertions))]
        assert!(dev_root().is_none(), "release 构建不应把构建机路径当运行期基准");
    }
}
