//! 流式 PDF 组装：逐页渲染、压缩并写入 PDF 对象，避免全部页面像素同时驻留内存。

use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{dictionary, Document, Object, Stream};

use crate::core::engine::{self, render_planned_page_with_provider, EngineError};
use crate::core::models::HandwritingParams;
use crate::core::resource::ResourceProvider;

const EXPORT_DPI: f32 = 300.0;

/// 逐页渲染并流式组装 300 DPI 位图 PDF，每页完成后回调 `on_progress(已完成页数, 总页数)`。
pub fn export_pdf_streaming_with<F>(
    provider: &dyn ResourceProvider,
    params: &HandwritingParams,
    seed: u64,
    mut on_progress: F,
) -> Result<Vec<u8>, EngineError>
where
    F: FnMut(usize, usize),
{
    let plans = engine::plan_pages(provider, params, seed)?;
    let total = plans.len();
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut page_ids = Vec::with_capacity(total);

    for (index, plan) in plans.iter().enumerate() {
        let page = render_planned_page_with_provider(provider, plan)?;
        let (width, height) = page.dimensions();
        let raw = page.as_raw();
        let mut rgb = Vec::with_capacity(raw.len() / 4 * 3);
        for px in raw.chunks_exact(4) {
            rgb.extend_from_slice(&[px[0], px[1], px[2]]);
        }
        drop(page);

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
        encoder
            .write_all(&rgb)
            .map_err(|e| EngineError::Pdf(format!("压缩页面图像失败：{e}")))?;
        let compressed = encoder
            .finish()
            .map_err(|e| EngineError::Pdf(format!("压缩页面图像失败：{e}")))?;
        drop(rgb);

        let w_pt = width as f32 * 25.4 / EXPORT_DPI * 72.0 / 25.4;
        let h_pt = height as f32 * 25.4 / EXPORT_DPI * 72.0 / 25.4;
        let name = format!("Im{}", index + 1);
        let image_id = doc.add_object(
            Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => width as i64,
                    "Height" => height as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "Filter" => "FlateDecode",
                    "Interpolate" => true,
                },
                compressed,
            )
            .with_compression(false),
        );
        let content = format!("q {:.4} 0 0 {:.4} 0 0 cm /{} Do Q", w_pt, h_pt, name);
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => Object::Reference(pages_id),
            "MediaBox" => vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(w_pt),
                Object::Real(h_pt),
            ],
            "Resources" => dictionary! {
                "XObject" => dictionary! {
                    name => Object::Reference(image_id),
                },
            },
            "Contents" => Object::Reference(content_id),
        });
        page_ids.push(page_id);
        on_progress(index + 1, total);
    }

    let kids: Vec<Object> = page_ids.iter().map(|id| Object::Reference(*id)).collect();
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => total as i64,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => Object::Reference(pages_id),
    });
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| EngineError::Pdf(format!("写入 PDF 字节失败：{e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::engine::plan_pages;
    use crate::core::resource::FsProvider;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;
    use std::path::PathBuf;

    fn system_font() -> Option<PathBuf> {
        const CANDIDATES: &[&str] = &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
            r"C:\Windows\Fonts\simkai.ttf",
            r"C:\Windows\Fonts\arial.ttf",
            r"/System/Library/Fonts/PingFang.ttc",
            r"/System/Library/Fonts/Hiragino Sans GB.ttc",
            r"/System/Library/Fonts/STHeiti Medium.ttc",
            r"/System/Library/Fonts/Supplemental/Songti.ttc",
            r"/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        CANDIDATES
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }

    fn white_bg_png() -> Vec<u8> {
        let img = RgbImage::from_pixel(400, 300, Rgb([255, 255, 255]));
        let mut cursor = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut cursor, ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    #[test]
    fn streaming_pdf_assembles_two_pages_with_progress() {
        let Some(font) = system_font() else {
            eprintln!("跳过：未找到系统 CJK 字体");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let bg = dir.path().join("bg.png");
        std::fs::write(&bg, white_bg_png()).unwrap();

        let mut params = HandwritingParams {
            font_path: font.to_string_lossy().into_owned(),
            background_path: bg.to_string_lossy().into_owned(),
            font_size: 30.0,
            line_spacing: 40.0,
            ..HandwritingParams::default()
        };
        let seed = 9u64;
        let mut repeat = 1;
        loop {
            params.text = "流式 PDF 分页测试。".repeat(repeat);
            let count = plan_pages(&FsProvider, &params, seed).unwrap().len();
            if count == 2 {
                break;
            }
            assert!(repeat < 500, "无法构造恰好 2 页的文本");
            repeat += 1;
        }

        let mut progress = Vec::new();
        let pdf = export_pdf_streaming_with(&FsProvider, &params, seed, |done, total| {
            progress.push((done, total));
        })
        .unwrap();
        assert_eq!(progress, vec![(1, 2), (2, 2)]);
        assert!(pdf.starts_with(b"%PDF"));

        let doc = Document::load_mem(&pdf).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 2);
        let expected_w = 400.0 * 72.0 / 300.0;
        let expected_h = 300.0 * 72.0 / 300.0;
        for (_, page_id) in pages {
            let page = doc.get_dictionary(page_id).unwrap();
            let media_box = page.get(b"MediaBox").unwrap().as_array().unwrap();
            assert_eq!(media_box.len(), 4);
            let w = media_box[2].as_float().unwrap();
            let h = media_box[3].as_float().unwrap();
            assert!((w - expected_w).abs() < 0.01);
            assert!((h - expected_h).abs() < 0.01);

            let resources = page.get(b"Resources").unwrap().as_dict().unwrap();
            let xobjects = resources.get(b"XObject").unwrap().as_dict().unwrap();
            let (_, image_ref) = xobjects.iter().next().unwrap();
            let image_id = image_ref.as_reference().unwrap();
            let image_obj = doc.get_object(image_id).unwrap();
            let stream = image_obj.as_stream().unwrap();
            assert_eq!(
                stream.dict.get(b"Interpolate").unwrap(),
                &Object::Boolean(true)
            );
            assert_eq!(stream.dict.get(b"Width").unwrap().as_i64().unwrap(), 400);
            assert_eq!(stream.dict.get(b"Height").unwrap().as_i64().unwrap(), 300);
            assert_eq!(
                stream.dict.get(b"ColorSpace").unwrap().as_name().unwrap(),
                b"DeviceRGB"
            );
            assert_eq!(
                stream.dict.get(b"BitsPerComponent").unwrap().as_i64().unwrap(),
                8
            );
            assert_eq!(
                stream.dict.get(b"Filter").unwrap().as_name().unwrap(),
                b"FlateDecode"
            );
            let plain = stream.get_plain_content().unwrap();
            assert_eq!(plain.len(), 400 * 300 * 3);
        }
    }
}

