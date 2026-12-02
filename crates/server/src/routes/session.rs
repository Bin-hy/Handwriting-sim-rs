use axum::{extract::Extension, Json};
use serde_json::{json, Value};

use crate::middleware::context::SessionId;

pub async fn session(Extension(session): Extension<SessionId>) -> Json<Value> {
    Json(json!({ "ok": true, "sessionId": session.0 }))
}
