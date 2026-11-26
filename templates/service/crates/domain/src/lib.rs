//! Business invariants. This crate builds without Axum, Tokio net, SQLx or serde.

mod events;
mod samples;

pub use events::SampleCreated;
pub use samples::{Sample, SampleStatus};

#[cfg(test)]
mod tests;
