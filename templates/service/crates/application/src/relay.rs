use kit_core::{now_utc, DomainError};

use crate::ports::{OutboxStore, Publisher};

/// Move at most `limit` events to the broker, stamping a row only after the broker
/// confirmed. A row whose publish failed keeps its claim until the visibility timeout
/// expires, then the next relay tries it again. The consumer's inbox is what absorbs the
/// duplicate. The stamp takes the confirm instant, not the tick instant: a row published
/// late must not claim it left early.
pub async fn relay_once(
    store: &(impl OutboxStore + ?Sized),
    publisher: &(impl Publisher + ?Sized),
    limit: i64,
) -> Result<usize, DomainError> {
    let mut published = 0;
    for event in store.pending(limit, &now_utc()).await? {
        publisher.publish(&event).await?;
        store.mark_published(&event.id, &now_utc()).await?;
        published += 1;
    }
    Ok(published)
}
