use handwrite_shared::api::{AssetBinding, AssetSource, ExportFormat, ExportRequest};
use handwrite_shared::error::{ApiError, ErrorCode};
use handwrite_shared::params::UiParams;

#[test]
fn ui_params_uses_camel_case_and_round_trips() {
    let params = UiParams::default();
    let value = serde_json::to_value(&params).unwrap();
    assert!(value.get("fontPath").is_some());
    assert!(value.get("font_path").is_none());

    let back: UiParams = serde_json::from_value(value).unwrap();
    assert_eq!(back, params);
}

#[test]
fn export_request_asset_binding_is_tagged() {
    let req = ExportRequest {
        format: ExportFormat::Pdf,
        params: UiParams::default(),
        seed: 42,
        assets: vec![AssetBinding {
            uri: "asset://font/1".into(),
            source: AssetSource::Builtin { id: "font-1".into() },
        }],
    };
    let value = serde_json::to_value(&req).unwrap();
    assert_eq!(value["format"], "pdf");
    assert_eq!(value["assets"][0]["source"]["type"], "builtin");
    assert_eq!(value["assets"][0]["source"]["id"], "font-1");
}

#[test]
fn error_code_serializes_to_stable_string() {
    let err = ApiError::new(ErrorCode::ParamInvalid, "参数错误");
    let value = serde_json::to_value(&err).unwrap();
    assert_eq!(value["code"], "PARAM_INVALID");
    assert_eq!(value["message"], "参数错误");
    assert!(value.get("detail").is_none());
}
