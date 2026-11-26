# ADR 0004 — The REST cycle a resource exposes

**Status:** accepted
**Date:** 2026-11-27
**Decider:** template owner

## Context

ADR 0001 gives a service its crates and its single composition seam. ADR 0002 makes a write and
its event atomic and a retry harmless. Neither says what the verbs do once the resource exists.
A client that reads a row, edits it for ten seconds and posts it back will, without a rule,
overwrite whatever landed during those ten seconds. A template that demos only a POST teaches
the create and leaves every project to invent the rest — and the Rust and Python templates would
then invent it twice, differently.

## Decision

**The aggregate version is the ETag.** `ETag: "<version>"`, the counter the domain already bumps
on every change. Not a hash of the body: the body changes shape as the service evolves, the
version does not.

**A write to an existing resource requires `If-Match`.** Absent answers `428 if-match-required`,
present but not a version answers `400 if-match-invalid`, a version the row no longer holds
answers `409 version-conflict`. 428 before 400 is deliberate: a client that skipped the read
needs a different instruction from one whose header is malformed.

**The version is checked twice.** `Sample::assert_version` rejects a stale caller in the domain
crate, before any write. The adapter then runs `WHERE id = … AND version = …` and reads
`rows_affected()`, which closes the window between that read and that write. Two requests that
both read version 1 cannot both write version 2 — the loser sees zero rows, which costs no lock
and no retry.

**A create answers 201 with `Location` and `ETag`.** A replay under the same key returns that
first answer, same status and same bytes. The fact that a replay happened belongs to the log,
not to the response body: a client that branches on 201 must not read its own successful retry
as a failure.

**A delete answers 204 with no body** and requires `If-Match`. A later read is 404.

**A collection pages by keyset, never by offset.** `WHERE id > $1 ORDER BY id LIMIT n + 1`,
ordered on the UUIDv7 id, which is monotonic and already the primary key. A page carries
`next_cursor`, absent on the last page. The cursor is
`base64url(value | hex_hmac_sha256(value, secret))`, so a client cannot walk to an id it was
never handed, and an offset cannot drift as rows arrive behind it.

**A page size outside 1..100 is a 400, not a clamp.** A caller asking for 5 000 rows has a bug;
answering 100 would hide it behind a response that looks correct.

## Consequences

- A client must read before it can write, which is the point: an editor holding a stale copy
  fails loudly instead of silently reverting a colleague's change.
- Any state change bumps the version, so an `ETag` is invalidated by a change the client cannot
  see in the body, such as a status transition. A 409 is a re-read, not a retry.
- `KIT_CURSOR_SECRET` is separate from the JWT signing secret so it can rotate without logging
  anyone out. Rotating it invalidates pages that are in flight.
- Both templates serve the same verbs, the same codes and byte-identical cursors, and a test in
  `kit-web` pins a cursor the Python template signed.
- The skeleton hard-deletes the row. An aggregate that must keep history substitutes a terminal
  state for the `DELETE` and keeps the headers and the version guard as they are.
