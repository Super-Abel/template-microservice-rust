//! Transport layer, and the only crate that touches a transport. Two doors over one set of use
//! cases: `routes` for verbs and headers, `graphql` for one document endpoint. Both authenticate
//! through `auth`, both map a `DomainError` to the same slug, and neither decides anything about a
//! row. It never opens a transaction and never imports the infrastructure crate.

mod auth;
mod body;
mod contract;
mod graphql;
mod ide;
mod problems;
mod routes;
mod state;

pub use auth::Caller;
pub use body::MAX_BODY_BYTES;
pub use graphql::Graph;
pub use problems::failure;
pub use routes::router;
pub use state::{AppState, Auth, Check, Ports};
