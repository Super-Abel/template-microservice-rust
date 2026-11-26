use std::collections::BTreeMap;

use application::{create_sample, get_sample};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::Sample;
use kit_core::{body_hash, body_invalid, idempotency_key_required};
use serde::{Deserialize, Serialize};

use crate::auth::Caller;
use crate::problems::{failure, header};
use crate::state::AppState;

pub fn router(state: AppState) -> Router {
    Router::new()
        // The only open routes, and they say so: a load balancer must read them without a
        // token. Everything else resolves a caller first.
        .route("/health", get(health))
        .route("/health/ready", get(ready))
        .route("/health/ports", get(ports))
        .route("/template/samples", post(create))
        .route("/template/samples/{id}", get(read))
        .with_state(state)
}

async fn health() -> StatusCode {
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
struct CreateBody {
    name: String,
}

#[derive(Serialize)]
struct SampleBody {
    id: String,
    name: String,
    status: &'static str,
    version: u32,
    replayed: bool,
}

fn view(sample: &Sample, replayed: bool) -> SampleBody {
    SampleBody {
        id: sample.id.clone(),
        name: sample.name.clone(),
        status: sample.status.as_str(),
        version: sample.version,
        replayed,
    }
}

async fn create(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let Some(key) = header(&headers, "idempotency-key") else {
        return failure(&idempotency_key_required());
    };
    // The bytes are hashed before parsing: two bodies that differ only in whitespace are
    // different requests, and reusing a key across them is the conflict the client must see.
    let Ok(body) = serde_json::from_slice::<CreateBody>(&raw) else {
        return failure(&body_invalid());
    };
    let hash = body_hash(&raw);
    let mut store = state.store.open();
    match create_sample(&mut *store, &caller.0, &body.name, key, &hash).await {
        Ok(result) => {
            let status = if result.replayed {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            };
            (status, Json(view(&result.sample, result.replayed))).into_response()
        }
        Err(error) => failure(&error),
    }
}

async fn read(State(state): State<AppState>, caller: Caller, Path(id): Path<String>) -> Response {
    let store = state.store.open();
    match get_sample(&*store, &caller.0, &id).await {
        Ok(sample) => Json(view(&sample, false)).into_response(),
        Err(error) => failure(&error),
    }
}
