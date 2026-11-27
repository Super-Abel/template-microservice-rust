use application::Actor;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::HeaderMap;
use axum::response::Response;
use kit_core::{now_seconds, token_expired, token_refused, DomainError};
use kit_security::SecurityError;

use crate::problems::{failure, header};
use crate::state::AppState;

/// The caller of this request, from its bearer token. One path for both doors: a REST handler
/// reaches it through `Caller`, the GraphQL handler calls it directly, so a token cannot be
/// accepted on one surface and refused on the other. Only `kit_security` verifies a signature,
/// and nothing here trusts a claim it did not check.
pub fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<Actor, DomainError> {
    let token = header(headers, AUTHORIZATION.as_str())
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default();
    if token.is_empty() {
        return Err(token_refused());
    }
    match kit_security::verify(
        &state.auth.secret,
        token,
        &state.auth.audience,
        now_seconds(),
    ) {
        Ok(claims) => Ok(Actor {
            sub: claims.sub,
            org: claims.org,
            permissions: claims.permissions,
        }),
        Err(SecurityError::Expired) => Err(token_expired()),
        Err(SecurityError::Refused) => Err(token_refused()),
    }
}

/// `Actor` belongs to the application crate, so the transport wraps it: a foreign type cannot
/// implement an axum extractor.
pub struct Caller(pub Actor);

impl FromRequestParts<AppState> for Caller {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        authenticate(state, &parts.headers)
            .map(Caller)
            .map_err(|error| failure(&error))
    }
}
