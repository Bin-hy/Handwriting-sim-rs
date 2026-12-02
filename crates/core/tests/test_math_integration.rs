//! LaTeX 公式端到端：预览、PNG 导出与可恢复警告。
//!
//! 用内置 KaTeX Main 字体写临时文件作为「手写字体」，避免依赖系统字体。

use std::path::PathBuf;

use handwrite_sim::core::engine;
use handwrite_sim::core::models::HandwritingParams;
use image::{Rgb, RgbImage};

fn setup(text: &str) -> (tempfile::TempDir, HandwritingParams) {
    let dir = tempfile::tempdir().expect("临时目录");
    let font_path = dir.path().join("katex-main.ttf");
    let bytes = ratex_katex_fonts::ttf_bytes("KaTeX_Main-Regular.ttf")
        .expect("内置 KaTeX 字体缺失")
        .into_owned();
    std::fs::write(&font_path, bytes).expect("写字体");

    let bg_path = dir.path().join("bg.png");
    let mut bg = RgbImage::new(600, 400);
    for px in bg.pixels_mut() {
        *px = Rgb([255, 255, 255]);
    }
    bg.save(&bg_path).expect("写背景");

    let params = HandwritingParams {
        text: text.to_string(),
        font_path: font_path.to_string_lossy().into_owned(),
        background_path: bg_path.to_string_lossy().into_owned(),
        font_size: 36.0,
        line_spacing: 48.0,
        math_enabled: true,
        ..HandwritingParams::default()
    };
    (dir, params)
}

#[test]
fn preview_and_export_include_formula() {
    let (dir, params) = setup("a $x^2$ b");
    let preview = engine::render_all_pages_preview_with_warnings(&params, 7).expect("预览失败");
    assert_eq!(preview.pages.len(), 1);
    assert!(preview.warnings.is_empty(), "合法公式不应有警告");

    let out_dir = dir.path().join("out");
    let exported = engine::export_with_warnings(&params, &out_dir, 7).expect("导出失败");
    assert_eq!(exported.files.len(), 1);
    assert!(exported.warnings.is_empty());

    let first: PathBuf = exported.files[0].clone();
    let exported_img = image::open(&first).expect("读取导出 PNG").to_rgba8();
    assert_eq!(
        preview.pages[0].as_raw(),
        exported_img.as_raw(),
        "同 seed 预览与导出应逐像素一致"
    );
}

#[test]
fn invalid_formula_returns_warning_and_keeps_rendering() {
    let (_dir, params) = setup(r"a $\frac{1}{$ b");
    let output = engine::render_all_pages_preview_with_warnings(&params, 11).expect("预览失败");
    assert_eq!(output.pages.len(), 1);
    assert!(
        output
            .warnings
            .iter()
            .any(|w| w.kind == handwrite_sim::core::math::MathWarningKind::Parse),
        "非法公式应产生 Parse 警告"
    );
}

#[test]
fn region_formula_stays_inside_box() {
    let (_dir, mut params) = setup("");
    params.regions.push(handwrite_sim::core::models::TextRegion {
        x: 100,
        y: 100,
        w: 400,
        h: 300,
        text: r"$\frac{1}{2}$".into(),
        font_size: 40,
        page: 1,
        ..Default::default()
    });
    let output = engine::render_pages_with_warnings(&params, 7).expect("渲染失败");
    let img = &output.pages[0];
    let (w, h) = img.dimensions();
    let (mut inside, mut outside) = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel(x, y);
            if p[0] < 245 || p[1] < 245 || p[2] < 245 {
                if (100..500).contains(&x) && (100..400).contains(&y) {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    assert!(inside > 0, "框选区域内应有公式墨迹");
    assert_eq!(outside, 0, "框选区域外不应有公式墨迹");
}

#[test]
fn pdf_export_with_formula_succeeds() {
    let (dir, params) = setup(r"公式 $\frac{a}{b}$ 与 $$\sqrt{x}$$");
    let pdf = dir.path().join("formula.pdf");
    let warnings = engine::export_pdf_with_warnings(&params, &pdf, 7).expect("PDF 导出失败");
    assert!(warnings.is_empty());
    let meta = std::fs::metadata(&pdf).expect("PDF 应存在");
    assert!(meta.len() > 1024, "PDF 不应为空");
}

