//! Example permission catalog. Replace the members with the actions of the new project.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    SamplesRead,
    SamplesWrite,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SamplesRead => "samples:read",
            Self::SamplesWrite => "samples:write",
        }
    }
}

pub fn grants(role: &str) -> &'static [Permission] {
    match role {
        "member" => &[Permission::SamplesRead],
        "admin" => &[Permission::SamplesRead, Permission::SamplesWrite],
        _ => &[],
    }
}

pub fn allows(permissions: &[String], required: Permission) -> bool {
    permissions
        .iter()
        .any(|permission| permission == required.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_can_write_and_a_member_cannot() {
        let admin: Vec<String> = grants("admin")
            .iter()
            .map(|item| item.as_str().to_owned())
            .collect();
        let member: Vec<String> = grants("member")
            .iter()
            .map(|item| item.as_str().to_owned())
            .collect();
        assert!(allows(&admin, Permission::SamplesWrite));
        assert!(!allows(&member, Permission::SamplesWrite));
    }
}
