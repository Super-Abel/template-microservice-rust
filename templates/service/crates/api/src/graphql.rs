//! GraphQL, the second driving adapter. One document arrives, the same use cases run, and the
//! same `DomainError` comes back carrying the same slug — in `extensions.code` instead of a
//! `urn:kit:error:` type. Nothing in this file decides anything about a row: a resolver that
//! needs an `if` about the data means a rule sits in the wrong crate.

use std::sync::Arc;

use application::{
    create_sample, delete_sample, get_sample, list_samples, update_sample, Actor,
    SampleStoreFactory,
};
use async_graphql::{
    Context, EmptySubscription, Error, ErrorExtensions, Object, Response, SimpleObject, ID,
};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse};
use axum::Json;
use domain::Sample;
use kit_core::{body_hash, body_invalid, idempotency_key_required, not_found, DomainError};

use crate::auth::authenticate;
use crate::body::RawBody;
use crate::contract::{cursor_after, page_limit, DEFAULT_LIMIT};
use crate::problems::{failure, header};
use crate::state::AppState;

/// What a client is told when a message was not written for it. The same line the Python
/// template answers with, so one client handles both transports' unexpected failures.
const UNEXPECTED: &str = "Unexpected error.";

/// The compiled schema and the two bounds a document cannot move. Built once at boot: a schema is
/// a registry of every type, and rebuilding it per request would be the most expensive line in
/// the handler.
pub struct Graph {
    schema: Schema,
    /// Introspection and the console page rise and fall together: an explorer that cannot ask the
    /// schema what it holds is not an explorer. Same rule as `/docs` on the REST side.
    pub development: bool,
}

type Schema = async_graphql::Schema<Query, Mutation, EmptySubscription>;

impl Graph {
    /// `max_depth` bounds the nesting of a document, `max_complexity` its width. async-graphql
    /// ships no alias limiter, and complexity is what an aliased fan-out actually buys it: every
    /// alias is charged the subtree it repeats.
    pub fn new(max_depth: usize, max_complexity: usize, development: bool) -> Self {
        let mut builder = Schema::build(Query, Mutation, EmptySubscription)
            .limit_depth(max_depth)
            .limit_complexity(max_complexity);
        if !development {
            builder = builder.disable_introspection();
        }
        Self {
            schema: builder.finish(),
            development,
        }
    }

    async fn execute(&self, request: async_graphql::Request) -> Response {
        self.schema.execute(request).await
    }
}

/// One aggregate as this API shows it. The names match the Python template's SDL field for field,
/// so a screen reads either service without a second mapping.
#[derive(SimpleObject)]
pub struct SampleType {
    id: ID,
    name: String,
    /// A string, not an enum: REST answers `"draft"` for the same row, and an enum would publish
    /// `DRAFT`. Two spellings for one fact is worse than a weaker type, and the domain still
    /// owns which values exist.
    status: String,
    /// The version REST hands back as an `ETag`. A GraphQL client cannot read a header, so the
    /// optimistic lock travels as a field it passes back as `ifMatch`.
    version: u32,
}

#[derive(SimpleObject)]
pub struct SamplePageType {
    items: Vec<SampleType>,
    next_cursor: Option<String>,
}

fn view(sample: &Sample) -> SampleType {
    SampleType {
        id: ID(sample.id.clone()),
        name: sample.name.clone(),
        status: sample.status.as_str().to_owned(),
        version: sample.version,
    }
}

/// What the transport resolved before the document ran. A resolver reads this, never a header:
/// the token, the key a replay is recognised by, the hash of the bytes that carried the document
/// and the ports are decided once, beside the REST extractor that decides them.
struct Invocation {
    actor: Actor,
    store: Arc<dyn SampleStoreFactory>,
    cursor_secret: String,
    idempotency_key: String,
    body_hash: String,
}

impl Invocation {
    /// The REST middleware decides from the verb; one POST carries both queries and mutations
    /// here, so the mutation asks and a query never needs a key.
    fn key(&self) -> Result<&str, DomainError> {
        if self.idempotency_key.is_empty() {
            return Err(idempotency_key_required());
        }
        Ok(&self.idempotency_key)
    }
}

fn invocation<'a>(ctx: &'a Context<'_>) -> &'a Invocation {
    ctx.data_unchecked::<Invocation>()
}

/// The GraphQL half of `problems::failure`: one `DomainError`, one slug, two envelopes. Explicit
/// rather than a `?` because the crate is built with `custom-error-conversion`, which removes the
/// blanket `From<T: Display> for Error` — a resolver cannot compile an unmapped error into one a
/// client would read.
fn refusal(error: DomainError) -> Error {
    Error::new(error.detail).extend_with(|_, extensions| {
        extensions.set("code", error.code);
        extensions.set("status", i64::from(error.status));
    })
}

/// The response boundary is the one place a message can still reach a client unvetted: this
/// version of async-graphql has no `transform_errors` hook. A refusal this template wrote keeps
/// its slug; anything carrying a `source` — the counterpart of Strawberry's `original_error` — is
/// answered with the generic line, because its text came from somewhere no client was meant to
/// see. Document refusals (syntax, depth, complexity) carry no source and stay readable: the
/// caller can fix that document.
fn guarded(mut response: Response) -> Response {
    for error in &mut response.errors {
        if error.source.take().is_some() {
            error.message = UNEXPECTED.to_owned();
            error.extensions = None;
        }
    }
    response
}

pub struct Query;

#[Object]
impl Query {
    /// One aggregate by id. Ownership is the use case's business, exactly as it is over REST: a
    /// row belonging to another caller is a `not-found`, not a `permission-denied`.
    async fn sample(&self, ctx: &Context<'_>, id: ID) -> async_graphql::Result<SampleType> {
        let invocation = invocation(ctx);
        let store = invocation.store.open();
        let sample = get_sample(&*store, &invocation.actor, id.as_str())
            .await
            .map_err(refusal)?;
        Ok(view(&sample))
    }

    /// A keyset page of the caller's rows. `cursor` is the marker REST mints, signed with the
    /// same secret, so one walk crosses the two doors.
    async fn samples(
        &self,
        ctx: &Context<'_>,
        cursor: Option<String>,
        limit: Option<i64>,
    ) -> async_graphql::Result<SamplePageType> {
        let invocation = invocation(ctx);
        let limit = page_limit(limit.unwrap_or(DEFAULT_LIMIT)).map_err(refusal)?;
        let after = cursor_after(cursor.as_deref(), &invocation.cursor_secret).map_err(refusal)?;
        let store = invocation.store.open();
        let (rows, next) = list_samples(&*store, &invocation.actor, after.as_deref(), limit)
            .await
            .map_err(refusal)?;
        Ok(SamplePageType {
            items: rows.iter().map(view).collect(),
            next_cursor: next.map(|id| kit_web::encode_cursor(&invocation.cursor_secret, &id)),
        })
    }
}

pub struct Mutation;

#[Object]
impl Mutation {
    /// The create half of the cycle. The replay lives in the use case, so this document retried
    /// under one key returns the row the first attempt made instead of a second one.
    async fn create_sample(
        &self,
        ctx: &Context<'_>,
        name: String,
    ) -> async_graphql::Result<SampleType> {
        let invocation = invocation(ctx);
        let key = invocation.key().map_err(refusal)?;
        let mut store = invocation.store.open();
        let result = create_sample(
            &mut *store,
            &invocation.actor,
            &name,
            key,
            &invocation.body_hash,
        )
        .await
        .map_err(refusal)?;
        Ok(view(&result.sample))
    }

    /// `ifMatch` is required by the type system, so the `428` a REST client gets for a missing
    /// `If-Match` header has no GraphQL counterpart: a document missing an argument is refused as
    /// a bad document before anything runs.
    async fn update_sample(
        &self,
        ctx: &Context<'_>,
        id: ID,
        name: String,
        if_match: u32,
    ) -> async_graphql::Result<SampleType> {
        let invocation = invocation(ctx);
        invocation.key().map_err(refusal)?;
        let mut store = invocation.store.open();
        let sample = update_sample(&mut *store, &invocation.actor, id.as_str(), &name, if_match)
            .await
            .map_err(refusal)?;
        Ok(view(&sample))
    }

    /// `true` answers where REST answers `204`: a document always gets a body, so the absence of a
    /// representation is a value. A later read of that id is a `not-found` on both doors.
    async fn delete_sample(
        &self,
        ctx: &Context<'_>,
        id: ID,
        if_match: u32,
    ) -> async_graphql::Result<bool> {
        let invocation = invocation(ctx);
        invocation.key().map_err(refusal)?;
        let mut store = invocation.store.open();
        delete_sample(&mut *store, &invocation.actor, id.as_str(), if_match)
            .await
            .map_err(refusal)?;
        Ok(true)
    }
}

/// `POST /graphql`. The token is resolved here and not in a resolver: an invalid token is a 401
/// in RFC 9457 on this route too, so a client refreshes in one branch for both doors.
pub async fn execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawBody(raw): RawBody,
) -> axum::response::Response {
    let actor = match authenticate(&state, &headers) {
        Ok(actor) => actor,
        Err(error) => return failure(&error),
    };
    // Hashed before parsing, as the REST route does: two documents differing only in layout are
    // two requests, and a key reused across them is the conflict the caller must see.
    let hash = body_hash(&raw);
    let Ok(request) = serde_json::from_slice::<async_graphql::Request>(&raw) else {
        return failure(&body_invalid());
    };
    let request = request.data(Invocation {
        actor,
        store: Arc::clone(&state.store),
        cursor_secret: state.cursor_secret.clone(),
        idempotency_key: header(&headers, "idempotency-key")
            .unwrap_or_default()
            .trim()
            .to_owned(),
        body_hash: hash,
    });
    Json(guarded(state.graph.execute(request).await)).into_response()
}

/// `GET /graphql`, and development only. This is the one route that answers with a page rather
/// than JSON, and it is not a query channel: a document never arrives over GET, so a proxy in
/// front of the service has one caching behaviour for the whole endpoint.
pub async fn ide(State(state): State<AppState>) -> axum::response::Response {
    if !state.graph.development {
        return failure(&not_found());
    }
    Html(crate::ide::PAGE).into_response()
}
