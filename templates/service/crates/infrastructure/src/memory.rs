use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use application::{SampleStoreFactory, SampleUnitOfWork, StoredResponse};
use async_trait::async_trait;
use domain::{Sample, SampleCreated};
use kit_core::{version_conflict, DomainError};

#[derive(Default)]
struct Db {
    samples: HashMap<String, Sample>,
    keys: HashMap<String, StoredResponse>,
    events: Vec<SampleCreated>,
}

/// The rows an in-memory unit of work shares with every other unit of the same process.
/// Without it, a factory opening a fresh unit per request would forget everything between
/// two calls and idempotency replay would never fire.
#[derive(Default)]
pub struct MemoryStore(Mutex<Db>);

impl MemoryStore {
    pub fn events(&self) -> Vec<SampleCreated> {
        self.lock().events.clone()
    }

    /// One lock, released before any `await`: a poison here means a test panicked while
    /// holding it, so recovery is the only way to keep the other tests meaningful.
    fn lock(&self) -> MutexGuard<'_, Db> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct MemoryUnitOfWork {
    store: Arc<MemoryStore>,
}

/// Opens a unit per request, all of them reading the same `MemoryStore`.
pub struct MemoryFactory {
    store: Arc<MemoryStore>,
}

impl MemoryFactory {
    pub fn new(store: Arc<MemoryStore>) -> Self {
        Self { store }
    }
}

impl Default for MemoryFactory {
    fn default() -> Self {
        Self::new(Arc::new(MemoryStore::default()))
    }
}

impl SampleStoreFactory for MemoryFactory {
    fn open(&self) -> Box<dyn SampleUnitOfWork> {
        Box::new(MemoryUnitOfWork {
            store: Arc::clone(&self.store),
        })
    }
}

#[async_trait]
impl SampleUnitOfWork for MemoryUnitOfWork {
    async fn replay(&self, key: &str) -> Result<Option<StoredResponse>, DomainError> {
        Ok(self.store.lock().keys.get(key).cloned())
    }

    async fn get(&self, id: &str) -> Result<Option<Sample>, DomainError> {
        Ok(self.store.lock().samples.get(id).cloned())
    }

    /// Same shape as the Postgres page: `id > after`, ordered by id, capped at `limit`.
    async fn list(&self, after_id: Option<&str>, limit: i64) -> Result<Vec<Sample>, DomainError> {
        let mut rows: Vec<Sample> = self
            .store
            .lock()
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
        let mut db = self.store.lock();
        db.samples.insert(sample.id.clone(), sample);
        db.keys.insert(stored.key.clone(), stored);
        db.events.push(event);
        Ok(())
    }

    async fn save(&mut self, sample: Sample, expected_version: u32) -> Result<(), DomainError> {
        let mut db = self.store.lock();
        if !db
            .samples
            .get(&sample.id)
            .is_some_and(|stored| stored.version == expected_version)
        {
            return Err(version_conflict());
        }
        db.samples.insert(sample.id.clone(), sample);
        Ok(())
    }

    async fn remove(&mut self, id: &str, expected_version: u32) -> Result<(), DomainError> {
        let mut db = self.store.lock();
        if !db
            .samples
            .get(id)
            .is_some_and(|stored| stored.version == expected_version)
        {
            return Err(version_conflict());
        }
        db.samples.remove(id);
        Ok(())
    }
}
