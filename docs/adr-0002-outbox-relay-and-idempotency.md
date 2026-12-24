# ADR 0002 — Outbox relay and request idempotency

**Status:** accepted
**Date:** 2026-11-26
**Decider:** template owner
**Relates to:** ADR 0001

## Context

A request that writes a row and publishes an event owns two commits and cannot join them.
A client that retries does the whole thing twice. The Python skeleton closes both windows
with a middleware, an ORM session and a `pg_notify` listener. None of those exist here: axum
hands a handler raw bytes, SQLx hands it a transaction, lapin hands it a confirmation that is
itself a future.

The rules survive the change of language. What changes is the place each one can be enforced.

## Decision

**One write, three rows.** `SampleUnitOfWork::insert(sample, event, stored)` is the only
mutation the use case has. The Postgres adapter opens one `PgTransaction` and writes
`samples`, `outbox` and `idempotency_key` inside it, then commits. There is no publish method,
so there is no call site that can forget the event.

**The claim comes before the broker.** `SqlOutbox::pending` runs two statements in one
transaction. `SELECT … FOR UPDATE SKIP LOCKED` takes the batch, `UPDATE … SET claimed_at =
$now RETURNING` marks it and hands the rows back. A relay killed mid-batch releases its claim
after 30 seconds, so an event is late rather than lost. Two relays are then disjoint without a
coordinator, which is what `docs/rules.md` rule 5 promises.

**The confirmation is awaited.** `LapinPublisher` puts its channel in confirm mode and sends
persistent messages, so `publish` resolves only after the broker acks; a nack is a failure. A
failed publish drops the channel and the next one opens a new connection.
`application::relay_once` stamps `published_at` afterwards, with `AND published_at IS NULL` so
a second stamp cannot rewrite history. The stamp takes the confirm instant, not the tick
instant. The ordering is a rule, so it lives in `application` and is tested against a fake
publisher that can refuse; the SQL is a mechanism and stays in `infrastructure`.

**The key is the body.** A `POST` without `Idempotency-Key` is a `400` in
`application/problem+json`. The route keeps the raw `Bytes`, hashes them with
`kit_core::body_hash` (SHA-256) and only then parses, so a replay needs the same bytes:
reformatted JSON is a different request and answers `409 idempotency-key-reused`. Two racing
writers settle on the unique index, not on a read. SQLSTATE 23505 becomes that error inside
the adapter, so the use case never learns SQL.

**The batch is ordered.** `ORDER BY id` is creation order because the ids are UUIDv7, and the
partial index on `published_at IS NULL` keeps the scan cheap. A tick stops at the first failed
publish; the next tick retries the same rows in the same order.

**The catalog is a boot gate.** `kit_events::assert_subscribed_subset()` reads `events.yaml`
before the listener binds. A service subscribed to a type nobody publishes refuses to start.

## Consequences

- Delivery is at-least-once everywhere. The `inbox` row written with the handler's effect is
  what makes the effect happen once, not the broker.
- A write path opens no AMQP connection. A broker outage delays propagation and changes no
  HTTP outcome.
- The relay refuses `memory://`. An in-memory store has no outbox table, so a worker started
  against it exits with a reason instead of idling on an empty loop.
- `outbox` needs a retention job. `published_at` marks a row done, not disposable.
- A 30-second claim timeout is shorter than a deploy and longer than a round trip. Tuning it
  is a one-line change in `infrastructure/src/outbox.rs`.
