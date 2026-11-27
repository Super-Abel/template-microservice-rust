# ADR 0005 — REST and GraphQL cohabit on one service

**Status:** accepted
**Date:** 2026-11-27
**Decider:** template owner

## Context

ADR 0004 fixed the verb cycle a resource exposes. A screen then needs four resources at once and
REST gives two poor answers: four round trips, or an endpoint per screen that duplicates the read
model it wraps. The Python template answered the same question in its own ADR 0005, so the
guarantees a second transport must meet are already written down. What is not written down is
whether the Rust ecosystem can meet them, because the answer there is a library question: the
version this template pins does not expose the hook the Python design uses, and it does not ship
the limiter the Python design needs.

Replacing REST is not on the table. Webhooks, files, service-to-service calls and `/internal`
want verbs, status codes and a URL a proxy can cache.

## Decision

**GraphQL is a second driving adapter, not a second implementation.**
`crates/api/src/routes.rs` and `crates/api/src/graphql.rs` sit side by side and both call
`application::samples`. `contract.rs` holds the one page policy (`DEFAULT_LIMIT`, `MAX_LIMIT`,
`page_limit`, `cursor_after`) and `auth.rs` the one token path, so a resolver cannot clamp where
the route refuses. A resolver that needs an `if` about the data means a rule sits in the wrong
crate, and `tests/layering.rs` now refuses a transport framework anywhere but in `api`.

**async-graphql 7.2.1, `default-features = false`, `custom-error-conversion` on.** 8.0.0 is a
release candidate, and a template pins the line a user can `cargo add` again next month. The
default features are `dynamic-schema`, `email-validator`, `tempfile`, `playground` and
`graphiql = ["handlebars"]` — a schema built by looking at itself at runtime, and a template
engine pulled in to interpolate three strings into a page. `custom-error-conversion` is the load
bearing one: without it the crate implements a blanket `impl<T: Display + Send + Sync + 'static>
From<T> for Error`, so any error type in scope converts itself into something a client reads.
With it, the only path from a `DomainError` to a response is `refusal()`, and a new unmapped
error is a compile error rather than a leaked message.

**No `async-graphql-axum`.** It was added, then removed. Its `GraphQLRequest` extractor reads and
re-serializes the body, and the idempotency hash is defined over the bytes as sent (ADR 0002,
unified in the Python template the same week): once the extractor has been through them, two
documents differing only in spacing are the same request. It also drags axum's `ws` feature and
tokio-stream, multer and tokio-util behind it. The handler takes `Bytes` and deserializes
`async_graphql::Request` itself — that type derives `Deserialize` with camelCase field names, so
the wire shape a client sends is the one the crate documents.

**One choke point, and it is the response boundary.** This version has no `transform_errors`: the
`Extension` trait's hooks are `request`, `prepare_request`, `parse_query`, `validation`, `execute`
and `resolve`, none of which sees the finished error list. So `guarded()` masks at the exit and
keys on the same thing the Python subclass keys on — an error carrying a `source` is the one class
whose message came from a server exception, so it is answered with `Unexpected error.` and no
extensions. A refusal this template wrote keeps its message and its slug. Document refusals
(syntax, depth, complexity) carry no source and stay readable, because the caller can fix that
document.

**One refusal, two envelopes.** `version-conflict` leaves REST as
`type: urn:kit:error:version-conflict` with a 409 and GraphQL as
`errors[0].extensions = {code: "version-conflict", status: 409}` with the same message. Four slugs
— `version-conflict`, `not-found`, `limit-invalid`, `cursor-invalid` — are asserted in both
envelopes by `one_refusal_answers_with_the_same_slug_in_both_envelopes`, and the 401 for a bad
token is a problem document on both doors. A fifth field added later needs one `refusal` call to
inherit them.

**Width is bounded by complexity, because that is the bound that exists.** async-graphql ships no
alias limiter: `src/validation/rules/` is the spec rules plus `upload_file`, the only other
validation visitors are `CacheControlCalculate`, `ComplexityCalculate` and `DepthCalculate`, and
there is no way to register another. `CustomValidator<T: InputType>` validates one input *value*,
not a document. So the width bound is `limit_complexity`, and it is the number an aliased fan-out
actually moves: a field costs 1 plus its selected fields, so one read of the page is 3 and the
same page aliased six times is 8. What complexity does *not* charge is the rows a page reads —
that is `MAX_LIMIT`'s job, and a bound conflating the two would be a page size in disguise. The
Python template sets `graphql_max_aliases` because graphql-core exposes a visitor; the two
templates bound the same request with the handle their library offers, and the variable names say
so.

**`KIT_GRAPHQL_MAX_DEPTH` (5) and `KIT_GRAPHQL_MAX_COMPLEXITY` (200) are settings, and the schema
is compiled once.** `composition::graph(settings)` builds the `Schema` at boot and `AppState`
holds it behind an `Arc`: a schema is a registry of every type, and rebuilding one per request
would be the most expensive line in the handler. Neither number is read again at request time, so
no document can move it, and a typo in a compose file falls back to the shipped value rather than
refusing the boot — the same rule `KIT_PORT` follows.

**Introspection and the console rise and fall with `/docs`.** `disable_introspection()` makes
`__schema` resolve to `null` with no error — the registry is never built, so there is nothing to
describe — and `__typename` keeps working, which the same test pins because a generated client
asks it on every response. The console is development-only and answers 404 as
`application/problem+json` otherwise, like any hidden route. A document never arrives over GET, so
the proxy in front of the service has one caching behaviour for the endpoint.

**The console is the template's own page.** The library's handler points at `react@17` and
`graphiql@1` — floating majors, no `integrity` attribute — and has no headers editor, which
disqualifies it here outright: every mutation needs `Idempotency-Key`. `crates/api/src/ide.rs`
serves four pinned files, the same ones the Python console loads, each with a sha384 computed from
the bytes fetched from that URL (they match the values Strawberry publishes), and a test in that
module refuses a floating major, an extra asset or a missing hash.

**Idempotency moves to the mutation.** One POST carries queries and mutations, so the REST
middleware's verb rule has no GraphQL counterpart: each mutation asks `Invocation` for the key and
refuses with `idempotency-key-required`, and a query needs none. `Invocation.body_hash` is the
SHA-256 of the envelope bytes, taken before parsing, and the replay itself lives in
`create_sample`, so both doors inherit it. `ifMatch: Int!` is non-null, so a document that omits
it is refused as a bad document rather than with REST's 428 — the type system does that work, and
nothing here invents a status GraphQL cannot carry.

**No batch, no DataLoader, no subscriptions.** `BatchRequest` is a non-default feature and stays
off: one 401 would have to become N answers and one idempotency hash would have to become N.
Nothing resolves a list per parent yet, so there is no N+1 to batch; the field that introduces one
arrives with its loader. Subscriptions would need the WebSocket machinery this crate just removed.

## Consequences

- Screen-shaped reads take GraphQL; webhooks, files, `/internal` and anything a proxy or a
  non-GraphQL client must reach take REST. Both are public and both are documented: OpenAPI lists
  the verbs, `/graphql` serves the console in development. `deploy/compose/nginx.conf` exposes
  `location = /graphql` beside the REST prefix.
- Two surfaces can drift. `tests/routes.rs` reads one row through both doors, writes through one
  and checks the `ETag` the other reports, provokes the same five refusals in both envelopes, and
  walks a cursor minted by either door through the other. Drift fails a test, not a review.
- A GraphQL response is `200` even when a field refused, so a client reads
  `errors[].extensions.code`, never the status, for a domain refusal. Status stays meaningful for
  the transport half: 401 for a token, 400 for a body that is not JSON. `api/src/body.rs` owns
  that reading — a 2 Mio cap and `body-too-large` for anything past it, as a problem document,
  where `Bytes` left axum answer plain text. The Python skeleton refuses the same two bodies the
  same way.
- A GraphQL client cannot read a header, so it gets `version` as a field and passes it back as
  `ifMatch`. The REST cycle keeps `Location`, `ETag` and 204. `status: String` rather than an
  enum: REST says `"draft"` for the same row and an enum would publish `DRAFT`.
- The dependency's floor is now the workspace's: `rust-version` reads 1.89 because async-graphql
  7.2.1 requires it, and a manifest that promised 1.85 would be a claim the build refuses to keep.
- The depth and complexity refusals carry a message and no `extensions.code`. That is deliberate:
  the shape of a document is not a domain event, and a client that wants a slug for it is asking
  the transport to invent one.
