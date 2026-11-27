use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use application::SampleStoreFactory;

use crate::graphql::Graph;

/// One readiness probe. The composition builds these closures because it owns the drivers;
/// a handler only awaits them, which is how the transport crate stays driver-free.
pub type Check = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// What this service declares and what the platform says is up. An operator must see a
/// declared dependency that somebody switched off.
pub struct Ports {
    pub declared: Vec<String>,
    pub active: Vec<String>,
}

/// Token material the transport needs. The composition builds it from settings; a
/// handler never reads the environment.
#[derive(Clone)]
pub struct Auth {
    pub secret: Vec<u8>,
    pub audience: String,
}

/// State handed to the router. It holds ports, never an adapter, which is why this crate
/// can stay independent of `infrastructure`.
pub struct AppState {
    pub store: Arc<dyn SampleStoreFactory>,
    pub auth: Auth,
    /// Signs the page markers. A secret like any other: it never reaches a client, and a
    /// cursor from another service is refused.
    pub cursor_secret: String,
    pub readiness: Arc<Vec<Check>>,
    pub ports: Arc<Ports>,
    /// The compiled document schema and the bounds a document cannot move. Shared, not cloned
    /// per request: a schema is a registry of every type in the API.
    pub graph: Arc<Graph>,
}

impl AppState {
    pub fn new(
        store: Arc<dyn SampleStoreFactory>,
        auth: Auth,
        cursor_secret: String,
        readiness: Vec<Check>,
        ports: Ports,
        graph: Graph,
    ) -> Self {
        Self {
            store,
            auth,
            cursor_secret,
            readiness: Arc::new(readiness),
            ports: Arc::new(ports),
            graph: Arc::new(graph),
        }
    }
}

impl Clone for AppState {
    fn clone(&self) -> Self {
        Self {
            store: Arc::clone(&self.store),
            auth: self.auth.clone(),
            cursor_secret: self.cursor_secret.clone(),
            readiness: Arc::clone(&self.readiness),
            ports: Arc::clone(&self.ports),
            graph: Arc::clone(&self.graph),
        }
    }
}
