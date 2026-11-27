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

/// Frameworks that speak a wire to a client. A driving adapter may import one; the instant a rule
/// needs a `Router` or a `Schema`, it has left the use case it claims to call.
const TRANSPORTS: [&str; 2] = ["axum", "async-graphql"];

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
                // `axum.workspace = true` names the dependency `axum.workspace`. A crate name
                // never holds a dot, so the first segment is the dependency — and matching the
                // whole key is how a guard ends up asserting that no line reads `sqlx = …`.
                let name = key.trim().split('.').next().unwrap_or_default();
                if !name.is_empty() {
                    names.insert(name.to_owned());
                }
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
fn only_a_transport_crate_imports_a_transport() {
    for layer in ["domain", "application", "infrastructure"] {
        let deps = production_dependencies(layer);
        for transport in TRANSPORTS {
            assert!(
                !deps.contains(transport),
                "{layer} depends on {transport}: a rule is being written beside a wire protocol"
            );
        }
    }
}

#[test]
fn both_doors_are_mounted_by_the_same_crate() {
    // REST and GraphQL read one `contract.rs` and one `auth.rs`. Two crates is how a page window
    // and a token rule drift apart without anybody editing twice.
    let deps = production_dependencies("api");
    for transport in TRANSPORTS {
        assert!(deps.contains(transport), "api no longer serves {transport}");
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
