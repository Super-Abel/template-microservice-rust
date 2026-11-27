//! One bounded read of the request body, and the only place a size limit is a fact.
//!
//! `Bytes` would do the same job and refuse the same request, but it answers with axum's plain
//! text: `413 Failed to buffer the request body: length limit exceeded`. A client that maps a
//! refusal to a message by `type` reads a different shape here than everywhere else, so the
//! extractor returns the problem document itself.
//!
//! The counting is deliberate rather than `body::to_bytes(inner, limit)`: the cap has to stop the
//! read at the frame that crosses it, or the oversized body is buffered first and refused after,
//! which is the cost the cap exists to avoid.

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::header::CONTENT_LENGTH;
use axum::http::HeaderMap;
use axum::response::Response;
use http_body_util::BodyExt;
use kit_core::{body_invalid, body_too_large};

use crate::problems::failure;
use crate::state::AppState;

/// The limit axum runs with by default, named here so the Python skeleton can refuse the same
/// request at the same size instead of inheriting a framework constant nobody reads.
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// The octets a route was handed, before any parser saw them. Hashed as is — an idempotency
/// comparison is over what the client sent, not over a normalised document — and the route owns
/// what they mean.
pub struct RawBody(pub Bytes);

impl FromRequest<AppState> for RawBody {
    type Rejection = Response;

    async fn from_request(request: Request, _state: &AppState) -> Result<Self, Self::Rejection> {
        let (parts, mut body) = request.into_parts();

        // A declared length is the cheapest refusal there is: the body never has to arrive for a
        // client to be told it is too large. Absent (chunked) or unreadable, the frame loop below
        // still bounds the read, so this is only an optimisation.
        if declared_too_large(&parts.headers) {
            return Err(failure(&body_too_large()));
        }

        let mut raw = Vec::new();
        while let Some(frame) = body.frame().await {
            let Ok(frame) = frame else {
                return Err(failure(&body_invalid()));
            };
            if let Some(chunk) = frame.data_ref() {
                if raw.len() + chunk.len() > MAX_BODY_BYTES {
                    return Err(failure(&body_too_large()));
                }
                raw.extend_from_slice(chunk);
            }
        }
        Ok(RawBody(Bytes::from(raw)))
    }
}

fn declared_too_large(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok())
        .is_some_and(|declared| declared > MAX_BODY_BYTES)
}
