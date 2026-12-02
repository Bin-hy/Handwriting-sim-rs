use std::fs;
use std::path::{Path, PathBuf};

use handwrite_shared::api::{ExportJob, ExportRequest, ImportJob, UploadResponse};
use handwrite_shared::assets::AssetManifest;
use handwrite_shared::error::ApiError;
use handwrite_shared::params::UiParams;
use ts_rs::{Config, TS};

fn main() {
    if let Err(e) = run() {
        eprintln!("xtask 失败：{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("gen-types") => gen_types(),
        Some(other) => Err(format!("未知命令：{other}（可用：gen-types）").into()),
        None => Err("缺少命令（可用：gen-types）".into()),
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn gen_types() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = repo_root().join("src/generated");
    fs::create_dir_all(&out_dir)?;

    let cfg = Config::new()
        .with_out_dir(&out_dir)
        .with_large_int("number");

    UiParams::export_all(&cfg)?;
    ExportRequest::export_all(&cfg)?;
    ExportJob::export_all(&cfg)?;
    ImportJob::export_all(&cfg)?;
    UploadResponse::export_all(&cfg)?;
    AssetManifest::export_all(&cfg)?;
    ApiError::export_all(&cfg)?;

    let mut modules: Vec<String> = Vec::new();
    for entry in fs::read_dir(&out_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ts") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem != "index" {
            modules.push(stem.to_string());
        }
    }
    modules.sort();

    let mut index = String::from("// 由 `cargo run -p xtask -- gen-types` 生成，请勿手改。\n");
    for module in modules {
        index.push_str(&format!("export type * from \"./{module}\";\n"));
    }
    fs::write(out_dir.join("index.ts"), index)?;
    println!("TS 类型已生成：{}", out_dir.display());
    Ok(())
}
