//! The seam is tested where it decides: which adapter, which boot, which refusal.

use infrastructure::settings::{Settings, TEMPLATE_CURSOR_SECRET};
use svc_template::composition;

fn settings() -> Settings {
    Settings {
        service_name: "svc-template".into(),
        app_env: "development".into(),
        database_url: "memory://template".into(),
        amqp_url: "amqp://app:change-me@localhost:5672/".into(),
        redis_url: "redis://localhost:6379/0".into(),
        jwt_audience: "api".into(),
        dev_jwt_secret: "unit-secret-unit-secret-unit-32b!".into(),
        cursor_secret: TEMPLATE_CURSOR_SECRET.into(),
        graphql_max_depth: 5,
        graphql_max_complexity: 200,
        services_actifs: vec!["api".into()],
        host: "127.0.0.1".into(),
        port: 8_080,
    }
}

#[test]
fn memory_boots_without_a_database() {
    let router = composition::build(&settings()).expect("the template runs on a laptop");
    drop(router);
}

#[test]
fn production_refuses_the_template_cursor_secret() {
    let mut settings = settings();
    settings.app_env = "production".into();
    settings.dev_jwt_secret.clear();
    let reason = composition::build(&settings).expect_err("boot must be refused");
    assert!(reason.contains("KIT_CURSOR_SECRET"), "{reason}");
}

#[test]
fn a_missing_hard_dependency_stops_the_boot() {
    let active = vec!["api".to_owned()];
    let reason = composition::assert_hard_dependencies(&["billing"], &active).unwrap_err();
    assert!(reason.contains("KIT_SERVICES_ACTIFS"), "{reason}");
    composition::assert_hard_dependencies(&["billing"], &["api".to_owned(), "billing".to_owned()])
        .unwrap();
}

#[tokio::test]
async fn migrate_refuses_a_memory_url_instead_of_creating_nothing() {
    let reason = composition::migrate(&settings()).await.unwrap_err();
    assert!(reason.contains("memory://"), "{reason}");
}

#[tokio::test]
async fn the_relay_refuses_a_memory_url_too() {
    let reason = match composition::outbox(&settings()) {
        Ok(_) => panic!("a memory url cannot feed a relay"),
        Err(reason) => reason,
    };
    assert!(reason.contains("memory://"), "{reason}");
}
