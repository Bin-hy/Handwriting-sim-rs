//! 自动适配集成测试：内置元数据、合成底稿检测、解算吸附。

use std::path::Path;

use handwrite_sim::core::autofit::paper::{detect_paper_image, find_paper_profile};
use handwrite_sim::core::autofit::solver::solve_layout;
use handwrite_sim::core::autofit::{
    AutoFitOptions, AutoFitRequest, FontProfile, PaperKind,
};
use image::{Rgb, RgbImage};

fn font() -> FontProfile {
    FontProfile {
        ink_height: 0.9,
        ink_width: 0.9,
        advance: 1.0,
        left_bearing: 0.05,
        right_bearing: 0.05,
        ink_ascent: 0.8,
        descender: 0.05,
        ascent: 0.88,
        density: 0.25,
        slant: 0.0,
        cjk_coverage: 1.0,
        sampled: 20,
    }
}

fn paper(w: u32, h: u32) -> RgbImage {
    RgbImage::from_pixel(w, h, Rgb([255, 255, 255]))
}

fn h_line(img: &mut RgbImage, y: u32) {
    for x in 0..img.width() {
        for dy in 0..2 {
            img.put_pixel(x, (y + dy).min(img.height() - 1), Rgb([180, 180, 180]));
        }
    }
}

fn v_line(img: &mut RgbImage, x: u32) {
    for y in 0..img.height() {
        for dx in 0..2 {
            img.put_pixel((x + dx).min(img.width() - 1), y, Rgb([180, 180, 180]));
        }
    }
}

#[test]
fn builtin_profiles_match_assets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let a4 = find_paper_profile(&root.join("backgrounds/A4纯白.webp")).expect("A4 元数据");
    assert_eq!(a4.kind, PaperKind::Blank);
    assert_eq!(a4.paper_width_mm, Some(210.0));
    assert_eq!(a4.paper_height_mm, Some(297.0));

    let grid =
        find_paper_profile(&root.join("backgrounds/作文格子.webp")).expect("作文格子 元数据");
    assert_eq!(grid.kind, PaperKind::Grid);
    assert!(grid.grid_pitch_x.unwrap() > 100.0);

    let template = find_paper_profile(&root.join("backgrounds/桂电/桂电实验报告1.webp"))
        .expect("实验报告 元数据");
    assert_eq!(template.kind, PaperKind::Structured);
    assert!(template.confidence < 0.55);
}

#[test]
fn ruled_detection_and_solution_snap_pitch() {
    let mut img = paper(1000, 1400);
    for y in (100..=1300).step_by(120) {
        h_line(&mut img, y);
    }
    let detected = detect_paper_image(&img).unwrap();
    assert_eq!(detected.kind, PaperKind::Ruled);
    let pitch = detected.line_pitch.unwrap();
    assert!((pitch - 120.0).abs() < 3.0, "pitch={pitch}");

    let f = font();
    let solution = solve_layout(&AutoFitRequest {
        font: &f,
        paper: &detected,
        options: AutoFitOptions::default(),
    });
    assert!((solution.line_spacing + solution.font_size - pitch).abs() < 0.5);
    assert!(solution.top_margin >= 0.0);
    assert!(!solution.strict_grid);
}

#[test]
fn grid_detection_is_strict_only_for_pure_cjk() {
    let mut img = paper(800, 800);
    for v in (40..=760).step_by(80) {
        v_line(&mut img, v);
        h_line(&mut img, v);
    }
    let detected = detect_paper_image(&img).unwrap();
    assert_eq!(detected.kind, PaperKind::Grid);

    let f = font();
    let pure = solve_layout(&AutoFitRequest {
        font: &f,
        paper: &detected,
        options: AutoFitOptions::default(),
    });
    assert!(pure.strict_grid);
    assert_eq!(pure.word_spacing_sigma, 0.0);
    assert!((pure.line_spacing + pure.font_size - detected.grid_pitch_y.unwrap()).abs() < 0.5);

    let mixed = solve_layout(&AutoFitRequest {
        font: &f,
        paper: &detected,
        options: AutoFitOptions {
            text_has_mixed_width: true,
            ..AutoFitOptions::default()
        },
    });
    assert!(!mixed.strict_grid);
    assert!(mixed.notes.iter().any(|n| n.contains("漂移")));
}
