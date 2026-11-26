//! Use cases. This crate knows the ports, never an adapter.

mod access;
mod ports;
mod relay;
mod samples;

pub use access::require;
pub use ports::{
    Actor, CreateSampleResult, OutboxStore, PendingEvent, Publisher, SampleStoreFactory,
    SampleUnitOfWork, StoredResponse,
};
pub use relay::relay_once;
pub use samples::{create_sample, delete_sample, get_sample, list_samples, update_sample};

#[cfg(test)]
mod tests;
