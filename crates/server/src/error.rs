use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use handwrite_shared::error::{ApiError, ErrorCode};

pub struct ServerError(pub ApiError);

impl From<ApiError> for ServerError {
    fn from(value: ApiError) -> Self {
        Self(value)
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        let status = match self.0.code {
            ErrorCode::ParamInvalid
            | ErrorCode::FontInvalid
            | ErrorCode::UnsupportedType
            | ErrorCode::TooManyPages
            | ErrorCode::PdfCorrupt => StatusCode::BAD_REQUEST,
            ErrorCode::AssetNotFound => StatusCode::NOT_FOUND,
            ErrorCode::UploadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::EntitlementRequired => StatusCode::PAYMENT_REQUIRED,
            ErrorCode::QueueFull => StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::RenderTimeout => StatusCode::GATEWAY_TIMEOUT,
            ErrorCode::PdfEncrypted => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::DocConvertFailed => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::StorageError | ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(self.0)).into_response()
    }
}
