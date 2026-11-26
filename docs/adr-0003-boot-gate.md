# ADR 0003 — A boot gate that refuses in words

**Status:** accepted
**Date:** 2026-11-26
**Decider:** template owner
**Relates to:** ADR 0001, ADR 0002

## Context

A template is run on a laptop before it is run on a server. It must therefore boot with no
container in sight, and it must refuse to boot in a deployment where its own configuration is
a lie: a development secret still set, a signing key the length of a word, a cursor secret
that nobody rotated from the value this repository ships with.

The failure people remember is the half-boot. The process starts, the health endpoint answers
200, and the service cannot do its job because a dependency was never there. A panic gives a
person reading `docker logs` a backtrace and an orchestrator a restart loop. A refusal gives
them a sentence.

## Decision

**One reader.** `infrastructure::settings::Settings::from_env()` is the only place that names
an environment variable, and every name carries the `KIT_` prefix. A blank value is treated as
absent, so an empty line in a compose file keeps the default instead of importing an empty
string into a signature.

**A function, not a panic.** `assert_runtime(app_env, dev_jwt_secret, cursor_secret) ->
Result<(), String>` answers with the reason:

- an environment outside `development`, `staging`, `production`;
- a development signing secret present outside development;
- any secret shorter than 32 bytes;
- the template cursor secret kept outside development.

`build()` calls it, then `assert_hard_dependencies(MANIFEST.hard_deps, settings.services_actifs)`.
A missing hard dependency is the same kind of refusal: one line to stderr, exit 1.

**Frozen at boot.** `KIT_SERVICES_ACTIFS` is parsed once into `Settings` and never re-read, so
a service cannot acquire a dependency mid-process. `/health/ports` answers the declared list
against the active one, which is how an operator sees the difference without a shell.

**Two sources, one fact.** `src/manifest.rs` states the code and the dependencies the process
enforces; `config.yaml` states them for the platform. `tests/manifest.rs` fails on any drift,
including a dependency declared both hard and soft. A test also pins `config.yaml`'s `service`
key to `CARGO_PKG_NAME`, so a copied directory cannot advertise a name Cargo does not have.

**Memory is a mode, not a fallback.** `KIT_DATABASE_URL` defaults to `memory://template`, which
is why `make run` works before `make up`. `migrate` and the outbox relay refuse that URL with
their own sentence. Nothing silently no-ops.

## Consequences

- Every refusal is unit-testable without touching a process environment: the gate is a pure
  function of three strings, and `crates/infrastructure/src/tests/settings.rs` drives it
  directly.
- Readiness is separate from the gate. `/health/ready` runs bounded 750 ms probes over
  closures passed in by the composition, so `api` answers 503 without ever naming a driver.
- A misconfigured staging never serves traffic. The orchestrator sees a dead process and a
  reason, not a healthy service that fails on the first write.
- Defaults are development-shaped on purpose. Production is reachable only by naming each
  variable, which is the point of the prefix.
