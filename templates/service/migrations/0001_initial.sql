-- The aggregate tables of this service. `inbox`, `idempotency_key` and `outbox` come from
-- `kit-db::MIGRATION_0001`, which `svc-template migrate` applies first.
CREATE TABLE IF NOT EXISTS samples (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    status TEXT NOT NULL,
    version INTEGER NOT NULL
);
