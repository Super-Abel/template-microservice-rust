//! Shared domain primitives. No web framework and no database live here.

use std::time::SystemTime;

use thiserror::Error;

/// Stable error a use case can return. Adapters map `status` to HTTP.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{detail}")]
pub struct DomainError {
    pub status: u16,
    pub code: &'static str,
    pub detail: &'static str,
}

pub fn name_required() -> DomainError {
    DomainError {
        status: 400,
        code: "name-required",
        detail: "Le nom est obligatoire.",
    }
}

pub fn invalid_transition() -> DomainError {
    DomainError {
        status: 409,
        code: "invalid-transition",
        detail: "Transition interdite.",
    }
}

pub fn version_conflict() -> DomainError {
    DomainError {
        status: 409,
        code: "version-conflict",
        detail: "La version a changé.",
    }
}

pub fn not_found() -> DomainError {
    DomainError {
        status: 404,
        code: "not-found",
        detail: "Ressource introuvable.",
    }
}

pub fn permission_denied() -> DomainError {
    DomainError {
        status: 403,
        code: "permission-denied",
        detail: "Permission insuffisante.",
    }
}

pub fn token_refused() -> DomainError {
    DomainError {
        status: 401,
        code: "token-refused",
        detail: "Jeton invalide ou expiré.",
    }
}

pub fn idempotency_key_reused() -> DomainError {
    DomainError {
        status: 409,
        code: "idempotency-key-reused",
        detail: "Cette clé d'idempotence a déjà servi pour un autre contenu.",
    }
}

pub fn idempotency_key_required() -> DomainError {
    DomainError {
        status: 400,
        code: "idempotency-key-required",
        detail: "L'en-tête Idempotency-Key est obligatoire.",
    }
}

pub fn token_expired() -> DomainError {
    DomainError {
        status: 401,
        code: "token-expired",
        detail: "Le jeton a expiré.",
    }
}

/// A dependency (database, broker) did not answer. 503, not 500: the request itself was
/// well-formed and may succeed unchanged once the dependency is back.
pub fn dependency_unavailable() -> DomainError {
    DomainError {
        status: 503,
        code: "dependency-unavailable",
        detail: "Dépendance indisponible, réessayez.",
    }
}

/// Stored data contradicts the domain: no aggregate can represent that row. A server
/// fault (500), not a dependency outage (503) and never the caller's fault.
pub fn row_unreadable() -> DomainError {
    DomainError {
        status: 500,
        code: "row-unreadable",
        detail: "Ligne illisible : son état est inconnu.",
    }
}

pub fn body_invalid() -> DomainError {
    DomainError {
        status: 400,
        code: "body-invalid",
        detail: "Corps de requete JSON invalide.",
    }
}

/// Refused while reading, not after: the cap exists so an oversized body is never buffered, and
/// a detail that quotes the limit would have to be built at the refusal site.
pub fn body_too_large() -> DomainError {
    DomainError {
        status: 413,
        code: "body-too-large",
        detail: "Corps de requete trop volumineux.",
    }
}

/// SHA-256 of the raw request body, hex. An idempotency comparison must be over the bytes
/// the client sent, not over a field the transport already normalised.
pub fn body_hash(raw: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update(raw);
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A page marker that was not signed with this service's secret.
pub fn cursor_invalid() -> DomainError {
    DomainError {
        status: 400,
        code: "cursor-invalid",
        detail: "Le curseur est invalide.",
    }
}

/// A conditional write without the version it was written against.
pub fn if_match_required() -> DomainError {
    DomainError {
        status: 428,
        code: "if-match-required",
        detail: "If-Match est obligatoire.",
    }
}

/// An `If-Match` header that carries no readable version.
pub fn if_match_invalid() -> DomainError {
    DomainError {
        status: 400,
        code: "if-match-invalid",
        detail: "If-Match est invalide.",
    }
}

/// A page size outside the window this API serves. Refused rather than clamped: a client
/// that asks for 5 000 rows has a bug, and answering 100 would hide it.
pub fn limit_invalid() -> DomainError {
    DomainError {
        status: 400,
        code: "limit-invalid",
        detail: "La taille de page doit etre entre 1 et 100.",
    }
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// RFC 3339 UTC instant, second resolution, always `Z`.
pub fn now_utc() -> String {
    unix_utc(SystemTime::now())
}

/// Unix seconds, the unit a token `exp` claim carries.
pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn unix_utc(moment: SystemTime) -> String {
    let seconds = moment
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        civil_date(days),
        time / 3_600,
        (time % 3_600) / 60,
        time % 60
    )
}

/// Days since the epoch to a proleptic Gregorian date, so no calendar crate is needed.
fn civil_date(days: i64) -> String {
    let shifted = days + 719_468;
    let era = if shifted < 0 {
        shifted - 146_096
    } else {
        shifted
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn the_epoch_is_the_first_of_january() {
        assert_eq!(unix_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn formats_a_known_instant() {
        let moment = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!(unix_utc(moment), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn a_leap_day_is_addressable() {
        let moment = UNIX_EPOCH + Duration::from_secs(1_709_164_800);
        assert_eq!(unix_utc(moment), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn now_is_utc_to_the_second() {
        let stamp = now_utc();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[10..11], "T");
    }

    #[test]
    fn hashes_a_body_with_the_published_vector() {
        assert_eq!(
            body_hash(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(body_hash(b"abc"), body_hash(b"abd"));
        // Layout belongs to the identity: two serialisations of the same object are two
        // requests, so the second answers 409 instead of replaying the first.
        assert_ne!(
            body_hash(br#"{"name":"a"}"#),
            body_hash(br#"{ "name" : "a" }"#)
        );
    }
}
