# ADR 0001 — One crate per layer

**Status:** accepted
**Date:** 2026-11-26
**Decider:** template owner

## Context

A Rust service written as one crate keeps every layer in one `src/` tree. The hexagonal
direction is then a comment: nothing stops `use crate::infrastructure::sqlx_repo` inside a
domain file, and the only thing a reviewer can cite is a rule in `AGENTS.md`. Agents copy
the file, break the direction, and the build stays green.

The Python form of this decision (backend-template ADR 0001) gets its enforcement from
`import-linter`. The Rust toolchain has a stronger instrument already installed: Cargo
resolves dependencies between crates before it reads a line of code.

## Decision

Every service is four crates and one composition package:

- `crates/domain/` — states, transitions, invariants, events. Depends on `kit-core` only.
- `crates/application/` — ports (`async_trait` traits) and use cases. Depends on `domain`.
- `crates/infrastructure/` — adapters: memory, Postgres, RabbitMQ, Redis probes, settings.
  The only crate allowed to name a driver.
- `crates/api/` — routes, bodies, extractors, error mapping. Depends on `application` and
  `domain`, never on `infrastructure`.
- the package at the service root (`src/lib.rs`, `src/composition.rs`, two bins) — the seam
  that imports the adapters and the transport at once.

Each crate renames its path dependency so the code reads `use domain::Sample` in every
service:

```toml
domain = { path = "../domain", package = "svc-template-domain" }
```

Package names stay unique workspace-wide (`svc-template-domain`, `billing-domain`); the
import key stays layer-named, so a use case looks identical in every service.

Three mechanisms enforce it:

1. The compiler: `api` cannot name `SqlUnitOfWork` because it does not depend on
   `infrastructure`.
2. `tests/layering.rs`: reads each crate manifest and refuses a `[dependencies]` block that
   grants more than the graph above, including a driver in a crate that is not the adapter.
3. `make coverage`: branch coverage of `domain` and `application` at or above 90 %.

## Consequences

- A new adapter is a `match` arm in `composition.rs` and a crate in `infrastructure`. It
  never appears inside a use case.
- The layer graph is a build failure, not a review comment, which is what an agent-authored
  repository needs.
- Five manifests per service instead of one. `make new-service` writes them, so the cost is
  reading, not typing.
- `templates/service/tests/layering.rs` keys on folder names, so a copy of the skeleton keeps
  the guard without editing it.
