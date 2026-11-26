use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use kit_core::DomainError;

/// The single error shape of this API: RFC 9457 `application/problem+json` carrying the
/// stable `urn:kit:error:<code>` type. Handlers return this instead of a bare string.
pub fn failure(error: &DomainError) -> Response {
    let body = kit_web::problem(error.status, error.code, error.detail);
    let mut response = axum::Json(body).into_response();
    *response.status_mut() = StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_REQUEST);
    response.headers_mut().insert(
        CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/problem+json"),
    );
    response
}

/// Header lookup for the write routes. `HeaderMap` is axum's, so the map stays here.
pub fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}
