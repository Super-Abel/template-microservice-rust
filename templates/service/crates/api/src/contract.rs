//! The window both doors serve. One page policy, because a client that walks a REST collection
//! and then hands the same marker to a GraphQL page must not be told it is forged.

use kit_core::{cursor_invalid, limit_invalid, DomainError};

pub const DEFAULT_LIMIT: i64 = 20;
pub const MAX_LIMIT: i64 = 100;

/// Refused outside `1..=MAX_LIMIT`, never clamped: a caller asking for 5 000 rows has a bug and a
/// full answer would hide it.
pub fn page_limit(limit: i64) -> Result<i64, DomainError> {
    if (1..=MAX_LIMIT).contains(&limit) {
        return Ok(limit);
    }
    Err(limit_invalid())
}

/// The row a marker points at, if this service signed it.
pub fn cursor_after(cursor: Option<&str>, secret: &str) -> Result<Option<String>, DomainError> {
    match cursor {
        Some(cursor) => kit_web::decode_cursor(secret, cursor)
            .ok_or_else(cursor_invalid)
            .map(Some),
        None => Ok(None),
    }
}
