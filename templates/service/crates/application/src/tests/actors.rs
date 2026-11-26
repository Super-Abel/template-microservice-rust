use crate::ports::Actor;

pub fn writer() -> Actor {
    Actor {
        sub: "user-1".into(),
        org: "org-1".into(),
        permissions: vec!["samples:read".into(), "samples:write".into()],
    }
}

pub fn reader() -> Actor {
    Actor {
        sub: "user-2".into(),
        org: "org-1".into(),
        permissions: vec!["samples:read".into()],
    }
}
