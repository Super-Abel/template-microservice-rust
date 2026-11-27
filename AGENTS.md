# Rust backend template

The nearest `AGENTS.md` wins. This file applies to the whole workspace.

## Always

1. One crate per layer: `templates/service/crates/{domain,application,infrastructure,api}` plus the composition binary. Domain code is pure Rust. No Axum, Tokio net, SQLx or serde types in the `domain` crate. States are an enum plus an explicit transition. Identifiers are UUID v7. Instants are UTC.
2. Identifiers are English, American spelling. `snake_case` for functions and modules, `PascalCase` for types, `kebab-case` for files and routes. No accent in a name.
3. The repository does not commit. The transport opens one unit of work per request from a factory port, the use case writes inside it, and publishing an event is a required argument of that write.
4. A consumer inserts `(consumer, event_id)` into `inbox` in the same transaction as the effect, then acknowledges. A duplicate is acknowledged with no effect.
5. The relay claims a batch before it talks to the broker (`FOR UPDATE SKIP LOCKED`, then `claimed_at`), awaits the publisher confirmation, then sets `published_at`. A claim that never lands is retaken after its timeout.
6. User tokens are signed and verified only in `kit-security`.
7. A public route requires a token. An open route is annotated. Every identifier is checked against the caller.
8. `/internal` stays off the public gateway.
9. Active services are frozen at boot. A missing hard dependency stops the process.
10. A subscribed event type missing from `kit-events` fails the catalog test.
11. A service that documents its routes keeps that documentation endpoint development-only.
12. A seed script separates reference data from demo data and refuses the second when `KIT_APP_ENV` is staging or production.
13. Secrets come from the local vault or a git-ignored file. No host, address, user or key in Git.
14. An image is built once. Environment tags are applied after the tests. A rollback redeploys a previous digest.
15. Branch coverage of `domain` and `application` stays at or above 90 percent.
16. A webhook route verifies the provider signature before it processes anything, and takes the provider event id as its idempotency key.
17. The dependency direction is a compile constraint: `application` sees `domain`, `infrastructure` and `api` see `application` and `domain`, only the binary sees the four. `templates/service/tests/layering.rs` fails when a manifest grants more.
18. Only `infrastructure::settings` names an environment variable, and every one of them carries the `KIT_` prefix. A blank value counts as absent.
19. A boot refusal is a `Result<(), String>` printed as one line and exit 1. No `panic!`, no `expect` on a configuration value.
20. `src/manifest.rs` and `config.yaml` state the same code and dependencies. `tests/manifest.rs` refuses the drift and refuses a dependency declared both hard and soft.
21. `kit-db` owns `inbox`, `idempotency_key` and `outbox`. A service migration creates its own tables only, and `tests/migrations.rs` refuses the copy.
22. An unsafe route requires `Idempotency-Key`, and the stored hash is SHA-256 of the raw request bytes taken before parsing.
23. A write to an existing resource requires `If-Match` and the `ETag` is the aggregate version: absent answers 428, unreadable 400, stale 409. A create answers 201 with `Location` and `ETag`, a delete 204 with no body.
24. The version is checked twice — the aggregate rejects a stale caller, the `WHERE version = …` predicate closes the window before that write is committed.
25. A page size outside the served window is refused with 400, not clamped. So is a cursor whose HMAC does not verify. The cursor bytes are shared with the Python template and pinned by a test.
26. GraphQL is a second adapter over the same use cases, never a second implementation: `api::graphql` calls `application`, reads the page policy from `api::contract`, and a resolver that needs an `if` about the data has a rule in the wrong crate. `tests/layering.rs` refuses a transport framework anywhere but in `api`.
27. A document is bounded by what the boot decided: `KIT_GRAPHQL_MAX_DEPTH` and `KIT_GRAPHQL_MAX_COMPLEXITY`, one compiled `Schema` shared by every request, introspection and the console development-only, and a mutation asks for `Idempotency-Key` because one POST carries both verbs.
28. A `DomainError` reaches a client through `refusal` and nowhere else: the dependency is built with `custom-error-conversion`, so an unmapped error does not compile, and `guarded` masks at the response boundary any error carrying a `source`.

## Commands

`make check` (fmt, clippy, tests), `make test`, `make lint`, `make coverage`, `make run`,
`make migrate`, `make worker`, `make hooks`, `make secrets`, `make up`, `make down`,
`make new-service NAME=billing`.

## Never

- No secret in Git.
- No token verification outside `kit-security`.
- No blocking network call on the async runtime.
- Do not merge without a review.

## Agents

The toolchain copied from the frontend and the backend lives in `_bmad/` and `.claude/skills/`. Twenty-nine skills are installed. The nearest `AGENTS.md` wins.

Installed people: Mary (analyst), John (product), Sally (UX), Winston (architect), Amelia (developer). The orchestrator keeps architecture, security and ambiguous business rules. A delegated agent receives the story path, the task id and this file, and does not start without a task id. The orchestrator re-reads the result and runs `cargo test` before reporting it.

Planning skills write under `docs/bmad-output/` (brief, PRD, architecture, spec, epics, sprint). Ship skills implement and review (`bmad-build`, `bmad-code-review`, `bmad-walkthrough`).

## Memory

`_bmad/scripts/memlog.py` is the memory shared by those skills. A memlog is append-only and chronological. Nothing is edited, reordered or deleted. A fresh session resumes by reading the file. Briefs, PRDs and specs are distilled from it. What is not logged is lost. Party mode keeps one memlog per party.

```bash
python _bmad/scripts/memlog.py append --workspace docs/bmad-output --type decision --text "one line"
```

Types: `decision`, `change`, `override`, `assumption`, `event`, `source`, `claim`, `question`.

## Skeleton decisions

Read these before changing a layer, a port or the relay.

- `docs/adr-0001-crate-per-layer.md` — four crates and one seam, and the three mechanisms that hold the direction.
- `docs/adr-0002-outbox-relay-and-idempotency.md` — the claim, the awaited confirmation, the body hash.
- `docs/adr-0003-boot-gate.md` — what a refusal says, and where a variable may be read.
- `docs/adr-0004-the-rest-cycle.md` — the ETag as version, the two guards, the signed keyset cursor.
- `docs/adr-0005-rest-and-graphql-cohabit.md` — one seam, one refusal, and the three places this library forced a different mechanism than the Python template.

## Platform pitfalls

Read these before a deploy, a secret write, or an object-store change. They come from the platform repository and the decision that split it from the application code.

- `docs/pitfalls.md` — traps already paid for: pin images before provisioning secrets, do not reinitialize the vault, a presigned URL signs the host and the whole path, a memory cap can look like an application bug.
- `docs/platform-agents.md` — platform rules, the render and deploy commands, and the known broken targets.
- `docs/adr-0011-platform-runtime.md` — why the platform runtime is a separate repository.


