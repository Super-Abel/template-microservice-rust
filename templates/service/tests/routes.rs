//! The HTTP contract, tested at the boundary: an extractor, a status, a problem document.
//! These are the bytes a client sees, so no unit test can stand in for them.

use std::sync::Arc;

use api::{router, AppState, Auth, Ports};
use axum::body::Body;
use axum::http::{header::AUTHORIZATION, HeaderValue, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use infrastructure::memory::{MemoryFactory, MemoryStore};
use kit_authz::Permission;
use kit_core::now_seconds;
use kit_security::{sign, Claims};
use tower::ServiceExt;

const SECRET: &[u8] = b"route-secret-route-secret-route-32!";
const CURSOR_SECRET: &str = "route-cursor-secret-route-cursor-32!";
const READ: &str = "samples:read";
const WRITE: &str = "samples:write";

fn app(store: Arc<MemoryStore>) -> Router {
    let state = AppState::new(
        Arc::new(MemoryFactory::new(store)),
        Auth {
            secret: SECRET.to_vec(),
            audience: "api".into(),
        },
        CURSOR_SECRET.to_owned(),
        Vec::new(),
        Ports {
            declared: vec!["billing".into()],
            active: vec!["billing".into()],
        },
    );
    router(state)
}

fn token(permissions: &[&str], expires_in: i64) -> String {
    sign(
        SECRET,
        &Claims {
            sub: "user-1".into(),
            org: "org-1".into(),
            aud: "api".into(),
            permissions: permissions
                .iter()
                .map(|permission| (*permission).to_owned())
                .collect(),
            exp: now_seconds() + expires_in,
        },
    )
    .expect("sign")
}

async fn post(app: &Router, bearer: &str, key: &str, body: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/template/samples")
                .header(
                    AUTHORIZATION,
                    HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
                )
                .header("idempotency-key", key)
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn get(app: &Router, uri: &str, bearer: Option<&str>) -> Response {
    let mut builder = Request::builder().uri(uri);
    if let Some(bearer) = bearer {
        builder = builder.header(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
        );
    }
    app.clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn json_of(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).expect("json")
}

#[tokio::test]
async fn a_missing_token_is_refused_before_any_handler_runs() {
    let response = post(&app(Arc::default()), "", "k-1", r#"{"name":"alpha"}"#).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:token-refused"
    );
}

#[tokio::test]
async fn an_expired_token_says_so() {
    let expired = token(&[WRITE], -1);
    let response = post(&app(Arc::default()), &expired, "k-1", r#"{"name":"alpha"}"#).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:token-expired"
    );
}

#[tokio::test]
async fn a_token_from_another_audience_is_refused() {
    let forged = sign(
        SECRET,
        &Claims {
            sub: "user-1".into(),
            org: "org-1".into(),
            aud: "other-service".into(),
            permissions: vec![WRITE.to_owned()],
            exp: now_seconds() + 300,
        },
    )
    .expect("sign");
    let response = post(&app(Arc::default()), &forged, "k-1", r#"{"name":"alpha"}"#).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_token_without_the_permission_is_refused() {
    let store = Arc::default();
    let reader = token(&[READ], 300);
    let response = post(
        &app(Arc::clone(&store)),
        &reader,
        "k-1",
        r#"{"name":"alpha"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        store.events().is_empty(),
        "a refused write must not reach the store"
    );
}

#[tokio::test]
async fn create_then_replay_then_read() {
    let store = Arc::default();
    let app = app(Arc::clone(&store));
    let writer = token(&[READ, WRITE], 300);

    let created = post(&app, &writer, "k-1", r#"{"name":"  alpha  "}"#).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json_of(created).await;
    assert_eq!(
        created["name"], "alpha",
        "the domain trims, the transport does not"
    );
    assert_eq!(created["status"], "draft");
    assert_eq!(created["version"], 1);
    let id = created["id"].as_str().unwrap().to_owned();

    let replay = post(&app, &writer, "k-1", r#"{"name":"  alpha  "}"#).await;
    assert_eq!(
        replay.status(),
        StatusCode::CREATED,
        "a replay replays the answer it stores, status included"
    );
    let replay = json_of(replay).await;
    assert_eq!(
        replay, created,
        "the same bytes under the same key are the same body"
    );
    assert_eq!(replay["id"], id);
    assert_eq!(store.events().len(), 1, "a replay must not publish twice");

    let read = get(&app, &format!("/template/samples/{id}"), Some(&writer)).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(json_of(read).await["name"], "alpha");
}

#[tokio::test]
async fn a_write_without_an_idempotency_key_is_refused() {
    let writer = token(&[WRITE], 300);
    let response = writer_post_without_key(&writer).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:idempotency-key-required"
    );
}

async fn writer_post_without_key(writer: &str) -> Response {
    app(Arc::default())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/template/samples")
                .header(
                    AUTHORIZATION,
                    HeaderValue::from_str(&format!("Bearer {writer}")).unwrap(),
                )
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"alpha"}"#))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn a_malformed_body_is_a_problem_document() {
    let writer = token(&[WRITE], 300);
    let response = post(&app(Arc::default()), &writer, "k-1", "{oops").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:body-invalid"
    );
}

#[tokio::test]
async fn the_same_key_with_another_body_conflicts() {
    let app = app(Arc::default());
    let writer = token(&[WRITE], 300);
    let created = post(&app, &writer, "k-1", r#"{"name":"alpha"}"#).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let conflict = post(&app, &writer, "k-1", r#"{"name":"beta"}"#).await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_of(conflict).await["type"],
        "urn:kit:error:idempotency-key-reused"
    );
}

#[tokio::test]
async fn whitespace_alone_makes_a_body_another_request() {
    let app = app(Arc::default());
    let writer = token(&[WRITE], 300);
    let created = post(&app, &writer, "k-9", r#"{"name":"alpha"}"#).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let padded = post(&app, &writer, "k-9", r#"{"name": "alpha"}"#).await;
    assert_eq!(
        padded.status(),
        StatusCode::CONFLICT,
        "the hash is over the bytes sent"
    );
}

#[tokio::test]
async fn a_missing_sample_is_a_problem_document() {
    let reader = token(&[READ], 300);
    let response = get(
        &app(Arc::default()),
        "/template/samples/nope",
        Some(&reader),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json",
        "errors are RFC 9457 documents, not a bare string"
    );
    assert_eq!(json_of(response).await["type"], "urn:kit:error:not-found");
}

#[tokio::test]
async fn the_platform_routes_answer_without_a_token() {
    let app = app(Arc::default());
    let ready = get(&app, "/health/ready", None).await;
    assert_eq!(ready.status(), StatusCode::OK);
    assert_eq!(json_of(ready).await["status"], "ok");

    let ports = get(&app, "/health/ports", None).await;
    assert_eq!(json_of(ports).await["billing"]["available"], true);
}

#[tokio::test]
async fn a_declared_dependency_that_is_off_is_visible() {
    let state = AppState::new(
        Arc::new(MemoryFactory::new(Arc::default())),
        Auth {
            secret: SECRET.to_vec(),
            audience: "api".into(),
        },
        CURSOR_SECRET.to_owned(),
        Vec::new(),
        Ports {
            declared: vec!["billing".into()],
            active: vec!["api".into()],
        },
    );
    let response = get(&router(state), "/health/ports", None).await;
    assert_eq!(json_of(response).await["billing"]["available"], false);
}

#[test]
fn permissions_come_from_the_catalog() {
    assert_eq!(Permission::SamplesWrite.as_str(), WRITE);
    assert_eq!(Permission::SamplesRead.as_str(), READ);
}

async fn patch(
    app: &Router,
    bearer: &str,
    key: &str,
    id: &str,
    if_match: Option<&str>,
    body: &str,
) -> Response {
    let mut builder = Request::builder()
        .method("PATCH")
        .uri(format!("/template/samples/{id}"))
        .header(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
        )
        .header("content-type", "application/json");
    if !key.is_empty() {
        builder = builder.header("idempotency-key", key);
    }
    if let Some(if_match) = if_match {
        builder = builder.header("if-match", if_match);
    }
    app.clone()
        .oneshot(builder.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
}

async fn delete(
    app: &Router,
    bearer: &str,
    key: &str,
    id: &str,
    if_match: Option<&str>,
) -> Response {
    let mut builder = Request::builder()
        .method("DELETE")
        .uri(format!("/template/samples/{id}"))
        .header(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
        );
    if !key.is_empty() {
        builder = builder.header("idempotency-key", key);
    }
    if let Some(if_match) = if_match {
        builder = builder.header("if-match", if_match);
    }
    app.clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn create_one(app: &Router, writer: &str, key: &str, name: &str) -> String {
    let response = post(app, writer, key, &format!(r#"{{"name":"{name}"}}"#)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json_of(response).await["id"]
        .as_str()
        .expect("an id")
        .to_owned()
}

#[tokio::test]
async fn a_created_resource_points_at_itself_and_carries_its_version() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let response = post(&app, &writer, "k-1", r#"{"name":"alpha"}"#).await;
    let location = response.headers()["location"].to_str().unwrap().to_owned();
    let etag = response.headers()["etag"].to_str().unwrap().to_owned();
    let id = json_of(response).await;
    assert_eq!(
        location,
        format!("/template/samples/{}", id["id"].as_str().unwrap())
    );
    assert_eq!(etag, "\"1\"");
}

#[tokio::test]
async fn a_read_answers_with_the_etag_a_write_needs() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let read = get(&app, &format!("/template/samples/{id}"), Some(&writer)).await;
    assert_eq!(read.headers()["etag"], "\"1\"");
}

#[tokio::test]
async fn the_collection_walks_every_page_and_then_stops() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    for index in 0..3 {
        create_one(&app, &writer, &format!("k-{index}"), "same").await;
    }

    let first = get(&app, "/template/samples?limit=2", Some(&writer)).await;
    assert_eq!(first.status(), StatusCode::OK);
    let first = json_of(first).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    let cursor = first["next_cursor"]
        .as_str()
        .expect("a next cursor")
        .to_owned();

    let second = get(
        &app,
        &format!("/template/samples?limit=2&cursor={cursor}"),
        Some(&writer),
    )
    .await;
    let second = json_of(second).await;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        second["next_cursor"],
        serde_json::Value::Null,
        "the last page hands back no cursor"
    );
}

#[tokio::test]
async fn a_forged_cursor_is_refused() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let response = get(
        &app,
        "/template/samples?cursor=dGVzdC5leGFjdC5mb3JnZXJ5fDAwMDA",
        Some(&writer),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:cursor-invalid"
    );
}

#[tokio::test]
async fn a_page_size_outside_the_window_is_refused() {
    let app = app(Arc::default());
    let writer = token(&[READ], 300);
    for limit in ["0", "101"] {
        let response = get(
            &app,
            &format!("/template/samples?limit={limit}"),
            Some(&writer),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            json_of(response).await["type"],
            "urn:kit:error:limit-invalid"
        );
    }
}

#[tokio::test]
async fn the_collection_needs_the_read_permission() {
    let app = app(Arc::default());
    let writer_only = token(&[WRITE], 300);
    let response = get(&app, "/template/samples", Some(&writer_only)).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_conditional_write_without_if_match_is_refused() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = patch(&app, &writer, "k-2", &id, None, r#"{"name":"beta"}"#).await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:if-match-required"
    );
}

#[tokio::test]
async fn an_unreadable_if_match_is_refused() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = patch(
        &app,
        &writer,
        "k-2",
        &id,
        Some("\"draft\""),
        r#"{"name":"beta"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:if-match-invalid"
    );
}

#[tokio::test]
async fn a_conditional_write_bumps_the_version_and_the_etag() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = patch(
        &app,
        &writer,
        "k-2",
        &id,
        Some("\"1\""),
        r#"{"name":"beta"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["etag"], "\"2\"");
    let body = json_of(response).await;
    assert_eq!(body["name"], "beta");
    assert_eq!(body["version"], 2);
}

#[tokio::test]
async fn a_stale_version_conflicts_and_changes_nothing() {
    let store = Arc::default();
    let app = app(Arc::clone(&store));
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = patch(
        &app,
        &writer,
        "k-2",
        &id,
        Some("\"7\""),
        r#"{"name":"beta"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:version-conflict"
    );
    let read = get(&app, &format!("/template/samples/{id}"), Some(&writer)).await;
    assert_eq!(json_of(read).await["name"], "alpha");
}

#[tokio::test]
async fn a_conditional_write_still_needs_an_idempotency_key() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;

    let patched = patch(&app, &writer, "", &id, Some("\"1\""), r#"{"name":"beta"}"#).await;
    assert_eq!(patched.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(patched).await["type"],
        "urn:kit:error:idempotency-key-required"
    );

    let removed = delete(&app, &writer, "", &id, Some("\"1\"")).await;
    assert_eq!(removed.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(removed).await["type"],
        "urn:kit:error:idempotency-key-required"
    );
}

#[tokio::test]
async fn a_delete_answers_no_content_and_then_not_found() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = delete(&app, &writer, "k-2", &id, Some("\"1\"")).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    assert!(bytes.is_empty(), "a 204 carries no representation");

    let read = get(&app, &format!("/template/samples/{id}"), Some(&writer)).await;
    assert_eq!(read.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_delete_of_a_row_somebody_moved_conflicts() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    patch(
        &app,
        &writer,
        "k-2",
        &id,
        Some("\"1\""),
        r#"{"name":"beta"}"#,
    )
    .await;
    let response = delete(&app, &writer, "k-3", &id, Some("\"1\"")).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:version-conflict"
    );
}

#[tokio::test]
async fn a_delete_without_if_match_is_refused() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;
    let response = delete(&app, &writer, "k-2", &id, None).await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
}
