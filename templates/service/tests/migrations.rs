//! `kit-db` owns `inbox`, `idempotency_key` and `outbox`. A service that recreates one
//! ends up with a table whose shape quietly differs from what the platform adapters read.

use std::fs;
use std::path::Path;

const PLATFORM_TABLES: [&str; 3] = ["inbox", "idempotency_key", "outbox"];

fn created_tables(sql: &str) -> Vec<String> {
    sql.lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = line
                .strip_prefix("CREATE TABLE IF NOT EXISTS")
                .or_else(|| line.strip_prefix("CREATE TABLE"))?;
            rest.split_whitespace().next().map(str::to_owned)
        })
        .collect()
}

fn service_sql() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut sql = String::new();
    for entry in fs::read_dir(dir).expect("migrations directory") {
        let path = entry.expect("migration entry").path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("sql") {
            sql.push_str(&fs::read_to_string(path).expect("migration file"));
        }
    }
    sql
}

#[test]
fn a_service_migration_never_redefines_a_platform_table() {
    let offending: Vec<String> = created_tables(&service_sql())
        .into_iter()
        .filter(|table| PLATFORM_TABLES.contains(&table.as_str()))
        .collect();
    assert!(
        offending.is_empty(),
        "platform tables redefined by the service: {offending:?}"
    );
}

#[test]
fn the_platform_ddl_is_rerunnable() {
    // `svc-template migrate` can be called twice on the same database: an operator will.
    for table in created_tables(kit_db::MIGRATION_0001) {
        assert!(
            PLATFORM_TABLES.contains(&table.as_str()),
            "unexpected {table}"
        );
    }
    for line in kit_db::MIGRATION_0001.lines() {
        if line.trim_start().starts_with("CREATE TABLE") {
            assert!(line.contains("IF NOT EXISTS"), "not rerunnable: {line}");
        }
    }
    assert!(
        !created_tables(&service_sql()).is_empty(),
        "the service must create its tables"
    );
}
