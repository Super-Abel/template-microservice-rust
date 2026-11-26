-- Platform tables, owned by kit-db. A service reads them through its own adapter and never
-- redefines them (templates/service/tests/migrations.rs refuses the copy). `IF NOT EXISTS`
-- keeps `svc-template migrate` rerunnable on a database that already has them.
CREATE TABLE IF NOT EXISTS inbox (
    consumer TEXT NOT NULL,
    event_id TEXT NOT NULL,
    PRIMARY KEY (consumer, event_id)
);

CREATE TABLE IF NOT EXISTS idempotency_key (
    key TEXT PRIMARY KEY,
    request_hash TEXT NOT NULL,
    resource_id TEXT NOT NULL
);

-- The relay claims a row before it talks to the broker, so two relays never publish the
-- same event. A claim that was never stamped (a killed worker) becomes pending again after
-- the visibility timeout in the relay's own query.
CREATE TABLE IF NOT EXISTS outbox (
    id TEXT PRIMARY KEY,
    event_type TEXT NOT NULL,
    payload TEXT NOT NULL,
    published_at TIMESTAMPTZ,
    claimed_at TIMESTAMPTZ
);

-- The relay only ever reads unpublished rows, in id order (UUIDv7, so creation order).
CREATE INDEX IF NOT EXISTS outbox_pending
    ON outbox (id)
    WHERE published_at IS NULL;
