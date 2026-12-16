//! wasm-bindgen 渲染外壳。
//!
//! 浏览器把字体/背景字节放进 [`MemoryProvider`]，再用 `UiParams` JSON 请求预览或本地 PDF 导出。
//! PNG 打包与 PDF 导入在服务端完成。

use handwrite_sim::core::autofit::{
    self, AutoFitOptions, AutoFitOutput, AutoFitRequest, FontProfile, PaperProfile,
};
use handwrite_sim::core::{docx_io, engine};
use handwrite_sim::core::plan::PagePlan;
use handwrite_sim::core::resource::{MemoryProvider, ResourceProvider};
use handwrite_shared::params::{DocxImportOutput, UiParagraph, UiParams};
use js_sys::{Array, Object, Reflect, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Renderer {
    provider: MemoryProvider,
    font_profiles: RefCell<HashMap<String, FontProfile>>,
    paper_profiles: RefCell<HashMap<String, PaperProfile>>,
}

#[wasm_bindgen]
impl Renderer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Renderer {
        console_error_panic_hook::set_once();
        Self {
            provider: MemoryProvider::new(),
            font_profiles: RefCell::new(HashMap::new()),
            paper_profiles: RefCell::new(HashMap::new()),
        }
    }

    /// 注册资源字节：字体用 `asset://font/<id>`，背景用 `asset://image/<id>`。
    pub fn put_asset(&mut self, uri: &str, bytes: &[u8]) {
        self.provider.insert(uri, bytes.to_vec());
        self.font_profiles.borrow_mut().clear();
        self.paper_profiles.borrow_mut().clear();
    }

    pub fn clear_assets(&mut self) {
        self.provider.clear();
        self.font_profiles.borrow_mut().clear();
        self.paper_profiles.borrow_mut().clear();
    }

    /// 标定字体与底稿并解算布局，返回 `AutoFitOutput` JSON。
    /// `options_json`：`{ textHasMixedWidth, miswriteRate }`。
    pub fn auto_fit(
        &self,
        font_uri: &str,
        background_uri: &str,
        options_json: &str,
    ) -> Result<String, JsValue> {
        let options: AutoFitOptions =
            serde_json::from_str(options_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let font_bytes = self.provider.read(font_uri).map_err(js_err)?;
        let background_bytes = self.provider.read(background_uri).map_err(js_err)?;

        let font = {
            let mut cache = self.font_profiles.borrow_mut();
            if let Some(profile) = cache.get(font_uri) {
                profile.clone()
            } else {
                let profile = autofit::calibrate_font_bytes(font_bytes)
                    .map_err(|e| JsValue::from_str(&e.to_string()))?;
                cache.insert(font_uri.to_string(), profile.clone());
                profile
            }
        };
        let paper = {
            let mut cache = self.paper_profiles.borrow_mut();
            if let Some(profile) = cache.get(background_uri) {
                profile.clone()
            } else {
                let profile = autofit::paper::detect_paper_bytes(&background_bytes)
                    .map_err(|e| JsValue::from_str(&e.to_string()))?;
                cache.insert(background_uri.to_string(), profile.clone());
                profile
            }
        };
        let solution = autofit::solver::solve_layout(&AutoFitRequest {
            font: &font,
            paper: &paper,
            options,
        });
        let out = AutoFitOutput {
            font,
            paper,
            solution,
        };
        serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// 页面总数（用于分页控件）。
    pub fn page_count(&self, params_json: &str, seed: u64) -> Result<usize, JsValue> {
        let params = parse_params(params_json)?;
        let plans = engine::plan_pages(&self.provider, &params, seed).map_err(js_err)?;
        Ok(plans.len())
    }

    /// 渲染单页，返回 PNG 字节。`page` 从 0 开始。
    pub fn render_page(&self, params_json: &str, page: usize, seed: u64) -> Result<Vec<u8>, JsValue> {
        let params = parse_params(params_json)?;
        let plans = engine::plan_pages(&self.provider, &params, seed).map_err(js_err)?;
        let plan = plans
            .get(page)
            .ok_or_else(|| JsValue::from_str("PAGE_OUT_OF_RANGE"))?;
        render_plan_png(&self.provider, plan)
    }

    /// 渲染所有页，返回 `{ pageCount, pages: [{ png: Uint8Array, width, height }] }`。
    pub fn render_preview(&self, params_json: &str, seed: u64) -> Result<JsValue, JsValue> {
        let params = parse_params(params_json)?;
        let plans = engine::plan_pages(&self.provider, &params, seed).map_err(js_err)?;
        let pages = Array::new();
        for plan in &plans {
            let png = render_plan_png(&self.provider, plan)?;
            pages.push(&page_object(&png, plan.width as u32, plan.height as u32)?.into());
        }
        let result = Object::new();
        set(&result, "pageCount", &JsValue::from_f64(plans.len() as f64))?;
        set(&result, "pages", &pages.into())?;
        Ok(result.into())
    }

    /// 逐页渲染并组装 300 DPI PDF 字节；每页完成后回调 `on_progress(currentPage, totalPages)`。
    pub fn export_pdf(
        &self,
        params_json: &str,
        seed: u64,
        on_progress: &js_sys::Function,
    ) -> Result<Vec<u8>, JsValue> {
        let params = parse_params(params_json).map_err(|e| {
            JsValue::from_str(&format!(
                "EXPORT_PDF_FAILED: {}",
                e.as_string().unwrap_or_else(|| "参数解析失败".to_string())
            ))
        })?;
        handwrite_sim::core::pdf_stream::export_pdf_streaming_with(
            &self.provider,
            &params,
            seed,
            |current, total| {
                let _ = on_progress.call2(
                    &JsValue::UNDEFINED,
                    &JsValue::from_f64(current as f64),
                    &JsValue::from_f64(total as f64),
                );
            },
        )
        .map_err(|e| JsValue::from_str(&format!("EXPORT_PDF_FAILED: {e}")))
    }

    /// 本地解析 docx 段落，返回 `DocxImportOutput` JSON。
    pub fn parse_docx(&self, bytes: &[u8], font_size: f32) -> Result<String, JsValue> {
        let paras = docx_io::load_paragraphs_from_bytes(bytes, font_size)
            .map_err(|e| JsValue::from_str(&e))?;
        let doc_font_family = docx_io::detect_doc_font_family(&paras);
        let paragraphs: Vec<UiParagraph> = paras
            .iter()
            .map(|p| UiParagraph::from_paragraph_with_font_size(p, font_size))
            .collect();
        let out = DocxImportOutput {
            paragraphs,
            doc_font_family,
        };
        serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

fn parse_params(json: &str) -> Result<handwrite_sim::core::models::HandwritingParams, JsValue> {
    let ui: UiParams = serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    ui.to_handwriting_params().map_err(|e| JsValue::from_str(&e))
}

fn render_plan_png(
    provider: &dyn handwrite_sim::core::resource::ResourceProvider,
    plan: &PagePlan,
) -> Result<Vec<u8>, JsValue> {
    let page = engine::render_planned_page_with_provider(provider, plan).map_err(js_err)?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(page)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| JsValue::from_str(&format!("PNG_ENCODE_FAILED: {e}")))?;
    Ok(cursor.into_inner())
}

fn page_object(png: &[u8], width: u32, height: u32) -> Result<Object, JsValue> {
    let obj = Object::new();
    let bytes = Uint8Array::from(png);
    set(&obj, "png", &bytes.into())?;
    set(&obj, "width", &JsValue::from_f64(width as f64))?;
    set(&obj, "height", &JsValue::from_f64(height as f64))?;
    Ok(obj)
}

fn set(obj: &Object, key: &str, value: &JsValue) -> Result<(), JsValue> {
    Reflect::set(obj, &JsValue::from_str(key), value).map(|_| ())
}

fn js_err(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}
