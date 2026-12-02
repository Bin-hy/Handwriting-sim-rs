use axum::{
    http::{header, HeaderMap, HeaderValue},
    middleware::Next,
    extract::Request,
    response::Response,
};
use uuid::Uuid;

const SESSION_COOKIE: &str = "hw_session";
const ONE_YEAR: &str = "31536000";

#[derive(Clone, Debug)]
pub struct SessionId(pub String);

#[derive(Clone, Debug)]
pub struct RequestId(pub String);

pub async fn context(mut req: Request, next: Next) -> Response {
    let existing = cookie_value(req.headers(), SESSION_COOKIE)
        .and_then(|v| Uuid::parse_str(&v).ok())
        .map(|u| u.to_string());
    let is_new = existing.is_none();
    let session = existing.unwrap_or_else(|| Uuid::new_v4().to_string());
    let request_id = Uuid::new_v4().to_string();

    req.extensions_mut().insert(SessionId(session.clone()));
    req.extensions_mut().insert(RequestId(request_id.clone()));

    let mut res = next.run(req).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        res.headers_mut().insert("x-request-id", value);
    }
    if is_new {
        let cookie = format!(
            "{SESSION_COOKIE}={session}; Path=/; HttpOnly; SameSite=Lax; Max-Age={ONE_YEAR}"
        );
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            res.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    res
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let mut kv = part.trim().splitn(2, '=');
            let key = kv.next()?.trim();
            if key == name {
                kv.next().map(|v| v.trim().to_string())
            } else {
                None
            }
        })
}
