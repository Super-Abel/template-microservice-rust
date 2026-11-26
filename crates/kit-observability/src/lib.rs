use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Health {
    pub status: &'static str,
}

pub fn ready(checks: &[bool]) -> Health {
    Health {
        status: if checks.iter().all(|ok| *ok) {
            "ok"
        } else {
            "unavailable"
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failed_check_is_unavailable() {
        assert_eq!(ready(&[true, false]).status, "unavailable");
    }
}
