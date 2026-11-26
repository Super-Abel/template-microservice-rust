//! The hexagonal direction is a build constraint, not a comment. Cargo refuses an
//! `use infrastructure::…` in the api crate; this guard refuses the Cargo.toml edit
//! that would grant it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const LAYERS: [&str; 4] = ["domain", "application", "infrastructure", "api"];

/// Frameworks a pure domain must never import.
const FORBIDDEN_IN_DOMAIN: [&str; 4] = ["axum", "serde", "sqlx", "tokio"];

/// Drivers. Layer names are checked by `every_layer_only_depend_on_layers_inward`, but
/// `sqlx` in the api crate would be invisible to it: a driver is not a layer.
const DRIVERS: [&str; 4] = ["sqlx", "lapin", "redis", "object_store"];

fn production_dependencies(crate_dir: &str) -> BTreeSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates")
        .join(crate_dir)
        .join("Cargo.toml");
    let text = fs::read_to_string(path).expect("crate manifest");
    let mut inside = false;
    let mut names = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[dependencies]";
            continue;
        }
        if inside {
            if let Some((key, _)) = line.split_once('=') {
                names.insert(key.trim().to_owned());
            }
        }
    }
    names
}

fn siblings(crate_dir: &str) -> BTreeSet<String> {
    production_dependencies(crate_dir)
        .into_iter()
        .filter(|name| LAYERS.contains(&name.as_str()))
        .collect()
}

#[test]
fn domain_imports_no_layer_and_no_framework() {
    let deps = production_dependencies("domain");
    assert_eq!(siblings("domain"), BTreeSet::new());
    for forbidden in FORBIDDEN_IN_DOMAIN {
        assert!(!deps.contains(forbidden), "domain depends on {forbidden}");
    }
}

#[test]
fn only_the_adapter_crate_imports_a_driver() {
    for layer in ["domain", "application", "api"] {
        let deps = production_dependencies(layer);
        for driver in DRIVERS {
            assert!(!deps.contains(driver), "{layer} depends on {driver}");
        }
    }
}

#[test]
fn every_layer_only_depend_on_layers_inward() {
    let allowed: [(&str, &[&str]); 4] = [
        ("domain", &[]),
        ("application", &["domain"]),
        ("infrastructure", &["application", "domain"]),
        ("api", &["application", "domain"]),
    ];
    for (crate_dir, permitted) in allowed {
        let expected = permitted
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<BTreeSet<String>>();
        assert_eq!(siblings(crate_dir), expected, "{crate_dir} layer graph");
    }
}
