//! Compiled packs: canonical JSON + SHA-256 hash + Ed25519 signature.
//!
//! A compiled pack file is canonical JSON:
//!
//! ```json
//! {"hash":"<64 hex>","key_id":"<16 hex>","pack":{...},"sig":"<128 hex>"}
//! ```
//!
//! - `hash` = SHA-256 over the canonical JSON bytes of `pack`.
//! - `sig` = Ed25519 signature over `SIGNING_CONTEXT || hash` (the 32 raw digest bytes
//!   with a fixed domain-separation prefix, so a signature made for a pack can never
//!   be replayed as a signature on anything else this key signs).
//! - `key_id` = first 8 bytes of SHA-256(public key), hex. It names the key so an
//!   error can say "signed by X, this build trusts Y". It is never used to look up or
//!   trust a key: the caller always supplies the trusted public key.
//!
//! Loading checks, in order: size, shape, key id, hash, signature, canonical form,
//! then the full engine validation. Ed25519 signing is deterministic, so building the
//! same source with the same key produces a byte-identical file.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tm_engine::canonical::value_to_canonical_bytes;
use tm_engine::{Pack, PackData};

use crate::LoadError;

/// Prefix on every signed message. Changing it invalidates every signature.
pub const SIGNING_CONTEXT: &[u8] = b"trailmedic-pack-v1:";
/// Largest compiled pack a loader will look at.
pub const MAX_PACK_BYTES: usize = 16 * 1024 * 1024;

/// Short identifier of a public key: hex of the first 8 bytes of SHA-256(key).
pub fn key_id(key: &VerifyingKey) -> String {
    let digest = Sha256::digest(key.as_bytes());
    hex::encode(digest.get(..8).unwrap_or_default())
}

/// Parse a 64-hex-character Ed25519 public key.
pub fn public_key_from_hex(s: &str) -> Result<VerifyingKey, LoadError> {
    let bytes = decode_fixed::<32>(s.trim())
        .ok_or(LoadError::BadKey("public key must be 64 hex characters"))?;
    VerifyingKey::from_bytes(&bytes)
        .map_err(|_| LoadError::BadKey("not a valid Ed25519 public key"))
}

/// Parse a 64-hex-character Ed25519 secret seed (the format `tm-pack keygen` writes).
pub fn signing_key_from_hex(s: &str) -> Result<SigningKey, LoadError> {
    let bytes = decode_fixed::<32>(s.trim())
        .ok_or(LoadError::BadKey("secret key must be 64 hex characters"))?;
    Ok(SigningKey::from_bytes(&bytes))
}

fn decode_fixed<const N: usize>(s: &str) -> Option<[u8; N]> {
    let v = hex::decode(s).ok()?;
    v.try_into().ok()
}

fn message(hash: &[u8; 32]) -> Vec<u8> {
    let mut m = SIGNING_CONTEXT.to_vec();
    m.extend_from_slice(hash);
    m
}

/// Compile and sign a validated pack. Returns the bytes of the compiled pack file.
pub fn sign(pack: &Pack, key: &SigningKey) -> Result<Vec<u8>, LoadError> {
    let hash_bytes =
        decode_fixed::<32>(pack.hash()).ok_or(LoadError::Malformed("pack hash".into()))?;
    let sig = key.sign(&message(&hash_bytes));
    let pack_value =
        serde_json::to_value(pack.data()).map_err(|e| LoadError::Malformed(e.to_string()))?;
    let mut env = Map::new();
    env.insert("hash".into(), Value::String(pack.hash().to_string()));
    env.insert("key_id".into(), Value::String(key_id(&key.verifying_key())));
    env.insert("pack".into(), pack_value);
    env.insert("sig".into(), Value::String(hex::encode(sig.to_bytes())));
    value_to_canonical_bytes(&Value::Object(env))
        .map_err(|e| LoadError::NotCanonical(e.to_string()))
}

struct Envelope {
    pack: Value,
    hash: [u8; 32],
    hash_hex: String,
    sig: String,
    key_id: String,
}

fn parse_envelope(bytes: &[u8]) -> Result<Envelope, LoadError> {
    if bytes.len() > MAX_PACK_BYTES {
        return Err(LoadError::TooLarge);
    }
    let v: Value =
        serde_json::from_slice(bytes).map_err(|e| LoadError::Malformed(e.to_string()))?;
    let Value::Object(mut m) = v else {
        return Err(LoadError::Malformed(
            "compiled pack must be a JSON object".into(),
        ));
    };
    let mut take_str = |k: &str| -> Result<String, LoadError> {
        match m.remove(k) {
            Some(Value::String(s)) => Ok(s),
            _ => Err(LoadError::Malformed(format!("missing or non-string `{k}`"))),
        }
    };
    let hash_hex = take_str("hash")?;
    let sig = take_str("sig")?;
    let key_id = take_str("key_id")?;
    let pack = m
        .remove("pack")
        .ok_or_else(|| LoadError::Malformed("missing `pack`".into()))?;
    if let Some(k) = m.keys().next() {
        return Err(LoadError::Malformed(format!("unexpected key `{k}`")));
    }
    let hash = decode_fixed::<32>(&hash_hex)
        .ok_or_else(|| LoadError::Malformed("`hash` must be 64 hex".into()))?;
    Ok(Envelope {
        pack,
        hash,
        hash_hex,
        sig,
        key_id,
    })
}

/// Recompute the hash of the shipped pack content and compare.
fn check_hash(env: &Envelope) -> Result<(), LoadError> {
    let bytes =
        value_to_canonical_bytes(&env.pack).map_err(|e| LoadError::NotCanonical(e.to_string()))?;
    let actual = Sha256::digest(&bytes);
    if actual.as_slice() != env.hash.as_slice() {
        return Err(LoadError::HashMismatch);
    }
    Ok(())
}

/// Deserialize and validate, and prove the content was in canonical form.
fn finish(env: Envelope) -> Result<Pack, LoadError> {
    let data: PackData =
        serde_json::from_value(env.pack).map_err(|e| LoadError::Malformed(e.to_string()))?;
    let pack = Pack::new(data).map_err(LoadError::Invalid)?;
    if pack.hash() != env.hash_hex {
        // The JSON carried something the canonical form omits (an explicit empty
        // list, an explicit `false`, ...). Two encodings of one pack must not exist.
        return Err(LoadError::NotCanonical(
            "pack JSON is not in canonical form".into(),
        ));
    }
    Ok(pack)
}

/// Load a compiled pack, trusting only `trusted`. This is the only way a shipped
/// build gets a [`Pack`] from bytes.
pub fn load(bytes: &[u8], trusted: &VerifyingKey) -> Result<Pack, LoadError> {
    let env = parse_envelope(bytes)?;
    let expected_id = key_id(trusted);
    if env.key_id != expected_id {
        return Err(LoadError::KeyMismatch {
            signed_by: env.key_id,
            trusted: expected_id,
        });
    }
    check_hash(&env)?;
    let sig_bytes = decode_fixed::<64>(&env.sig).ok_or(LoadError::BadSignature)?;
    let sig = Signature::from_bytes(&sig_bytes);
    trusted
        .verify_strict(&message(&env.hash), &sig)
        .map_err(|_| LoadError::BadSignature)?;
    finish(env)
}

/// Load a compiled pack without checking its signature (the hash is still checked).
/// Only exists with the `dev-unsigned` feature, which must never ship.
#[cfg(feature = "dev-unsigned")]
pub fn load_unsigned(bytes: &[u8]) -> Result<Pack, LoadError> {
    let env = parse_envelope(bytes)?;
    check_hash(&env)?;
    finish(env)
}

/// Wrap a validated pack in an envelope with no signature (`sig` and `key_id` empty).
/// Only exists with the `dev-unsigned` feature.
#[cfg(feature = "dev-unsigned")]
pub fn compile_unsigned(pack: &Pack) -> Result<Vec<u8>, LoadError> {
    let pack_value =
        serde_json::to_value(pack.data()).map_err(|e| LoadError::Malformed(e.to_string()))?;
    let mut env = Map::new();
    env.insert("hash".into(), Value::String(pack.hash().to_string()));
    env.insert("key_id".into(), Value::String(String::new()));
    env.insert("pack".into(), pack_value);
    env.insert("sig".into(), Value::String(String::new()));
    value_to_canonical_bytes(&Value::Object(env))
        .map_err(|e| LoadError::NotCanonical(e.to_string()))
}
