//! tm-packs: the TrailMedic pack format.
//!
//! - [`source`]: read `packs/` TOML into the engine's wire data and validate it.
//! - [`signing`]: compile to canonical JSON, hash, sign, verify, load.
//! - `tm-pack` (binary, feature `cli`): `build`, `verify`, `keygen`, `lint`.
//!
//! See README.md in this crate for how each piece works and why.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod signing;
#[cfg(feature = "source")]
pub mod source;

pub use signing::{
    MAX_PACK_BYTES, SIGNING_CONTEXT, key_id, load, public_key_from_hex, sign, signing_key_from_hex,
};
#[cfg(feature = "dev-unsigned")]
pub use signing::{compile_unsigned, load_unsigned};
#[cfg(feature = "source")]
pub use source::{assemble, build_dir, load_dir, parse_facts, parse_protocol, parse_sources};

pub use ed25519_dalek::{SigningKey, VerifyingKey};
pub use tm_engine::ValidationErrors;

/// Problems reading pack source.
#[cfg(feature = "source")]
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("{path}: {message}")]
    Io { path: String, message: String },
    #[error("{file}: TOML syntax: {message}")]
    Toml { file: String, message: String },
    #[error("{file}: {message}")]
    Shape { file: String, message: String },
    #[error("{file}: file name must match the protocol id `{id}` (expected protocols/{id}.toml)")]
    FileName { file: String, id: String },
    #[error("{0}")]
    Invalid(ValidationErrors),
}

#[cfg(feature = "source")]
impl PackError {
    fn in_file(self, name: &str) -> PackError {
        match self {
            PackError::Toml { message, .. } => PackError::Toml {
                file: name.to_string(),
                message,
            },
            PackError::Shape { message, .. } => PackError::Shape {
                file: name.to_string(),
                message,
            },
            other => other,
        }
    }
}

/// Problems loading or signing a compiled pack.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("compiled pack is larger than {} bytes", MAX_PACK_BYTES)]
    TooLarge,
    #[error("compiled pack is malformed: {0}")]
    Malformed(String),
    #[error("pack was signed by key {signed_by}, but this build trusts key {trusted}")]
    KeyMismatch { signed_by: String, trusted: String },
    #[error("pack content does not match its hash (the file was altered)")]
    HashMismatch,
    #[error("pack signature is missing or invalid")]
    BadSignature,
    #[error("pack is not canonical: {0}")]
    NotCanonical(String),
    #[error("bad key: {0}")]
    BadKey(&'static str),
    #[error("{0}")]
    Invalid(ValidationErrors),
}

impl LoadError {
    /// Stable machine-readable code (used by the WASM error JSON).
    pub fn code(&self) -> &'static str {
        match self {
            LoadError::TooLarge => "pack_too_large",
            LoadError::Malformed(_) => "pack_malformed",
            LoadError::KeyMismatch { .. } => "pack_key_mismatch",
            LoadError::HashMismatch => "pack_hash_mismatch",
            LoadError::BadSignature => "pack_bad_signature",
            LoadError::NotCanonical(_) => "pack_not_canonical",
            LoadError::BadKey(_) => "bad_key",
            LoadError::Invalid(_) => "pack_invalid",
        }
    }
}

/// Generate a new signing key from the operating system's random source.
#[cfg(feature = "cli")]
pub fn generate_key() -> Result<SigningKey, String> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    Ok(SigningKey::from_bytes(&seed))
}
