//! Postgres outbox: the request path inserts, this relay reads.

use async_trait::async_trait;
use kit_core::{dependency_unavailable, DomainError};
use sqlx::postgres::PgPool;
use sqlx::Row;

use application::{OutboxStore, PendingEvent};

pub struct SqlOutbox {
    pool: PgPool,
}

impl SqlOutbox {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl OutboxStore for SqlOutbox {
    /// Two statements, one transaction. The `FOR UPDATE SKIP LOCKED` select makes the batch
    /// disjoint from any other relay while the locks are held; the `claimed_at` write makes
    /// it disjoint after they are released. A claim that never reaches `mark_published`
    /// falls back into this pool after the 30-second timeout below, which is longer than a
    /// broker round trip and shorter than a deploy. An event is late, never lost.
    ///
    /// `ORDER BY id` is chronological here and costs no extra index: the ids are UUIDv7.
    async fn pending(&self, limit: i64, now: &str) -> Result<Vec<PendingEvent>, DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|_| dependency_unavailable())?;
        let ids = sqlx::query(
            "SELECT id FROM outbox \
             WHERE published_at IS NULL \
               AND (claimed_at IS NULL \
                    OR claimed_at < CAST($2 AS TIMESTAMPTZ) - INTERVAL '30 seconds') \
             ORDER BY id LIMIT $1 \
             FOR UPDATE SKIP LOCKED",
        )
        .bind(limit)
        .bind(now)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| dependency_unavailable())?;
        let taken: Vec<String> = ids.iter().map(|row| row.get("id")).collect();
        if taken.is_empty() {
            tx.commit().await.map_err(|_| dependency_unavailable())?;
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "UPDATE outbox SET claimed_at = CAST($2 AS TIMESTAMPTZ) \
             WHERE id = ANY($1) \
             RETURNING id, event_type, payload",
        )
        .bind(&taken)
        .bind(now)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| dependency_unavailable())?;
        tx.commit().await.map_err(|_| dependency_unavailable())?;
        Ok(rows
            .into_iter()
            .map(|row| PendingEvent {
                id: row.get("id"),
                event_type: row.get("event_type"),
                payload: row.get("payload"),
            })
            .collect())
    }

    /// A text instant, cast by Postgres: `published_at` is a `timestamptz` and the template
    /// keeps a calendar-free core (`kit_core::now_utc`). The `published_at IS NULL` guard
    /// makes a second stamp a no-op instead of a rewritten history.
    async fn mark_published(&self, id: &str, at: &str) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE outbox SET published_at = CAST($2 AS TIMESTAMPTZ) \
             WHERE id = $1 AND published_at IS NULL",
        )
        .bind(id)
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(|_| dependency_unavailable())?;
        Ok(())
    }
}
