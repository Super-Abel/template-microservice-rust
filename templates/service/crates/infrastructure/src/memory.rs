use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use application::{SampleStoreFactory, SampleUnitOfWork, StoredResponse};
use async_trait::async_trait;
use domain::{Sample, SampleCreated};
use kit_core::DomainError;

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
}
