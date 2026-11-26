//! `config.yaml` is what the platform reads, `src/manifest.rs` what the code enforces.
//! Two sources for one fact always drift, so the build refuses the difference.

use std::fs;

use serde::Deserialize;
use svc_template::manifest::MANIFEST;

#[derive(Deserialize)]
struct Config {
    service: String,
    code: String,
    hard_deps: Vec<String>,
    soft_deps: Vec<String>,
}

fn config() -> Config {
    let path = format!("{}/config.yaml", env!("CARGO_MANIFEST_DIR"));
    let raw = fs::read_to_string(path).expect("config.yaml ships with the service");
    serde_yaml::from_str(&raw).expect("config.yaml parses")
}

#[test]
fn config_and_manifest_agree() {
    let config = config();
    assert_eq!(config.service, env!("CARGO_PKG_NAME"));
    assert_eq!(config.code, MANIFEST.code);
    let hard: Vec<&str> = config.hard_deps.iter().map(String::as_str).collect();
    let soft: Vec<&str> = config.soft_deps.iter().map(String::as_str).collect();
    assert_eq!(hard, MANIFEST.hard_deps.to_vec(), "hard_deps");
    assert_eq!(soft, MANIFEST.soft_deps.to_vec(), "soft_deps");
}

#[test]
fn a_dependency_is_never_both_hard_and_soft() {
    for hard in MANIFEST.hard_deps {
        assert!(
            !MANIFEST.soft_deps.contains(hard),
            "{hard} is declared twice"
        );
    }
    assert!(!MANIFEST.code.is_empty(), "every service has a code");
}
