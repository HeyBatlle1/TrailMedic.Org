//! Access tokens: `v1.<payload>.<mac>`, both parts base64url.
//!
//! The payload is a tiny JSON object naming the account, the signed-in device
//! (auth session) and an expiry. The MAC is HMAC-SHA256 under a key derived from
//! the master key. Only this server issues and checks these tokens, so a
//! symmetric MAC is enough; nothing else needs to verify them.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;

pub const ACCESS_TTL_SECS: i64 = 15 * 60;
const PREFIX: &str = "v1.";
const MAX_TOKEN_LEN: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    /// Account id.
    pub sub: Uuid,
    /// Auth session (device) id; revoking it kills this token.
    pub sid: Uuid,
    pub iat: i64,
    pub exp: i64,
}

fn mac(key: &[u8; 32], signed: &[u8]) -> Hmac<Sha256> {
    let mut m =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("any key length works for HMAC");
    m.update(signed);
    m
}

pub fn issue(key: &[u8; 32], account: Uuid, auth_session: Uuid, now: i64) -> (String, i64) {
    let claims = Claims {
        sub: account,
        sid: auth_session,
        iat: now,
        exp: now + ACCESS_TTL_SECS,
    };
    let payload = B64.encode(serde_json::to_vec(&claims).expect("claims serialize"));
    let signed = format!("{PREFIX}{payload}");
    let tag = B64.encode(mac(key, signed.as_bytes()).finalize().into_bytes());
    (format!("{signed}.{tag}"), ACCESS_TTL_SECS)
}

/// Check the MAC (constant time) and expiry. Does not check revocation; the
/// caller does that against the database.
pub fn verify(key: &[u8; 32], token: &str, now: i64) -> Option<Claims> {
    if token.len() > MAX_TOKEN_LEN || !token.starts_with(PREFIX) {
        return None;
    }
    let (signed, tag_b64) = token.rsplit_once('.')?;
    let tag = B64.decode(tag_b64).ok()?;
    mac(key, signed.as_bytes()).verify_slice(&tag).ok()?;
    let payload = B64.decode(&signed[PREFIX.len()..]).ok()?;
    let claims: Claims = serde_json::from_slice(&payload).ok()?;
    (claims.exp > now).then_some(claims)
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: [u8; 32] = [9u8; 32];

    #[test]
    fn round_trip() {
        let (a, s) = (Uuid::new_v4(), Uuid::new_v4());
        let (tok, ttl) = issue(&K, a, s, 1_000);
        assert_eq!(ttl, ACCESS_TTL_SECS);
        let c = verify(&K, &tok, 1_001).unwrap();
        assert_eq!((c.sub, c.sid), (a, s));
    }

    #[test]
    fn expired_tampered_and_wrong_key_rejected() {
        let (tok, _) = issue(&K, Uuid::new_v4(), Uuid::new_v4(), 1_000);
        assert!(verify(&K, &tok, 1_000 + ACCESS_TTL_SECS).is_none());
        assert!(verify(&[8u8; 32], &tok, 1_001).is_none());

        // Swap in a payload for another account, keep the old MAC.
        let forged_claims = Claims {
            sub: Uuid::new_v4(),
            sid: Uuid::new_v4(),
            iat: 1_000,
            exp: 99_999,
        };
        let forged_payload = B64.encode(serde_json::to_vec(&forged_claims).unwrap());
        let tag = tok.rsplit_once('.').unwrap().1;
        assert!(verify(&K, &format!("v1.{forged_payload}.{tag}"), 1_001).is_none());

        assert!(verify(&K, "garbage", 1_001).is_none());
        assert!(verify(&K, "v1..", 1_001).is_none());
    }
}
