//! Persistence contracts. The repository does not commit: the use case opens the unit of work.

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("{0}")]
pub struct DbError(pub &'static str);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdempotencyKey {
    pub key: String,
    pub request_hash: String,
    pub resource_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxKey {
    pub consumer: String,
    pub event_id: String,
}

/// One transaction. `commit` is called by the use case, never by a repository method.
pub trait UnitOfWork {
    fn commit(&mut self) -> Result<(), DbError>;
    fn rollback(&mut self);
}

#[derive(Default)]
pub struct MemoryUnitOfWork {
    open: bool,
    committed: bool,
    idempotency: Vec<IdempotencyKey>,
    inbox: Vec<InboxKey>,
}

impl MemoryUnitOfWork {
    pub fn begin() -> Self {
        Self {
            open: true,
            committed: false,
            idempotency: Vec::new(),
            inbox: Vec::new(),
        }
    }

    pub fn remember_request(&mut self, key: IdempotencyKey) -> Result<(), DbError> {
        self.ensure_open()?;
        if self.idempotency.iter().any(|item| item.key == key.key) {
            return Err(DbError("idempotency key already stored"));
        }
        self.idempotency.push(key);
        Ok(())
    }

    pub fn find_request(&self, key: &str) -> Option<&IdempotencyKey> {
        self.idempotency.iter().find(|item| item.key == key)
    }

    /// Insert `(consumer, event_id)` in the same transaction as the effect.
    pub fn consume(&mut self, key: InboxKey) -> Result<bool, DbError> {
        self.ensure_open()?;
        if self.inbox.iter().any(|item| item == &key) {
            return Ok(false);
        }
        self.inbox.push(key);
        Ok(true)
    }

    fn ensure_open(&self) -> Result<(), DbError> {
        if self.open {
            Ok(())
        } else {
            Err(DbError("unit of work is closed"))
        }
    }
}

impl UnitOfWork for MemoryUnitOfWork {
    fn commit(&mut self) -> Result<(), DbError> {
        self.ensure_open()?;
        self.open = false;
        self.committed = true;
        Ok(())
    }

    fn rollback(&mut self) {
        self.open = false;
        self.committed = false;
        self.idempotency.clear();
        self.inbox.clear();
    }
}

pub const MIGRATION_0001: &str = include_str!("migration_0001.sql");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_inbox_row_is_a_no_op() {
        let mut uow = MemoryUnitOfWork::begin();
        let key = InboxKey {
            consumer: "api".into(),
            event_id: "evt-1".into(),
        };
        assert!(uow.consume(key.clone()).unwrap());
        assert!(!uow.consume(key).unwrap());
        uow.commit().unwrap();
    }

    #[test]
    fn migration_creates_inbox_and_outbox() {
        // `IF NOT EXISTS` belongs in the assertion: the file must survive a second run.
        for table in ["inbox", "outbox", "idempotency_key"] {
            assert!(
                MIGRATION_0001.contains(&format!("CREATE TABLE IF NOT EXISTS {table}")),
                "{table} missing from the platform DDL"
            );
        }
    }

    #[test]
    fn the_outbox_is_claimable_and_indexed_for_a_relay() {
        assert!(MIGRATION_0001.contains("published_at TIMESTAMPTZ"));
        assert!(MIGRATION_0001.contains("claimed_at TIMESTAMPTZ"));
        // The relay is the only reader of this table and it never wants a published row.
        assert!(MIGRATION_0001.contains("WHERE published_at IS NULL"));
    }
}
