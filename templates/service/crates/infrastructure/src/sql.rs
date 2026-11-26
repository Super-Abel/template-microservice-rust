//! Postgres adapter. Queries are built at runtime, never with the compile-time macros:
//! a template must clone and build without a database anywhere in sight.

use application::{SampleStoreFactory, SampleUnitOfWork, StoredResponse};
use async_trait::async_trait;
use domain::{Sample, SampleCreated, SampleStatus};
use kit_core::{dependency_unavailable, idempotency_key_reused, row_unreadable, DomainError};
use sqlx::postgres::PgPool;
use sqlx::{PgTransaction, Row};

/// The type this service publishes, exactly as `crates/kit-events/src/events.yaml` lists it.
pub const EVENT_TYPE: &str = "app.sample.created.v1";

/// Postgres' unique violation. The adapter recognises it instead of relaying the driver:
/// a use case must not learn SQL.
const UNIQUE_VIOLATION: &str = "23505";

/// Pooled adapter. One unit per request, so the pool stays the concurrency control.
pub struct SqlFactory {
    pool: PgPool,
}

impl SqlFactory {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl SampleStoreFactory for SqlFactory {
    fn open(&self) -> Box<dyn SampleUnitOfWork> {
        Box::new(SqlUnitOfWork {
            pool: self.pool.clone(),
        })
    }
}

pub struct SqlUnitOfWork {
    pool: PgPool,
}

#[async_trait]
impl SampleUnitOfWork for SqlUnitOfWork {
    async fn replay(&self, key: &str) -> Result<Option<StoredResponse>, DomainError> {
        let row = sqlx::query(
            "SELECT key, request_hash, resource_id FROM idempotency_key WHERE key = $1",
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| dependency_unavailable())?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(StoredResponse {
            key: row.get("key"),
            request_hash: row.get("request_hash"),
            resource_id: row.get("resource_id"),
        }))
    }

    async fn get(&self, id: &str) -> Result<Option<Sample>, DomainError> {
        let row = sqlx::query("SELECT id, name, status, version FROM samples WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|_| dependency_unavailable())?;
        let Some(row) = row else { return Ok(None) };
        let status =
            SampleStatus::parse(&row.get::<String, _>("status")).ok_or_else(row_unreadable)?;
        Ok(Some(Sample {
            id: row.get("id"),
            name: row.get("name"),
            status,
            version: row.get::<i32, _>("version") as u32,
        }))
    }

    /// Sample row, outbox row and idempotency key commit together: a consumer must never
    /// see an event whose aggregate rolled back, and a replay must never find a key whose
    /// sample is gone.
    async fn insert(
        &mut self,
        sample: Sample,
        event: SampleCreated,
        stored: StoredResponse,
    ) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|_| dependency_unavailable())?;
        sqlx::query("INSERT INTO samples (id, name, status, version) VALUES ($1, $2, $3, $4)")
            .bind(&sample.id)
            .bind(&sample.name)
            .bind(sample.status.as_str())
            .bind(i32::try_from(sample.version).unwrap_or(i32::MAX))
            .execute(&mut *tx)
            .await
            .map_err(|error| sql_failure(&error))?;
        write_outbox(&mut tx, &event).await?;
        sqlx::query(
            "INSERT INTO idempotency_key (key, request_hash, resource_id) VALUES ($1, $2, $3)",
        )
        .bind(&stored.key)
        .bind(&stored.request_hash)
        .bind(&stored.resource_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| sql_failure(&error))?;
        tx.commit().await.map_err(|_| dependency_unavailable())
    }
}

async fn write_outbox(
    tx: &mut PgTransaction<'_>,
    event: &SampleCreated,
) -> Result<(), DomainError> {
    let payload = serde_json::json!({
        "event_id": event.event_id,
        "sample_id": event.sample_id,
        "name": event.name,
    })
    .to_string();
    sqlx::query("INSERT INTO outbox (id, event_type, payload) VALUES ($1, $2, $3)")
        .bind(&event.event_id)
        .bind(EVENT_TYPE)
        .bind(payload)
        .execute(&mut **tx)
        .await
        .map_err(|error| sql_failure(&error))?;
    Ok(())
}

/// A duplicate key means two requests raced on the same idempotency key. The constraint,
/// not the read in the use case, is what makes that safe.
fn sql_failure(error: &sqlx::Error) -> DomainError {
    if let Some(code) = error.as_database_error().and_then(|error| error.code()) {
        if code == UNIQUE_VIOLATION {
            return idempotency_key_reused();
        }
    }
    dependency_unavailable()
}
