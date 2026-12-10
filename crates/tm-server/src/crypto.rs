//! Envelope encryption and small crypto helpers.
//!
//! Layout:
//! - `TM_MASTER_KEY` (32 bytes) never encrypts data directly. HKDF-SHA256 derives
//!   two independent keys from it: the key-encryption key (KEK) and the
//!   access-token signing key.
//! - Each account gets a random 32-byte data key (DEK). The DEK is stored only
//!   wrapped (AES-256-GCM under the KEK, bound to the account id).
//! - From the DEK, HKDF derives an encryption key (AES-256-GCM for fields) and a
//!   MAC key (HMAC-SHA256 used to detect "same upload again" without decrypting).
//! - Every sealed field is bound (AEAD associated data) to its table, account,
//!   row and field name, so ciphertext copied into another row or account fails
//!   to decrypt instead of silently showing someone else's data.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

const VERSION: u8 = 1;
const NONCE_LEN: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("decryption failed")]
    Decrypt,
    #[error("encryption failed")]
    Encrypt,
    #[error("unsupported ciphertext version")]
    Version,
    #[error("os random number generator failed")]
    Rng,
}

/// Fill `buf` from the operating system's CSPRNG.
pub fn random_bytes(buf: &mut [u8]) -> Result<(), CryptoError> {
    getrandom::fill(buf).map_err(|_| CryptoError::Rng)
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn hkdf32(ikm: &[u8], info: &[u8]) -> Zeroizing<[u8; 32]> {
    let hk = Hkdf::<Sha256>::new(Some(b"trailmedic/tm-server"), ikm);
    let mut out = Zeroizing::new([0u8; 32]);
    hk.expand(info, out.as_mut())
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// AES-256-GCM seal: output is `version || nonce || ciphertext+tag`.
fn seal_raw(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::Encrypt)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    random_bytes(&mut nonce_bytes)?;
    let nonce = Nonce::from(nonce_bytes);
    let ct = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::Encrypt)?;
    let mut out = Vec::with_capacity(1 + NONCE_LEN + ct.len());
    out.push(VERSION);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn open_raw(key: &[u8; 32], aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if sealed.len() < 1 + NONCE_LEN + 16 {
        return Err(CryptoError::Decrypt);
    }
    if sealed[0] != VERSION {
        return Err(CryptoError::Version);
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::Decrypt)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&sealed[1..1 + NONCE_LEN]);
    let nonce = Nonce::from(nonce_bytes);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &sealed[1 + NONCE_LEN..],
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CryptoError::Decrypt)
}

/// Server-wide keys, derived once from the master key at startup.
pub struct Keys {
    kek: Zeroizing<[u8; 32]>,
    token_key: Zeroizing<[u8; 32]>,
}

impl Keys {
    pub fn from_master(master: &[u8; 32]) -> Self {
        Keys {
            kek: hkdf32(master, b"kek v1"),
            token_key: hkdf32(master, b"access-token hmac v1"),
        }
    }

    /// Key used to sign and verify access tokens.
    pub fn token_key(&self) -> &[u8; 32] {
        &self.token_key
    }

    fn dek_aad(account: Uuid) -> Vec<u8> {
        let mut aad = b"tm/dek/v1|".to_vec();
        aad.extend_from_slice(account.as_bytes());
        aad
    }

    /// Make a fresh data key for a new account. Returns the usable key and the
    /// wrapped form to store in `accounts.wrapped_dek`.
    pub fn new_data_key(&self, account: Uuid) -> Result<(DataKey, Vec<u8>), CryptoError> {
        let mut dek = Zeroizing::new([0u8; 32]);
        random_bytes(dek.as_mut())?;
        let wrapped = seal_raw(&self.kek, &Self::dek_aad(account), dek.as_ref())?;
        Ok((DataKey::from_dek(account, &dek), wrapped))
    }

    /// Unwrap an account's stored data key.
    pub fn unwrap_data_key(&self, account: Uuid, wrapped: &[u8]) -> Result<DataKey, CryptoError> {
        let raw = open_raw(&self.kek, &Self::dek_aad(account), wrapped)?;
        if raw.len() != 32 {
            return Err(CryptoError::Decrypt);
        }
        let mut dek = Zeroizing::new([0u8; 32]);
        dek.copy_from_slice(&raw);
        Ok(DataKey::from_dek(account, &dek))
    }
}

/// Where a sealed value lives. Bound into the ciphertext as associated data.
#[derive(Clone, Copy)]
pub struct FieldRef<'a> {
    pub table: &'a str,
    pub row: Uuid,
    pub field: &'a str,
}

/// An account's unwrapped data key (sub-keys only; the DEK itself is dropped).
pub struct DataKey {
    account: Uuid,
    enc: Zeroizing<[u8; 32]>,
    mac: Zeroizing<[u8; 32]>,
}

impl DataKey {
    fn from_dek(account: Uuid, dek: &[u8; 32]) -> Self {
        DataKey {
            account,
            enc: hkdf32(dek, b"field-enc v1"),
            mac: hkdf32(dek, b"body-mac v1"),
        }
    }

    fn aad(&self, at: FieldRef<'_>) -> Vec<u8> {
        format!(
            "tm/field/v1|{}|{}|{}|{}",
            at.table, self.account, at.row, at.field
        )
        .into_bytes()
    }

    pub fn seal(&self, at: FieldRef<'_>, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        seal_raw(&self.enc, &self.aad(at), plaintext)
    }

    pub fn open(&self, at: FieldRef<'_>, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        open_raw(&self.enc, &self.aad(at), sealed)
    }

    /// Keyed fingerprint of an upload body. Lets the server tell an identical
    /// retry from a conflicting write without storing a plain hash of medical
    /// data (a plain hash could be checked against guesses).
    pub fn body_mac(&self, table: &str, row: Uuid, body: &[u8]) -> Vec<u8> {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(self.mac.as_ref())
            .expect("any key length works for HMAC");
        m.update(table.as_bytes());
        m.update(b"|");
        m.update(row.as_bytes());
        m.update(b"|");
        m.update(body);
        m.finalize().into_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        let mut master = [0u8; 32];
        random_bytes(&mut master).unwrap();
        Keys::from_master(&master)
    }

    #[test]
    fn data_key_round_trip_and_field_binding() {
        let k = keys();
        let acct = Uuid::new_v4();
        let (dk, wrapped) = k.new_data_key(acct).unwrap();
        let row = Uuid::new_v4();
        let at = FieldRef {
            table: "sync_sessions",
            row,
            field: "event_log",
        };
        let sealed = dk.seal(at, b"patient answered yes").unwrap();
        assert!(!sealed.windows(7).any(|w| w == b"patient"));

        let dk2 = k.unwrap_data_key(acct, &wrapped).unwrap();
        assert_eq!(&**dk2.open(at, &sealed).unwrap(), b"patient answered yes");

        // Moved to another row / field / account: refuses to decrypt.
        let other_row = FieldRef {
            row: Uuid::new_v4(),
            ..at
        };
        assert!(dk2.open(other_row, &sealed).is_err());
        let other_field = FieldRef {
            field: "client_view",
            ..at
        };
        assert!(dk2.open(other_field, &sealed).is_err());
        let (other_acct_key, _) = k.new_data_key(Uuid::new_v4()).unwrap();
        assert!(other_acct_key.open(at, &sealed).is_err());
    }

    #[test]
    fn wrapped_key_is_bound_to_account_and_master() {
        let k = keys();
        let acct = Uuid::new_v4();
        let (_, wrapped) = k.new_data_key(acct).unwrap();
        assert!(k.unwrap_data_key(Uuid::new_v4(), &wrapped).is_err());
        assert!(keys().unwrap_data_key(acct, &wrapped).is_err());
    }

    #[test]
    fn tamper_is_detected() {
        let k = keys();
        let acct = Uuid::new_v4();
        let (dk, _) = k.new_data_key(acct).unwrap();
        let at = FieldRef {
            table: "t",
            row: acct,
            field: "f",
        };
        let mut sealed = dk.seal(at, b"x").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(dk.open(at, &sealed).is_err());
        assert!(dk.open(at, &[1, 2, 3]).is_err());
    }

    #[test]
    fn nonces_differ_between_seals() {
        let k = keys();
        let (dk, _) = k.new_data_key(Uuid::new_v4()).unwrap();
        let at = FieldRef {
            table: "t",
            row: Uuid::nil(),
            field: "f",
        };
        assert_ne!(dk.seal(at, b"same").unwrap(), dk.seal(at, b"same").unwrap());
    }

    #[test]
    fn body_mac_is_keyed_per_account() {
        let k = keys();
        let row = Uuid::new_v4();
        let (a, _) = k.new_data_key(Uuid::new_v4()).unwrap();
        let (b, _) = k.new_data_key(Uuid::new_v4()).unwrap();
        assert_eq!(a.body_mac("t", row, b"x"), a.body_mac("t", row, b"x"));
        assert_ne!(a.body_mac("t", row, b"x"), a.body_mac("t", row, b"y"));
        assert_ne!(a.body_mac("t", row, b"x"), b.body_mac("t", row, b"x"));
    }
}
