use async_trait::async_trait;
use domain::{Sample, SampleCreated};
use kit_core::DomainError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredResponse {
    pub key: String,
    pub request_hash: String,
    pub resource_id: String,
}

#[derive(Debug)]
pub struct CreateSampleResult {
    pub sample: Sample,
    pub replayed: bool,
}

/// The caller, as the transport resolved it. Permission strings come from `kit-authz`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub sub: String,
    pub org: String,
    pub permissions: Vec<String>,
}

/// Port implemented by the in-memory store and by Postgres. A unit of work is the state
/// of one request, hence `&mut self` on the write: the transport opens one, the use case
/// mutates it, and it is dropped at the end of the request.
#[async_trait]
pub trait SampleUnitOfWork: Send + Sync {
    /// `Result` wraps `Option` on purpose: a read that failed is not a row that is
    /// missing. Collapsing the two would replay a stored response as a new one.
    async fn replay(&self, key: &str) -> Result<Option<StoredResponse>, DomainError>;
    async fn get(&self, id: &str) -> Result<Option<Sample>, DomainError>;
    /// One page of samples in `id` order, starting after `after_id`. The `limit` is already
    /// the window plus one: the difference between `limit` and `limit + 1` rows is what
    /// tells a last page from a full one, without a second query for a count.
    async fn list(&self, after_id: Option<&str>, limit: i64) -> Result<Vec<Sample>, DomainError>;
    async fn insert(
        &mut self,
        sample: Sample,
        event: SampleCreated,
        stored: StoredResponse,
    ) -> Result<(), DomainError>;
    /// Write back an aggregate a use case mutated. `insert` creates, `save` replaces.
    /// `expected_version` is the version the use case read: a row that moved underneath it
    /// answers `version-conflict` instead of losing the other writer's change.
    async fn save(&mut self, sample: Sample, expected_version: u32) -> Result<(), DomainError>;
    async fn remove(&mut self, id: &str, expected_version: u32) -> Result<(), DomainError>;
}

/// Opens one unit of work per request. Object-safe on purpose: the transport holds this
/// as `Arc<dyn …>` so the router type does not change with the adapter the composition
/// picked. `Send + Sync` because axum moves the state across worker threads.
pub trait SampleStoreFactory: Send + Sync {
    fn open(&self) -> Box<dyn SampleUnitOfWork>;
}

/// A row waiting for the broker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEvent {
    pub id: String,
    pub event_type: String,
    pub payload: String,
}

/// The outbox table, seen as two moves: claim what is pending, stamp what left.
#[async_trait]
pub trait OutboxStore: Send + Sync {
    /// At most `limit` unpublished events, claimed so a second relay does not take them.
    /// `now` is the tick instant: Postgres needs it to drop a claim left behind by a
    /// killed relay, and the in-memory store has no competing reader.
    async fn pending(&self, limit: i64, now: &str) -> Result<Vec<PendingEvent>, DomainError>;
    async fn mark_published(&self, id: &str, at: &str) -> Result<(), DomainError>;
}

/// The broker. One method so the relay loop is testable with no RabbitMQ in the room.
#[async_trait]
pub trait Publisher: Send + Sync {
    async fn publish(&self, event: &PendingEvent) -> Result<(), DomainError>;
}
