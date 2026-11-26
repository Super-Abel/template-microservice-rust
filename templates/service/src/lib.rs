//! Composition root: the only place allowed to know every layer at once.

pub mod composition;
pub mod manifest;

pub use composition::build;
pub use manifest::ServiceManifest;
