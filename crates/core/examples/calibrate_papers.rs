//! 扫描底稿目录，生成内置离线元数据。
//!
//! 用法：
//! `cargo run -p handwrite-sim --example calibrate_papers -- backgrounds backgrounds/paper_profiles.json`

use std::path::{Path, PathBuf};

use handwrite_sim::core::autofit::paper::detect_paper_path;
use handwrite_sim::core::autofit::{PaperKind, ProfileSource};

fn main() {
    let mut args = std::env::args().skip(1);
    let input = args.next().unwrap_or_else(|| "backgrounds".to_string());
    let output = args
        .next()
        .unwrap_or_else(|| format!("{input}/paper_profiles.json"));
    let input = PathBuf::from(input);
    let output = PathBuf::from(output);

    let mut files = Vec::new();
    collect(&input, &mut files);
    files.sort();

    let mut profiles = serde_json::Map::new();
    for path in files {
        let key = path
            .strip_prefix(&input)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        match detect_paper_path(&path) {
            Ok(mut profile) => {
                if curated_structured(&key) {
                    profile.kind = PaperKind::Structured;
                    profile.confidence = 0.20;
                    profile.line_pitch = None;
                    profile.first_line_y = None;
                    profile.grid_pitch_x = None;
                    profile.grid_pitch_y = None;
                    profile.grid_origin_x = None;
                    profile.grid_origin_y = None;
                }
                profile.source = ProfileSource::Offline;
                println!(
                    "{key}: {:?} conf={:.2} pitch={:?} grid={:?} mm={:?}",
                    profile.kind,
                    profile.confidence,
                    profile.line_pitch,
                    profile.grid_pitch_x,
                    profile
                        .paper_width_mm
                        .zip(profile.paper_height_mm)
                );
                profiles.insert(key, serde_json::to_value(profile).unwrap());
            }
            Err(e) => eprintln!("{key}: 跳过（{e}）"),
        }
    }

    let manifest = serde_json::json!({
        "version": 1,
        "profiles": profiles,
    });
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(&output, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    println!("写入 {}", output.display());
}

/// 学校模板/表单类内置底稿：规则线条无法可靠区分表格与信纸，离线阶段直接标记为结构化。
fn curated_structured(key: &str) -> bool {
    key.contains("桂电/")
        || key.contains("西安交大/")
        || key.contains("湖南涉外经济学院")
        || key.contains("红纸参数")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if matches!(
            ext.as_deref(),
            Some("png" | "jpg" | "jpeg" | "webp" | "bmp")
        ) {
            out.push(path);
        }
    }
}
