use axum::{Json, extract::State};
use handwrite_shared::error::{ApiError, ErrorCode};
use serde_json::Value;

use crate::AppState;
use crate::error::ServerError;

pub async fn manifest(State(state): State<AppState>) -> Result<Json<Value>, ServerError> {
    let path = state.assets_dir.join("manifest.json");
    let text = tokio::fs::read_to_string(&path).await.map_err(|e| {
        ApiError::with_detail(
            ErrorCode::AssetNotFound,
            "资产清单不存在",
            format!("{}：{e}", path.display()),
        )
    })?;
    let value = serde_json::from_str(&text).map_err(|e| {
        ApiError::with_detail(ErrorCode::Internal, "资产清单格式错误", e.to_string())
    })?;
    Ok(Json(value))
}
