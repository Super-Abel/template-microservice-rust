//! Environment reading. Every variable carries the `KIT_` prefix; only the runtime gate
//! decides whether a value may boot a process.

use std::env;

/// Refused outside development: it is the value this repository ships with.
pub const TEMPLATE_CURSOR_SECRET: &str = "template-cursor-secret-32-bytes!";
pub const MIN_SECRET_BYTES: usize = 32;
const ENVS: [&str; 3] = ["development", "staging", "production"];

#[derive(Clone, Debug)]
pub struct Settings {
    pub service_name: String,
    pub app_env: String,
    pub database_url: String,
    pub amqp_url: String,
    pub redis_url: String,
    pub jwt_audience: String,
    /// Development only. Staging and production verify against the issuer's keys.
    pub dev_jwt_secret: String,
    pub cursor_secret: String,
    /// Query-shape bounds a document cannot move. Depth counts nested fields, so the deepest page
    /// this API serves — `samples { items { id } }` — is 3, and 5 leaves a screen two joins wide
    /// while a walk still runs into it.
    pub graphql_max_depth: usize,
    /// async-graphql ships no alias limiter, so complexity is what an aliased fan-out runs into: a
    /// field costs 1 plus the fields it selects, so one read of a page is 3 and the same page
    /// aliased six times is 8. What it does not charge is the rows a page returns — `MAX_LIMIT`
    /// bounds those. 200 is slack for this schema and becomes the real bound once a service has
    /// relations to walk.
    pub graphql_max_complexity: usize,
    /// Frozen at boot: a hard dependency missing from this list stops the process.
    pub services_actifs: Vec<String>,
    pub host: String,
    pub port: u16,
}

impl Settings {
    pub fn from_env() -> Self {
        Self {
            service_name: string("KIT_SERVICE_NAME", "svc-template"),
            app_env: string("KIT_APP_ENV", "development"),
            database_url: string("KIT_DATABASE_URL", "memory://template"),
            amqp_url: string("KIT_AMQP_URL", "amqp://app:change-me@localhost:5672/%2f"),
            redis_url: string("KIT_REDIS_URL", "redis://localhost:6379/0"),
            jwt_audience: string("KIT_JWT_AUDIENCE", "api"),
            dev_jwt_secret: string("KIT_DEV_JWT_SECRET", ""),
            cursor_secret: string("KIT_CURSOR_SECRET", TEMPLATE_CURSOR_SECRET),
            graphql_max_depth: number("KIT_GRAPHQL_MAX_DEPTH", 5),
            graphql_max_complexity: number("KIT_GRAPHQL_MAX_COMPLEXITY", 200),
            services_actifs: active_services(&string("KIT_SERVICES_ACTIFS", "api")),
            host: string("KIT_HOST", "127.0.0.1"),
            port: string("KIT_PORT", "8080").parse().unwrap_or(8_080),
        }
    }

    pub fn is_development(&self) -> bool {
        self.app_env == "development"
    }

    /// The seam between the two adapters: a `memory://` URL keeps the template runnable on
    /// a laptop with no database in sight.
    pub fn is_memory(&self) -> bool {
        self.database_url.starts_with("memory:")
    }

    pub fn validates_runtime(&self) -> Result<(), String> {
        assert_runtime(&self.app_env, &self.dev_jwt_secret, &self.cursor_secret)
    }
}

/// The boot gate. A `Result`, never a panic, so a compose healthcheck can read the reason.
pub fn assert_runtime(
    app_env: &str,
    dev_jwt_secret: &str,
    cursor_secret: &str,
) -> Result<(), String> {
    if !ENVS.contains(&app_env) {
        return Err(format!(
            "KIT_APP_ENV must be one of {ENVS:?}, got {app_env:?}"
        ));
    }
    let development = app_env == "development";
    if !development && !dev_jwt_secret.is_empty() {
        return Err("KIT_DEV_JWT_SECRET is a development-only secret".to_owned());
    }
    if !dev_jwt_secret.is_empty() && dev_jwt_secret.len() < MIN_SECRET_BYTES {
        return Err("KIT_DEV_JWT_SECRET needs at least 32 bytes".to_owned());
    }
    if cursor_secret.len() < MIN_SECRET_BYTES {
        return Err("KIT_CURSOR_SECRET needs at least 32 bytes".to_owned());
    }
    if !development && cursor_secret == TEMPLATE_CURSOR_SECRET {
        return Err("KIT_CURSOR_SECRET still holds the template value".to_owned());
    }
    Ok(())
}

fn string(key: &str, default: &str) -> String {
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => default.to_owned(),
    }
}

/// A number the same way `KIT_PORT` is read: blank or unreadable falls back to the shipped value,
/// so a typo in a compose file cannot take the service down.
fn number(key: &str, default: usize) -> usize {
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => value.trim().parse().unwrap_or(default),
        _ => default,
    }
}

/// `KIT_SERVICES_ACTIFS` is a comma-separated list; blank items are dropped so a trailing
/// comma in a compose file does not look like a dependency.
pub fn active_services(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}
