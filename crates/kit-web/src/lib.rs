use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Problem {
    #[serde(rename = "type")]
    pub type_urn: String,
    pub title: &'static str,
    pub status: u16,
    pub detail: String,
}

pub fn problem(status: u16, code: &str, detail: impl Into<String>) -> Problem {
    Problem {
        type_urn: format!("urn:kit:error:{code}"),
        title: if status == 404 { "Not Found" } else { "Error" },
        status,
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problem_uses_the_stable_urn() {
        assert_eq!(
            problem(404, "not-found", "absente").type_urn,
            "urn:kit:error:not-found"
        );
    }
}
