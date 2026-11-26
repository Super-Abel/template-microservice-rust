use application::Actor;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::response::Response;
use kit_core::{now_seconds, token_expired, token_refused};
use kit_security::SecurityError;

use crate::problems::failure;
use crate::state::AppState;

/// The caller of this request. `Actor` belongs to the application crate, so the
/// transport wraps it: a foreign type cannot implement an axum extractor. Only
/// `kit_security` verifies a signature, and nothing here trusts a claim it did not
/// check.
pub struct Caller(pub Actor);

impl FromRequestParts<AppState> for Caller {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .unwrap_or_default();
        if token.is_empty() {
            return Err(failure(&token_refused()));
        }
        match kit_security::verify(
            &state.auth.secret,
            token,
            &state.auth.audience,
            now_seconds(),
        ) {
            Ok(claims) => Ok(Caller(Actor {
                sub: claims.sub,
                org: claims.org,
                permissions: claims.permissions,
            })),
            Err(SecurityError::Expired) => Err(failure(&token_expired())),
            Err(SecurityError::Refused) => Err(failure(&token_refused())),
        }
    }
}
