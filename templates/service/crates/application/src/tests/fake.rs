use std::collections::HashMap;

use async_trait::async_trait;
use domain::{Sample, SampleCreated};
use kit_core::DomainError;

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
}
