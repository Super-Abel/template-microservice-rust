use std::collections::BTreeMap;

use application::{create_sample, delete_sample, get_sample, list_samples, update_sample};
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderValue, ETAG, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::Sample;
use kit_core::{
    body_hash, body_invalid, idempotency_key_required, if_match_invalid, if_match_required,
    limit_invalid, DomainError,
};
use serde::{Deserialize, Serialize};

use crate::auth::Caller;
use crate::body::RawBody;
use crate::contract::{cursor_after, page_limit, DEFAULT_LIMIT};
use crate::graphql;
use crate::problems::{failure, header};
use crate::state::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        // The only open routes, and they say so: a load balancer must read them without a
        // token. Everything else resolves a caller first.
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .route("/health/ports", get(ports))
        .route("/template/samples", post(create).get(list))
        .route(
            "/template/samples/{id}",
            get(read).patch(update).delete(remove),
        )
        // The second door over the same use cases. A document arrives by POST only; the GET
        // answer is the development console or nothing.
        .route("/graphql", get(graphql::ide).post(graphql::execute))
        .with_state(state)
}

async fn live() -> StatusCode {
    StatusCode::OK
}

/// `503` on a failed probe: a readiness gate that answers 200 while its database is down
/// keeps the pod in the rotation, which is worse than pulling it out.
async fn ready(State(state): State<AppState>) -> Response {
    let mut results = Vec::with_capacity(state.readiness.len());
    for check in state.readiness.iter() {
        results.push(check().await);
    }
    let health = kit_observability::ready(&results);
    let status = if health.status == "ok" {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(health)).into_response()
}

#[derive(Serialize)]
struct Port {
    available: bool,
}

async fn ports(State(state): State<AppState>) -> Json<BTreeMap<String, Port>> {
    Json(
        state
            .ports
            .declared
            .iter()
            .map(|code| {
                (
                    code.clone(),
                    Port {
                        available: state.ports.active.contains(code),
                    },
                )
            })
            .collect(),
    )
}

#[derive(Deserialize)]
struct WriteBody {
    name: String,
}

#[derive(Serialize)]
struct SampleBody {
    id: String,
    name: String,
    status: &'static str,
    version: u32,
}

#[derive(Serialize)]
struct PageBody {
    items: Vec<SampleBody>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct PageQuery {
    cursor: Option<String>,
    limit: Option<i64>,
}

fn view(sample: &Sample) -> SampleBody {
    SampleBody {
        id: sample.id.clone(),
        name: sample.name.clone(),
        status: sample.status.as_str(),
        version: sample.version,
    }
}

/// The version a client must quote to write this row again. `If-Match` arrives quoted and
/// sometimes weak, so both forms are read here and nowhere else.
fn etag(sample: &Sample) -> HeaderValue {
    HeaderValue::try_from(format!(r#""{}""#, sample.version))
        .expect("a version is digits, so the header value is always valid")
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, DomainError> {
    let key = header(headers, "idempotency-key")
        .unwrap_or_default()
        .trim();
    if key.is_empty() {
        return Err(idempotency_key_required());
    }
    Ok(key)
}

/// `428` before `400`: a missing header is a different mistake from an unreadable one, and a
/// client that sees 428 knows it skipped the read.
fn expected_version(headers: &HeaderMap) -> Result<u32, DomainError> {
    let Some(raw) = header(headers, "if-match") else {
        return Err(if_match_required());
    };
    let raw = raw.trim();
    let raw = raw.strip_prefix("W/").map(str::trim).unwrap_or(raw);
    let digits = raw.trim_matches('"');
    digits.parse::<u32>().map_err(|_| if_match_invalid())
}

async fn create(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    RawBody(raw): RawBody,
) -> Response {
    let Some(key) = idempotency_key(&headers).ok() else {
        return failure(&idempotency_key_required());
    };
    // The bytes are hashed before parsing: two bodies that differ only in whitespace are
    // different requests, and reusing a key across them is the conflict the client must see.
    let hash = body_hash(&raw);
    let Ok(body) = serde_json::from_slice::<WriteBody>(&raw) else {
        return failure(&body_invalid());
    };
    let mut store = state.store.open();
    match create_sample(&mut *store, &caller.0, &body.name, key, &hash).await {
        Ok(result) => {
            // A replay is byte-identical to the answer it replays, status included: a client
            // that branches on 201 would treat its own successful retry as a failure. The
            // use case still knows (`result.replayed`) — that belongs in the log, not the body.
            let location = format!("/template/samples/{}", result.sample.id);
            let mut response = (StatusCode::CREATED, Json(view(&result.sample))).into_response();
            response.headers_mut().insert(
                LOCATION,
                HeaderValue::try_from(location).expect("id is ascii"),
            );
            response.headers_mut().insert(ETAG, etag(&result.sample));
            response
        }
        Err(error) => failure(&error),
    }
}

async fn list(
    State(state): State<AppState>,
    caller: Caller,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    let page = match query {
        Ok(query) => query.0,
        Err(_) => return failure(&limit_invalid()),
    };
    let limit = page_limit(page.limit.unwrap_or(DEFAULT_LIMIT));
    let after = cursor_after(page.cursor.as_deref(), &state.cursor_secret);
    let (limit, after) = match (limit, after) {
        (Ok(limit), Ok(after)) => (limit, after),
        // A page outside the window is refused before a cursor is even read, so an unreadable query
        // string and an oversized page answer with the one slug `limit-invalid`.
        (Err(_), _) => return failure(&limit_invalid()),
        (_, Err(error)) => return failure(&error),
    };
    let store = state.store.open();
    match list_samples(&*store, &caller.0, after.as_deref(), limit).await {
        Ok((rows, next)) => Json(PageBody {
            items: rows.iter().map(view).collect(),
            // The use case already knows whether a row waited behind this page, so no count
            // query is needed here, and the cursor is signed so a client cannot skip ahead.
            next_cursor: next.map(|id| kit_web::encode_cursor(&state.cursor_secret, &id)),
        })
        .into_response(),
        Err(error) => failure(&error),
    }
}

async fn read(State(state): State<AppState>, caller: Caller, Path(id): Path<String>) -> Response {
    let store = state.store.open();
    match get_sample(&*store, &caller.0, &id).await {
        Ok(sample) => {
            let mut response = Json(view(&sample)).into_response();
            response.headers_mut().insert(ETAG, etag(&sample));
            response
        }
        Err(error) => failure(&error),
    }
}

async fn update(
    State(state): State<AppState>,
    caller: Caller,
    Path(id): Path<String>,
    headers: HeaderMap,
    RawBody(raw): RawBody,
) -> Response {
    if let Err(error) = idempotency_key(&headers) {
        return failure(&error);
    }
    let expected = match expected_version(&headers) {
        Ok(version) => version,
        Err(error) => return failure(&error),
    };
    let Ok(body) = serde_json::from_slice::<WriteBody>(&raw) else {
        return failure(&body_invalid());
    };
    let mut store = state.store.open();
    match update_sample(&mut *store, &caller.0, &id, &body.name, expected).await {
        Ok(sample) => {
            let mut response = Json(view(&sample)).into_response();
            response.headers_mut().insert(ETAG, etag(&sample));
            response
        }
        Err(error) => failure(&error),
    }
}

async fn remove(
    State(state): State<AppState>,
    caller: Caller,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = idempotency_key(&headers) {
        return failure(&error);
    }
    let expected = match expected_version(&headers) {
        Ok(version) => version,
        Err(error) => return failure(&error),
    };
    let mut store = state.store.open();
    match delete_sample(&mut *store, &caller.0, &id, expected).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => failure(&error),
    }
}
