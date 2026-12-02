//! 统一错误码与 API 错误结构。

use serde::{Deserialize, Serialize};

/// 前后端共用的稳定错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ParamInvalid,
    FontInvalid,
    AssetNotFound,
    UnsupportedType,
    UploadTooLarge,
    TooManyPages,
    PdfEncrypted,
    PdfCorrupt,
    DocConvertFailed,
    RenderTimeout,
    QueueFull,
    RateLimited,
    EntitlementRequired,
    StorageError,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(code: ErrorCode, message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: Some(detail.into()),
        }
    }
}
