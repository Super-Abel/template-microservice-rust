//! The HTTP contract, tested at the boundary: an extractor, a status, a problem document, and the
//! same row and the same refusal seen through both doors. These are the bytes a client sees, so no
//! unit test can stand in for them.

use std::sync::Arc;

use api::{router, AppState, Auth, Graph, Ports, MAX_BODY_BYTES};
use axum::body::Body;
use axum::http::{
    header::{AUTHORIZATION, CONTENT_TYPE},
    HeaderValue, Request, StatusCode,
};
use axum::response::Response;
use axum::Router;
use infrastructure::memory::{MemoryFactory, MemoryStore};
use kit_authz::Permission;
use kit_core::now_seconds;
use kit_security::{sign, Claims};
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET: &[u8] = b"route-secret-route-secret-route-32!";
const CURSOR_SECRET: &str = "route-cursor-secret-route-cursor-32!";
const READ: &str = "samples:read";
const WRITE: &str = "samples:write";

fn app(store: Arc<MemoryStore>) -> Router {
    app_with(store, Graph::new(5, 200, false))
}

/// The document bounds are the ones a boot would read from the environment, so a test that wants a
/// tighter shape passes its own `Graph`.
fn app_with(store: Arc<MemoryStore>, graph: Graph) -> Router {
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
        graph,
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

/// Over the cap by one byte: the boundary is the contract, and a body that fits must still
/// reach the parser.
#[tokio::test]
async fn an_oversized_body_is_refused_with_a_problem_document() {
    let writer = token(&[WRITE], 300);
    let response = post(&app(Arc::default()), &writer, "k-1", &huge_body(1)).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "application/problem+json",
        "axum answers its own length limit in plain text; the urn is what a client reads"
    );
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:body-too-large"
    );

    let fits = post(&app(Arc::default()), &writer, "k-2", &huge_body(-1)).await;
    assert_eq!(
        fits.status(),
        StatusCode::CREATED,
        "the cap is the cap, not a size that is merely large"
    );
}

/// A name padded to push the whole envelope `delta` bytes past the cap.
fn huge_body(delta: isize) -> String {
    let envelope = r#"{"name":""}"#.len();
    let name = (MAX_BODY_BYTES as isize + delta - envelope as isize).max(0) as usize;
    format!(r#"{{"name":"{}"}}"#, "x".repeat(name))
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
    let live = get(&app, "/health/live", None).await;
    assert_eq!(live.status(), StatusCode::OK);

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
        Graph::new(5, 200, false),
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

// ---------------------------------------------------------------------------
// REST and GraphQL cohabit: one row behind two doors, one refusal in two envelopes.
// ---------------------------------------------------------------------------

/// A document through the second door, as bytes. The envelope is what the idempotency hash covers,
/// so the caller's own spacing is part of the request's identity.
async fn gql_raw(app: &Router, bearer: &str, key: &str, body: &str) -> Response {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/graphql")
        .header("content-type", "application/json")
        .header(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
        );
    if !key.is_empty() {
        builder = builder.header("idempotency-key", key);
    }
    app.clone()
        .oneshot(builder.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
}

async fn gql(app: &Router, bearer: &str, key: &str, document: &Value) -> Response {
    gql_raw(app, bearer, key, &document.to_string()).await
}

async fn gql_json(app: &Router, bearer: &str, key: &str, document: &Value) -> Value {
    let response = gql(app, bearer, key, document).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a field that refused still answers 200: the client reads extensions.code, not the status"
    );
    json_of(response).await
}

async fn text_of(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("utf-8")
}

fn sample_fields(id: &str) -> Value {
    json!({
        "query": "query($id: ID!) { sample(id: $id) { name status version } }",
        "variables": { "id": id },
    })
}

#[tokio::test]
async fn one_row_reads_through_either_door() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;

    let over_graphql = gql_json(&app, &writer, "", &sample_fields(&id)).await;
    assert_eq!(over_graphql["data"]["sample"]["name"], "alpha");
    assert_eq!(over_graphql["data"]["sample"]["status"], "draft");

    let created = gql_json(
        &app,
        &writer,
        "k-2",
        &json!({
            "query": "mutation($name: String!) { createSample(name: $name) { id name } }",
            "variables": { "name": " beta " },
        }),
    )
    .await;
    let beta = created["data"]["createSample"]["id"]
        .as_str()
        .expect("an id");
    assert_eq!(
        created["data"]["createSample"]["name"], "beta",
        "the domain trims behind both doors"
    );

    let over_rest = get(&app, &format!("/template/samples/{beta}"), Some(&writer)).await;
    assert_eq!(json_of(over_rest).await["name"], "beta");
}

#[tokio::test]
async fn a_document_write_bumps_the_version_the_rest_etag_carries() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;

    let patched = gql_json(
        &app,
        &writer,
        "k-2",
        &json!({
            "query": "mutation($id: ID!) { updateSample(id: $id, name: \"beta\", ifMatch: 1) { version } }",
            "variables": { "id": id },
        }),
    )
    .await;
    assert_eq!(patched["data"]["updateSample"]["version"], 2);

    let read = get(&app, &format!("/template/samples/{id}"), Some(&writer)).await;
    assert_eq!(read.headers()["etag"], "\"2\"");
}

#[tokio::test]
async fn one_refusal_answers_with_the_same_slug_in_both_envelopes() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    let id = create_one(&app, &writer, "k-1", "alpha").await;

    // A stale version: the same DomainError, one slug in a `type` urn and the same slug in
    // `extensions.code`, with the HTTP status the REST client reads as a number beside it.
    let rest = patch(
        &app,
        &writer,
        "k-2",
        &id,
        Some("\"7\""),
        r#"{"name":"beta"}"#,
    )
    .await;
    assert_eq!(
        json_of(rest).await["type"],
        "urn:kit:error:version-conflict"
    );
    let document = gql_json(
        &app,
        &writer,
        "k-3",
        &json!({
            "query": "mutation($id: ID!) { updateSample(id: $id, name: \"beta\", ifMatch: 7) { version } }",
            "variables": { "id": id },
        }),
    )
    .await;
    assert_eq!(
        document["errors"][0]["extensions"]["code"],
        "version-conflict"
    );
    assert_eq!(document["errors"][0]["extensions"]["status"], 409);
    assert_eq!(document["errors"][0]["message"], "La version a changé.");
    assert_eq!(
        document["data"],
        Value::Null,
        "the refused field is null, the door answered"
    );

    // A row that is not there, a page outside the window, a forged marker: refused identically.
    for (rest_call, document, slug) in [
        (
            "/template/samples/nope".to_owned(),
            sample_fields("nope"),
            "not-found",
        ),
        (
            "/template/samples?limit=0".to_owned(),
            json!({ "query": "{ samples(limit: 0) { items { id } } }" }),
            "limit-invalid",
        ),
        (
            "/template/samples?cursor=dGVzdC5leGFjdC5mb3JnZXJ5fDAwMDA".to_owned(),
            json!({ "query": "{ samples(cursor: \"test.exact.forgery|0000\") { items { id } } }" }),
            "cursor-invalid",
        ),
    ] {
        let rest = get(&app, &rest_call, Some(&writer)).await;
        assert_eq!(
            json_of(rest).await["type"],
            format!("urn:kit:error:{slug}"),
            "{slug} over REST"
        );
        let over_graphql = gql_json(&app, &writer, "", &document).await;
        assert_eq!(
            over_graphql["errors"][0]["extensions"]["code"], slug,
            "{slug} over GraphQL: {over_graphql}"
        );
    }
}

#[tokio::test]
async fn a_token_that_fails_is_a_401_problem_on_both_doors() {
    let app = app(Arc::default());
    let document = json!({ "query": "{ samples { items { id } } }" });

    let over_graphql = gql(&app, "", "", &document).await;
    assert_eq!(over_graphql.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_of(over_graphql).await["type"],
        "urn:kit:error:token-refused",
        "an invalid token is a 401, not a 200 hiding an expired session"
    );

    let expired = token(&[READ], -1);
    let over_graphql = gql(&app, &expired, "", &document).await;
    assert_eq!(over_graphql.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_of(over_graphql).await["type"],
        "urn:kit:error:token-expired"
    );
}

#[tokio::test]
async fn a_permission_refusal_stays_the_uses_case_answer_behind_either_door() {
    let store = Arc::default();
    let app = app(Arc::clone(&store));
    let reader = token(&[READ], 300);
    let document = json!({
        "query": "mutation { createSample(name: \"alpha\") { id } }",
    });

    let over_graphql = gql_json(&app, &reader, "k-1", &document).await;
    assert_eq!(
        over_graphql["errors"][0]["extensions"]["code"],
        "permission-denied"
    );
    assert!(
        store.events().is_empty(),
        "the use case refused before anything was written"
    );
}

#[tokio::test]
async fn a_mutation_without_a_key_refuses_and_a_query_never_needs_one() {
    let store = Arc::default();
    let app = app(Arc::clone(&store));
    let writer = token(&[READ, WRITE], 300);

    let refused = gql_json(
        &app,
        &writer,
        "",
        &json!({ "query": "mutation { createSample(name: \"alpha\") { id } }" }),
    )
    .await;
    assert_eq!(
        refused["errors"][0]["extensions"]["code"],
        "idempotency-key-required"
    );
    assert_eq!(
        refused["errors"][0]["message"],
        "L'en-tête Idempotency-Key est obligatoire."
    );
    assert!(store.events().is_empty());

    // The same document with a key writes, and a read still needs none.
    let created = gql_json(
        &app,
        &writer,
        "k-1",
        &json!({ "query": "mutation { createSample(name: \"alpha\") { id } }" }),
    )
    .await;
    assert!(created["data"]["createSample"]["id"].is_string());
    let page = gql_json(
        &app,
        &writer,
        "",
        &json!({ "query": "{ samples { items { id } nextCursor } }" }),
    )
    .await;
    assert_eq!(
        page["data"]["samples"]["items"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
async fn the_same_key_and_document_replay_and_another_document_conflicts() {
    let store = Arc::default();
    let app = app(Arc::clone(&store));
    let writer = token(&[READ, WRITE], 300);
    let first = r#"{"query":"mutation { createSample(name: \"alpha\") { id } }"}"#;
    // Same bytes of query, different spacing around them: one document read by the parser, two
    // requests seen by the hash.
    let padded = r#"{ "query": "mutation { createSample(name: \"alpha\") { id } }" }"#;

    let created = gql_raw(&app, &writer, "k-1", first).await;
    let id = json_of(created).await["data"]["createSample"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let replay = gql_raw(&app, &writer, "k-1", first).await;
    assert_eq!(
        json_of(replay).await["data"]["createSample"]["id"],
        id,
        "the replay returns the row the first attempt made"
    );
    assert_eq!(store.events().len(), 1, "a replay must not publish twice");

    let conflict = gql_raw(&app, &writer, "k-1", padded).await;
    assert_eq!(
        json_of(conflict).await["errors"][0]["extensions"]["code"],
        "idempotency-key-reused"
    );
}

#[tokio::test]
async fn a_document_that_is_not_json_is_a_problem_document() {
    let app = app(Arc::default());
    let writer = token(&[READ], 300);
    let response = gql_raw(&app, &writer, "", "{oops").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_of(response).await["type"],
        "urn:kit:error:body-invalid",
        "the same slug a malformed REST body gets"
    );
}

#[tokio::test]
async fn an_oversized_document_is_refused_the_same_way_as_a_rest_body() {
    let app = app(Arc::default());
    let writer = token(&[READ], 300);
    let padded = format!(
        r#"{{"query":"query {{ samples(limit: 1) {{ totalCount {{ id }} }} }}","variables":{{"pad":"{}"}}}}"#,
        "x".repeat(MAX_BODY_BYTES)
    );
    let over = gql_raw(&app, &writer, "", &padded).await;
    assert_eq!(over.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        json_of(over).await["type"],
        "urn:kit:error:body-too-large",
        "one size and one document for both doors, as the REST route refuses it"
    );
}

#[tokio::test]
async fn a_cursor_minted_by_one_door_pages_the_other() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    for index in 0..3 {
        create_one(&app, &writer, &format!("k-{index}"), "same").await;
    }

    let first = get(&app, "/template/samples?limit=2", Some(&writer)).await;
    let cursor = json_of(first).await["next_cursor"]
        .as_str()
        .expect("a next cursor")
        .to_owned();

    let second = gql_json(
        &app,
        &writer,
        "",
        &json!({
            "query": "query($cursor: String) { samples(cursor: $cursor, limit: 2) { items { name } nextCursor } }",
            "variables": { "cursor": cursor },
        }),
    )
    .await;
    assert_eq!(
        second["data"]["samples"]["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(second["data"]["samples"]["nextCursor"], Value::Null);

    // And the reverse: a GraphQL marker walks the REST collection.
    let page = gql_json(
        &app,
        &writer,
        "",
        &json!({ "query": "{ samples(limit: 2) { items { id } nextCursor } }" }),
    )
    .await;
    let minted = page["data"]["samples"]["nextCursor"]
        .as_str()
        .expect("a cursor minted by the document door");
    let rest = get(
        &app,
        &format!("/template/samples?limit=2&cursor={minted}"),
        Some(&writer),
    )
    .await;
    assert_eq!(rest.status(), StatusCode::OK);
    assert_eq!(json_of(rest).await["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_depth_bound_refuses_a_document_and_admits_the_page() {
    let app = app(Arc::default());
    let writer = token(&[READ, WRITE], 300);
    create_one(&app, &writer, "k-1", "alpha").await;
    // Depth counts nested fields, so the page below is 3 wide and no document this schema can
    // build is deeper: the bound bites at 2, and the shipped 5 leaves room for a relation.
    let document = json!({ "query": "{ samples { items { id } } }" });

    let tight = app_with(Arc::default(), Graph::new(2, 200, false));
    let refused = gql_json(&tight, &writer, "", &document).await;
    assert_eq!(refused["errors"][0]["message"], "Query is nested too deep.");
    assert!(
        refused["errors"][0].get("extensions").is_none(),
        "a shape refusal says so and invents no slug: {refused}"
    );
    assert_eq!(refused["data"], Value::Null);

    let admitted = app_with(Arc::default(), Graph::new(3, 200, false));
    let page = gql_json(&admitted, &writer, "", &document).await;
    assert!(
        page["errors"].is_null(),
        "the bound admits a document of exactly its own depth: {page}"
    );

    let shipped = gql_json(&app, &writer, "", &document).await;
    assert!(
        shipped["errors"].is_null(),
        "the depth a boot reads from the environment admits the deepest page this API serves"
    );
}

#[tokio::test]
async fn the_complexity_bound_refuses_an_aliased_fanout() {
    let writer = token(&[READ, WRITE], 300);
    // async-graphql ships no alias limiter, so this is the bound a repeated subtree runs into.
    // The count is arithmetic, not a guess: a field costs 1 plus the sum of its selected fields,
    // so `{ samples { items { id } } }` is 3 and the same page with six aliases is 8. What the
    // number does NOT charge is the rows a page reads — that is `MAX_LIMIT`'s job, and a bound
    // that conflated the two would be a page size in disguise.
    let tight = app_with(Arc::default(), Graph::new(5, 6, false));
    let one_alias = json!({ "query": "{ samples(limit: 3) { items { a: id } } }" });
    let six_aliases = json!({
        "query": "{ samples(limit: 3) { items { a: id b: id c: id d: id e: id f: id } } }",
    });

    let admitted = gql_json(&tight, &writer, "", &one_alias).await;
    assert!(
        admitted["errors"].is_null(),
        "one read of the page stays under the bound: {admitted}"
    );
    let refused = gql_json(&tight, &writer, "", &six_aliases).await;
    assert_eq!(
        refused["errors"][0]["message"], "Query is too complex.",
        "a six-fold fan-out is what the bound exists to stop"
    );
    assert!(
        refused["errors"][0].get("extensions").is_none(),
        "the shape of a document is not a domain refusal: {refused}"
    );
    assert_eq!(refused["data"], Value::Null);
}

#[tokio::test]
async fn a_query_never_arrives_over_get() {
    let app = app_with(Arc::default(), Graph::new(5, 200, true));
    let writer = token(&[READ], 300);
    let response = get(&app, "/graphql?query=%7B__typename%7D", Some(&writer)).await;
    let page = text_of(response).await;
    assert!(
        page.contains("GraphiQL"),
        "GET answers with the console, never with the result of a document"
    );
    assert!(!page.contains("\"data\""));
}

#[tokio::test]
async fn introspection_and_the_console_are_development_only() {
    let writer = token(&[READ], 300);
    let document = json!({ "query": "{ __schema { queryType { name } } }" });

    let shipped = app(Arc::default());
    let refused = gql_json(&shipped, &writer, "", &document).await;
    assert_eq!(
        refused["data"]["__schema"],
        Value::Null,
        "a production registry is never built, so the query has nothing to read: {refused}"
    );
    assert!(
        refused["errors"].is_null(),
        "7.2.1 answers a disabled introspection with a null field, not an error: {refused}"
    );
    assert!(
        !refused.to_string().contains("SampleType"),
        "the shape of the API is nowhere in the answer: {refused}"
    );

    // The one meta field a real client needs survives: fragments and generated caches ask
    // `__typename` on every response, and a transport that broke them would break the app.
    let typename = gql_json(&shipped, &writer, "", &json!({ "query": "{ __typename }" })).await;
    assert_eq!(typename["data"]["__typename"], "Query");

    let page = get(&shipped, "/graphql", None).await;
    assert_eq!(page.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        page.headers()["content-type"],
        "application/problem+json",
        "the hidden route is a 404 like any other"
    );

    let development = app_with(Arc::default(), Graph::new(5, 200, true));
    let described = gql_json(&development, &writer, "", &document).await;
    assert_eq!(described["data"]["__schema"]["queryType"]["name"], "Query");
    let page = get(&development, "/graphql", None).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()["content-type"], "text/html; charset=utf-8");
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
