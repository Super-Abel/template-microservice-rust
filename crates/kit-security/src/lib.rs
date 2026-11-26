//! User tokens. No other crate verifies a signature.

use base64ct::{Base64UrlUnpadded, Encoding};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SecurityError {
    #[error("token refused")]
    Refused,
    #[error("token expired")]
    Expired,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    pub sub: String,
    pub org: String,
    pub aud: String,
    pub permissions: Vec<String>,
    /// Expiry as Unix seconds. A token without one is refused: `verify` needs `now`.
    pub exp: i64,
}

pub fn sign(secret: &[u8], claims: &Claims) -> Result<String, SecurityError> {
    let header = b64(br#"{"alg":"HS256","typ":"JWT"}"#)?;
    let body = b64(&serde_json::to_vec(claims).map_err(|_| SecurityError::Refused)?)?;
    let signing_input = format!("{header}.{body}");
    let signature = mac(secret, signing_input.as_bytes())?;
    Ok(format!("{signing_input}.{signature}"))
}

pub fn verify(
    secret: &[u8],
    token: &str,
    audience: &str,
    now: i64,
) -> Result<Claims, SecurityError> {
    let mut parts = token.split('.');
    let (header, body, signature) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(header), Some(body), Some(signature), None) => (header, body, signature),
        _ => return Err(SecurityError::Refused),
    };
    let expected = mac(secret, format!("{header}.{body}").as_bytes())?;
    if expected != signature {
        return Err(SecurityError::Refused);
    }
    let bytes = Base64UrlUnpadded::decode_vec(body).map_err(|_| SecurityError::Refused)?;
    let claims: Claims = serde_json::from_slice(&bytes).map_err(|_| SecurityError::Refused)?;
    if claims.aud != audience {
        return Err(SecurityError::Refused);
    }
    if claims.exp <= now {
        return Err(SecurityError::Expired);
    }
    Ok(claims)
}

fn b64(bytes: &[u8]) -> Result<String, SecurityError> {
    Ok(Base64UrlUnpadded::encode_string(bytes))
}

fn mac(secret: &[u8], input: &[u8]) -> Result<String, SecurityError> {
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| SecurityError::Refused)?;
    mac.update(input);
    Ok(Base64UrlUnpadded::encode_string(
        &mac.finalize().into_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"secret-secret-secret-secret-32b!";

    fn claims(exp: i64) -> Claims {
        Claims {
            sub: "user".into(),
            org: "org-1".into(),
            aud: "api".into(),
            permissions: vec!["samples:write".into()],
            exp,
        }
    }

    #[test]
    fn round_trip_checks_the_audience() {
        let token = sign(SECRET, &claims(100)).unwrap();
        let verified = verify(SECRET, &token, "api", 50).unwrap();
        assert_eq!(verified.sub, "user");
        assert_eq!(verified.org, "org-1");
        assert_eq!(
            verify(SECRET, &token, "other", 50),
            Err(SecurityError::Refused)
        );
    }

    #[test]
    fn an_expired_token_is_refused() {
        let token = sign(SECRET, &claims(100)).unwrap();
        assert_eq!(
            verify(SECRET, &token, "api", 100),
            Err(SecurityError::Expired)
        );
    }

    #[test]
    fn another_secret_does_not_verify() {
        let token = sign(SECRET, &claims(100)).unwrap();
        assert_eq!(
            verify(b"other-secret-other-secret-other-32!", &token, "api", 50),
            Err(SecurityError::Refused)
        );
    }
}
