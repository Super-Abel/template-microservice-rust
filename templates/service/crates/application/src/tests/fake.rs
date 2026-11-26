use std::collections::HashMap;

use async_trait::async_trait;
use domain::{Sample, SampleCreated};
use kit_core::{version_conflict, DomainError};

use crate::ports::{SampleUnitOfWork, StoredResponse};

/// Test double: records what a use case wrote, without any adapter.
#[derive(Default)]
pub struct FakeUnit {
    pub samples: HashMap<String, Sample>,
    pub keys: HashMap<String, StoredResponse>,
    pub events: Vec<SampleCreated>,
}

#[async_trait]
impl SampleUnitOfWork for FakeUnit {
    async fn replay(&self, key: &str) -> Result<Option<StoredResponse>, DomainError> {
        Ok(self.keys.get(key).cloned())
    }

    async fn get(&self, id: &str) -> Result<Option<Sample>, DomainError> {
        Ok(self.samples.get(id).cloned())
    }

    /// Sorted by id and filtered with `>`, exactly like the adapters: a UUIDv7 orders itself
    /// by creation, so one comparison is both the page and the ordering.
    async fn list(&self, after_id: Option<&str>, limit: i64) -> Result<Vec<Sample>, DomainError> {
        let mut rows: Vec<Sample> = self
            .samples
            .values()
            .filter(|sample| after_id.is_none_or(|after| sample.id.as_str() > after))
            .cloned()
            .collect();
        rows.sort_by(|left, right| left.id.cmp(&right.id));
        rows.truncate(limit.max(0) as usize);
        Ok(rows)
    }

    async fn insert(
        &mut self,
        sample: Sample,
        event: SampleCreated,
        stored: StoredResponse,
    ) -> Result<(), DomainError> {
        self.samples.insert(sample.id.clone(), sample);
        self.keys.insert(stored.key.clone(), stored);
        self.events.push(event);
        Ok(())
    }

    async fn save(&mut self, sample: Sample, expected_version: u32) -> Result<(), DomainError> {
        let seen = self
            .samples
            .get(&sample.id)
            .is_some_and(|stored| stored.version == expected_version);
        if !seen {
            return Err(version_conflict());
        }
        self.samples.insert(sample.id.clone(), sample);
        Ok(())
    }

    async fn remove(&mut self, id: &str, expected_version: u32) -> Result<(), DomainError> {
        let seen = self
            .samples
            .get(id)
            .is_some_and(|stored| stored.version == expected_version);
        if !seen {
            return Err(version_conflict());
        }
        self.samples.remove(id);
        Ok(())
    }
}
