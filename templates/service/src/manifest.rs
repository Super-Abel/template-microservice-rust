//! What this service is and what it refuses to boot without.

/// `hard_deps` stop the process when they are missing; `soft_deps` only show up on
/// `/health/ports`. `config.yaml` states the same facts for the platform (CI, dashboards)
/// and `tests/manifest.rs` refuses any drift between the two.
#[derive(Clone, Debug)]
pub struct ServiceManifest {
    pub code: &'static str,
    pub hard_deps: &'static [&'static str],
    pub soft_deps: &'static [&'static str],
}

impl ServiceManifest {
    pub fn declared_deps(&self) -> Vec<&'static str> {
        self.hard_deps
            .iter()
            .chain(self.soft_deps)
            .copied()
            .collect()
    }
}

pub static MANIFEST: ServiceManifest = ServiceManifest {
    code: "template",
    hard_deps: &[],
    soft_deps: &[],
};
