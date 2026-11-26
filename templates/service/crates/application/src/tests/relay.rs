use std::sync::Mutex;

use async_trait::async_trait;
use kit_core::{dependency_unavailable, DomainError};

use crate::ports::{OutboxStore, PendingEvent, Publisher};
use crate::relay::relay_once;

#[derive(Default)]
struct FakeStore {
    pending: Mutex<Vec<PendingEvent>>,
    claims: Mutex<Vec<String>>,
    stamped: Mutex<Vec<(String, String)>>,
}

#[async_trait]
impl OutboxStore for FakeStore {
    /// A peek, not a take: one relay reads this store, so a row whose publish failed is
    /// simply still there on the next tick. Postgres buys the same behaviour with a claim
    /// and a visibility timeout.
    async fn pending(&self, limit: i64, now: &str) -> Result<Vec<PendingEvent>, DomainError> {
        self.claims.lock().unwrap().push(now.to_owned());
        Ok(self
            .pending
            .lock()
            .unwrap()
            .iter()
            .take(limit as usize)
            .cloned()
            .collect())
    }

    async fn mark_published(&self, id: &str, at: &str) -> Result<(), DomainError> {
        self.stamped
            .lock()
            .unwrap()
            .push((id.to_owned(), at.to_owned()));
        Ok(())
    }
}

struct FakePublisher {
    fail_on: Option<String>,
}

#[async_trait]
impl Publisher for FakePublisher {
    async fn publish(&self, event: &PendingEvent) -> Result<(), DomainError> {
        if self.fail_on.as_deref() == Some(event.id.as_str()) {
            return Err(dependency_unavailable());
        }
        Ok(())
    }
}

fn store_with(ids: &[&str]) -> FakeStore {
    FakeStore {
        pending: Mutex::new(
            ids.iter()
                .map(|id| PendingEvent {
                    id: (*id).to_owned(),
                    event_type: "app.sample.created.v1".into(),
                    payload: "{}".into(),
                })
                .collect(),
        ),
        claims: Mutex::new(Vec::new()),
        stamped: Mutex::new(Vec::new()),
    }
}

fn stamped(store: &FakeStore) -> Vec<String> {
    store
        .stamped
        .lock()
        .unwrap()
        .iter()
        .map(|(id, _)| id.clone())
        .collect()
}

#[tokio::test]
async fn a_row_is_stamped_only_after_the_broker_confirmed() {
    let store = store_with(&["e-1", "e-2"]);
    let count = relay_once(&store, &FakePublisher { fail_on: None }, 10)
        .await
        .unwrap();
    assert_eq!(count, 2);
    assert_eq!(stamped(&store), vec!["e-1".to_owned(), "e-2".to_owned()]);
}

#[tokio::test]
async fn a_refused_publish_leaves_the_row_pending() {
    let store = store_with(&["e-1", "e-2"]);
    let error = relay_once(
        &store,
        &FakePublisher {
            fail_on: Some("e-1".into()),
        },
        10,
    )
    .await
    .unwrap_err();
    assert_eq!(error.status, 503);
    assert!(stamped(&store).is_empty());
    assert_eq!(store.pending.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn the_limit_bounds_one_tick() {
    let store = store_with(&["e-1", "e-2"]);
    let count = relay_once(&store, &FakePublisher { fail_on: None }, 1)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(stamped(&store), vec!["e-1".to_owned()]);
}

#[tokio::test]
async fn a_tick_claims_once_and_stamps_with_an_instant() {
    let store = store_with(&["e-1", "e-2"]);
    relay_once(&store, &FakePublisher { fail_on: None }, 10)
        .await
        .unwrap();
    // One claim per tick: the batch is taken whole, then stamped row by row.
    let claims = store.claims.lock().unwrap().clone();
    assert_eq!(claims.len(), 1);
    assert!(claims[0].ends_with('Z'), "not an instant: {}", claims[0]);
    for (_, at) in store.stamped.lock().unwrap().iter() {
        assert!(at.ends_with('Z'), "not an instant: {at}");
    }
}
