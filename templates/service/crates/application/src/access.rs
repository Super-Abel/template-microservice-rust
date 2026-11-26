use kit_core::{permission_denied, DomainError};

use crate::ports::Actor;

/// The only place a use case asks what the caller may do. Permission names come from
/// `kit-authz`; an identifier owned by someone else never reaches a repository.
pub fn require(actor: &Actor, permission: &str) -> Result<(), DomainError> {
    if actor
        .permissions
        .iter()
        .any(|granted| granted == permission)
    {
        return Ok(());
    }
    Err(permission_denied())
}
