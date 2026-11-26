//! Events leave the process through the outbox. The request path only inserts a row.

use serde::{Deserialize, Serialize};

pub const EXCHANGE: &str = "app.events";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEvent {
    pub id: String,
    pub event_type: String,
    pub payload: String,
    pub published_at: Option<String>,
}

#[derive(Default)]
pub struct Outbox {
    events: Vec<OutboxEvent>,
}

impl Outbox {
    pub fn publish(&mut self, event: OutboxEvent) {
        self.events.push(event);
    }

    pub fn pending(&self) -> impl Iterator<Item = &OutboxEvent> {
        self.events
            .iter()
            .filter(|event| event.published_at.is_none())
    }

    /// Confirm the publisher before marking `published_at`.
    pub fn mark_published(&mut self, id: &str, at: &str) -> bool {
        let Some(event) = self.events.iter_mut().find(|event| event.id == id) else {
            return false;
        };
        event.published_at = Some(at.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_marks_an_event_only_after_publish() {
        let mut outbox = Outbox::default();
        outbox.publish(OutboxEvent {
            id: "1".into(),
            event_type: "app.sample.created.v1".into(),
            payload: "{}".into(),
            published_at: None,
        });
        let id = outbox.pending().next().unwrap().id.clone();
        assert!(outbox.mark_published(&id, "2026-01-01T00:00:00Z"));
        assert!(outbox.pending().next().is_none());
    }
}
