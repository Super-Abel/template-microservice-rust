//! Adapters. Only this crate may depend on a driver (SQLx, Redis, an object store).

pub mod memory;
pub mod messaging;
pub mod outbox;
pub mod probes;
pub mod settings;
pub mod sql;

#[cfg(test)]
mod tests;
