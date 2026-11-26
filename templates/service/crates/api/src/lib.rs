//! Transport layer. It authenticates the caller, calls use cases and maps their
//! errors. It never opens a transaction and never imports the infrastructure crate.

mod auth;
mod problems;
mod routes;
mod state;

pub use auth::Caller;
pub use problems::failure;
pub use routes::router;
pub use state::{AppState, Auth, Check, Ports};
