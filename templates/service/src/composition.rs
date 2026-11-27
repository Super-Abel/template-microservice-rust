//! The seam: settings in, router out. This is the only module that sees an adapter and the
//! transport at once, which is why swapping the store is one line here and nowhere else.

use std::sync::Arc;
use std::time::Duration;

use api::{AppState, Auth, Check, Graph, Ports};
use application::{OutboxStore, Publisher, SampleStoreFactory};
use axum::Router;
use infrastructure::memory::{MemoryFactory, MemoryStore};
use infrastructure::messaging::LapinPublisher;
use infrastructure::outbox::SqlOutbox;
use infrastructure::probes;
use infrastructure::settings::Settings;
use infrastructure::sql::SqlFactory;
use sqlx::postgres::PgPool;
use tokio::net::TcpListener;

use crate::manifest::MANIFEST;

/// Platform tables are owned by `kit-db`; a service migration adds only its own aggregate
/// tables and `tests/migrations.rs` refuses a redefinition.
const PLATFORM_DDL: &str = kit_db::MIGRATION_0001;
const SERVICE_DDL: &str = include_str!("../migrations/0001_initial.sql");

const RELAY_TICK: Duration = Duration::from_secs(1);
const RELAY_BATCH: i64 = 50;

/// Build the router. A `String` error, not a `DomainError`: this is a reason to refuse a
/// boot, meant for a person reading `docker logs`, not for an HTTP client.
pub fn build(settings: &Settings) -> Result<Router, String> {
    settings.validates_runtime()?;
    assert_hard_dependencies(MANIFEST.hard_deps, &settings.services_actifs)?;
    let store = store(settings)?;
    let state = AppState::new(
        store_factory(&store),
        auth(settings),
        settings.cursor_secret.clone(),
        readiness(&store, settings),
        ports(settings),
        graph(settings),
    );
    Ok(api::router(state))
}

/// The document door is compiled once, at boot, from two bounds the operator set and one flag that
/// says whether a console may be served. A query cannot move any of them.
fn graph(settings: &Settings) -> Graph {
    Graph::new(
        settings.graphql_max_depth,
        settings.graphql_max_complexity,
        settings.is_development(),
    )
}

/// A hard dependency missing from `KIT_SERVICES_ACTIFS` stops the boot. A service that
/// starts anyway answers 200 while it cannot do its job, which is the worst failure an
/// orchestrator can see.
pub fn assert_hard_dependencies(hard_deps: &[&str], active: &[String]) -> Result<(), String> {
    let missing: Vec<&str> = hard_deps
        .iter()
        .copied()
        .filter(|dep| !active.iter().any(|a| a == dep))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "KIT_SERVICES_ACTIFS is missing a hard dependency: {missing:?}"
    ))
}

/// The one choice between adapters. `memory://` is the default so `make run` works before
/// any container is up.
fn store(settings: &Settings) -> Result<Store, String> {
    if settings.is_memory() {
        return Ok(Store::Memory(Arc::new(MemoryStore::default())));
    }
    let pool = PgPool::connect_lazy(&settings.database_url)
        .map_err(|error| format!("KIT_DATABASE_URL is unusable: {error}"))?;
    Ok(Store::Postgres(pool))
}

enum Store {
    Memory(Arc<MemoryStore>),
    Postgres(PgPool),
}

fn store_factory(store: &Store) -> Arc<dyn SampleStoreFactory> {
    match store {
        Store::Memory(shared) => Arc::new(MemoryFactory::new(Arc::clone(shared))),
        Store::Postgres(pool) => Arc::new(SqlFactory::new(pool.clone())),
    }
}

fn auth(settings: &Settings) -> Auth {
    // Development signs with this secret; staging and production verify against the
    // issuer's keys, which is why a dev secret outside development is refused at boot.
    Auth {
        secret: settings.dev_jwt_secret.clone().into_bytes(),
        audience: settings.jwt_audience.clone(),
    }
}

/// Probes exist only for a real dependency: with `memory://` there is nothing to reach, and
/// an empty list is ready by definition.
fn readiness(store: &Store, settings: &Settings) -> Vec<Check> {
    let Store::Postgres(pool) = store else {
        return Vec::new();
    };
    let database = pool.clone();
    let broker = settings.amqp_url.clone();
    let cache = settings.redis_url.clone();
    vec![
        Arc::new(move || {
            let pool = database.clone();
            Box::pin(async move { probes::database(&pool).await })
        }),
        Arc::new(move || {
            let url = broker.clone();
            Box::pin(async move { probes::broker(&url).await })
        }),
        Arc::new(move || {
            let url = cache.clone();
            Box::pin(async move { probes::redis(&url).await })
        }),
    ]
}

fn ports(settings: &Settings) -> Ports {
    Ports {
        declared: MANIFEST
            .declared_deps()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        active: settings.services_actifs.clone(),
    }
}

/// `svc-template migrate` — the platform DDL first, so a service file can reference rows
/// the platform owns.
pub async fn migrate(settings: &Settings) -> Result<(), String> {
    if settings.is_memory() {
        return Err("migrate needs a real KIT_DATABASE_URL, not a memory:// one".to_owned());
    }
    let pool = PgPool::connect_lazy(&settings.database_url)
        .map_err(|error| format!("KIT_DATABASE_URL is unusable: {error}"))?;
    sqlx::raw_sql(PLATFORM_DDL)
        .execute(&pool)
        .await
        .map_err(|error| format!("platform DDL refused: {error}"))?;
    sqlx::raw_sql(SERVICE_DDL)
        .execute(&pool)
        .await
        .map_err(|error| format!("service DDL refused: {error}"))?;
    tracing::info!("migrations appliquees");
    Ok(())
}

pub fn publisher(settings: &Settings) -> Arc<dyn Publisher> {
    Arc::new(LapinPublisher::new(settings.amqp_url.clone()))
}

pub fn outbox(settings: &Settings) -> Result<Arc<dyn OutboxStore>, String> {
    if settings.is_memory() {
        return Err("the relay needs a real KIT_DATABASE_URL, not a memory:// one".to_owned());
    }
    let pool = PgPool::connect_lazy(&settings.database_url)
        .map_err(|error| format!("KIT_DATABASE_URL is unusable: {error}"))?;
    Ok(Arc::new(SqlOutbox::new(pool)))
}

/// The relay loop. A tick that fails to publish leaves its rows pending and the next tick
/// retries them, so a broker outage delays events instead of losing them.
pub async fn relay_forever(store: &dyn OutboxStore, publisher: &dyn Publisher) {
    loop {
        match application::relay_once(store, publisher, RELAY_BATCH).await {
            Ok(0) => tracing::debug!("outbox vide"),
            Ok(count) => tracing::info!(events = count, "evenements publies"),
            Err(error) => tracing::warn!(code = error.code, "tick abandonne"),
        }
        tokio::select! {
            _ = tokio::time::sleep(RELAY_TICK) => {}
            Ok(()) = tokio::signal::ctrl_c() => {
                tracing::info!("relais arrete");
                return;
            }
        }
    }
}

/// Boot the API: gate, compose, bind, then stop taking connections on Ctrl-C.
pub async fn boot(settings: Settings) -> Result<(), String> {
    kit_events::assert_subscribed_subset()?;
    let router = build(&settings)?;
    let listener = TcpListener::bind((settings.host.as_str(), settings.port))
        .await
        .map_err(|error| format!("cannot bind {}:{}: {error}", settings.host, settings.port))?;
    tracing::info!(service = %settings.service_name, port = settings.port, "api a ecoute");
    axum::serve(listener, router)
        .with_graceful_shutdown(stop_signal())
        .await
        .map_err(|error| format!("server stopped: {error}"))
}

async fn stop_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Log lines: readable in a terminal, structured for a collector everywhere else.
pub fn init_tracing(settings: &Settings) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,sqlx=warn".into());
    if settings.is_development() {
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    } else {
        let _ = tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .try_init();
    }
}
