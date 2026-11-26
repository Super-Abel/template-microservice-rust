use crate::settings::{assert_runtime, TEMPLATE_CURSOR_SECRET};

const DEV_SECRET: &str = "development-secret-32-bytes-long!!";

#[test]
fn development_boots_with_a_long_dev_secret() {
    assert_runtime("development", DEV_SECRET, TEMPLATE_CURSOR_SECRET).unwrap();
}

#[test]
fn an_unknown_environment_is_refused() {
    let reason = assert_runtime("prod", "", "x".repeat(32).as_str()).unwrap_err();
    assert!(reason.contains("KIT_APP_ENV"), "{reason}");
}

#[test]
fn a_dev_secret_outside_development_is_refused() {
    let reason = assert_runtime("staging", DEV_SECRET, "x".repeat(32).as_str()).unwrap_err();
    assert!(reason.contains("KIT_DEV_JWT_SECRET"), "{reason}");
}

#[test]
fn a_short_secret_is_refused() {
    let reason = assert_runtime("development", "too-short", "x".repeat(32).as_str()).unwrap_err();
    assert!(reason.contains("at least 32"), "{reason}");
    let reason = assert_runtime("development", DEV_SECRET, "short").unwrap_err();
    assert!(reason.contains("KIT_CURSOR_SECRET"), "{reason}");
}

#[test]
fn the_template_cursor_secret_only_boots_development() {
    assert_runtime("production", "", TEMPLATE_CURSOR_SECRET).unwrap_err();
    assert_runtime("production", "", &"x".repeat(32)).unwrap();
}
