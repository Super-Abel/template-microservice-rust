use super::{reader, writer};
use crate::access::require;

#[test]
fn a_reader_may_not_write() {
    assert!(require(&reader(), "samples:read").is_ok());
    assert!(require(&writer(), "samples:write").is_ok());
    assert!(require(&reader(), "samples:write").is_err());
}

#[test]
fn an_unknown_permission_is_a_403() {
    let error = require(&writer(), "organizations:delete").unwrap_err();
    assert_eq!(error.status, 403);
    assert_eq!(error.code, "permission-denied");
}
