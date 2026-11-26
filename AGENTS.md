# Rust backend template

The nearest `AGENTS.md` wins. This file applies to the whole workspace.

## Always

1. One crate per layer: `templates/service/crates/{domain,application,infrastructure,api}` plus the composition binary. Domain code is pure Rust. No Axum, Tokio net, SQLx or serde types in the `domain` crate. States are an enum plus an explicit transition. Identifiers are UUID v7. Instants are UTC.
2. Identifiers are English, American spelling. `snake_case` for functions and modules, `PascalCase` for types, `kebab-case` for files and routes. No accent in a name.
3. The repository does not commit. The use case opens the unit of work. Publishing an event requires that unit.
4. A consumer inserts `(consumer, event_id)` into `inbox` in the same transaction as the effect, then acknowledges. A duplicate is acknowledged with no effect.
5. The relay locks a pending outbox row, confirms the publisher, then sets `published_at`.
6. User tokens are signed and verified only in `kit-security`.
7. A public route requires a token. An open route is annotated. Every identifier is checked against the caller.
8. `/internal` stays off the public gateway.
9. Active services are frozen at boot. A missing hard dependency stops the process.
10. A subscribed event type missing from `kit-events` fails the catalog test.
11. `/docs` stays closed outside development.
12. Reference data may be seeded. Demo data is refused when the environment is staging or production.
13. Secrets come from the local vault or a git-ignored file. No host, address, user or key in Git.
14. An image is built once. Environment tags are applied after the tests. A rollback redeploys a previous digest.
15. Branch coverage of `domain` and `application` stays at or above 90 percent.
16. A webhook signature is verified before any processing. Idempotency uses the provider event id.
17. The dependency direction is a compile constraint: `application` sees `domain`, `infrastructure` and `api` see `application` and `domain`, only the binary sees the four. `templates/service/tests/layering.rs` fails when a manifest grants more.

## Commands

`make test`, `make lint`, `make hooks`, `make secrets`, `make up`, `make down`, `make new-service NAME=billing`.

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

## Platform pitfalls

Read these before a deploy, a secret write, or an object-store change. They come from the platform repository and the decision that split it from the application code.

- `docs/pitfalls.md` — traps already paid for: pin images before provisioning secrets, do not reinitialize the vault, a presigned URL signs the host and the whole path, a memory cap can look like an application bug.
- `docs/platform-agents.md` — platform rules, the render and deploy commands, and the known broken targets.
- `docs/adr-0011-platform-runtime.md` — why the platform runtime is a separate repository.


