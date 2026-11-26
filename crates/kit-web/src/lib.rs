use base64ct::{Base64UrlUnpadded, Encoding};
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::Sha256;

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

/// Cursor frame: the value, a `|`, the lowercase hex HMAC-SHA256, base64url without padding.
const SEPARATOR: char = '|';

/// Sign a page marker. Same bytes as `kit_web.pagination.encode_cursor` in the Python
/// template, so the two skeletons hand a client cursors of one shape.
pub fn encode_cursor(secret: &str, value: &str) -> String {
    let raw = format!("{value}{SEPARATOR}{}", cursor_mac(secret, value));
    Base64UrlUnpadded::encode_string(raw.as_bytes())
}

/// The value behind a cursor, or `None` when it was not signed with this secret. A forged
/// page marker is a client asking for a row it was never shown.
pub fn decode_cursor(secret: &str, cursor: &str) -> Option<String> {
    let raw = String::from_utf8(Base64UrlUnpadded::decode_vec(cursor).ok()?).ok()?;
    let (value, received) = raw.rsplit_once(SEPARATOR)?;
    is_same_mac(received, &cursor_mac(secret, value)).then(|| value.to_owned())
}

fn cursor_mac(secret: &str, value: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts a key of any length");
    mac.update(value.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Both sides are 64 hex characters, so the length is public and only the bytes are secret.
fn is_same_mac(received: &str, expected: &str) -> bool {
    received.len() == expected.len()
        && received
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |seen, (a, b)| seen | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "cursor-secret-for-the-vector-32bytes!";

    #[test]
    fn a_cursor_survives_the_round_trip() {
        let cursor = encode_cursor(SECRET, "0194a4b0-0000-7000-8000-000000000001");
        assert_eq!(
            decode_cursor(SECRET, &cursor).as_deref(),
            Some("0194a4b0-0000-7000-8000-000000000001")
        );
    }

    #[test]
    fn a_cursor_matches_the_one_the_python_template_signs() {
        // Produced by kit_web.pagination.encode_cursor with the same secret and value.
        assert_eq!(
            encode_cursor(SECRET, "sample-7"),
            "c2FtcGxlLTd8NzBlNjE2YzMwMzZlM2QzZTE0NGVhMzJlNzY0MTM2MTEyMmZkOGQxZjYyNDczMmNjNjQ2Njk3Yjg2NTU2ZjgyYw"
        );
    }

    #[test]
    fn problem_uses_the_stable_urn() {
        assert_eq!(
            problem(404, "not-found", "absente").type_urn,
            "urn:kit:error:not-found"
        );
    }

    #[test]
    fn a_tampered_cursor_is_refused() {
        let mac = cursor_mac(SECRET, "sample-7");
        let forged = Base64UrlUnpadded::encode_string(format!("sample-8|{mac}").as_bytes());
        assert_eq!(decode_cursor(SECRET, &forged), None);
    }

    #[test]
    fn another_secret_does_not_open_the_page() {
        let cursor = encode_cursor(SECRET, "sample-7");
        assert_eq!(
            decode_cursor("another-cursor-secret-32-bytes!!", &cursor),
            None
        );
    }

    #[test]
    fn a_cursor_that_is_not_base64_is_refused() {
        assert_eq!(decode_cursor(SECRET, "not a cursor"), None);
        assert_eq!(decode_cursor(SECRET, ""), None);
    }
}
