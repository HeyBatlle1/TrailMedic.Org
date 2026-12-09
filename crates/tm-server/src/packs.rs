//! Protocol-pack distribution.
//!
//! The server only hands out packs that the pack build already compiled and
//! signed. It does not build, edit or interpret them. Layout of `TM_PACKS_DIR`:
//!
//! ```text
//! TM_PACKS_DIR/
//!   latest.json        {"hash": "<64 hex>", "version": <any JSON, optional>}
//!   <64 hex>.json      compiled pack: {"pack": {...}, "hash": "<hex>", "sig": "<hex>", "key_id": "<hex>"}
//! ```
//!
//! Before a pack is served (or handed to the replayer) the server recomputes
//! SHA-256 over the canonical JSON of `pack` and requires it to equal both the
//! file name and the embedded `hash`. The Ed25519 signature is verified by the
//! engine on the phone, which is the party that must not trust the network.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};

const MAX_PACK_BYTES: u64 = 16 * 1024 * 1024;
const CACHE_CAP: usize = 32;

/// A compiled pack whose hash has been checked.
pub struct VerifiedPack {
    pub hash: String,
    pub key_id: Option<String>,
    /// The exact bytes on disk, served unchanged.
    pub bytes: Bytes,
    /// Parsed form, handed to the replayer.
    pub json: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("pack not found")]
    NotFound,
    #[error("pack file failed verification: {0}")]
    Invalid(&'static str),
    #[error("pack io error")]
    Io(#[from] std::io::Error),
}

pub fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Verify a compiled pack's bytes against the hash it is filed under.
pub fn verify(expected_hash: &str, bytes: &[u8]) -> Result<(Value, Option<String>), PackError> {
    let doc: Value = serde_json::from_slice(bytes).map_err(|_| PackError::Invalid("not JSON"))?;
    let pack = doc
        .get("pack")
        .ok_or(PackError::Invalid("missing `pack`"))?;
    let embedded = doc
        .get("hash")
        .and_then(Value::as_str)
        .ok_or(PackError::Invalid("missing `hash`"))?;
    if doc.get("sig").and_then(Value::as_str).is_none() {
        return Err(PackError::Invalid("missing `sig`"));
    }
    // The engine's own canonicalizer, so the server can never disagree with the
    // pack build or the phone about what a pack hashes to.
    let canon = tm_engine::canonical::value_to_canonical_bytes(pack)
        .map_err(|_| PackError::Invalid("not canonical"))?;
    let computed = hex::encode(crate::crypto::sha256(&canon));
    if computed != expected_hash || embedded != expected_hash {
        return Err(PackError::Invalid("hash mismatch"));
    }
    let key_id = doc.get("key_id").and_then(Value::as_str).map(str::to_owned);
    Ok((doc, key_id))
}

pub struct PackStore {
    dir: PathBuf,
    cache: RwLock<HashMap<String, Arc<VerifiedPack>>>,
}

impl PackStore {
    pub fn new(dir: PathBuf) -> Self {
        PackStore {
            dir,
            cache: RwLock::new(HashMap::new()),
        }
    }

    /// Load and verify a pack by hash. Packs are content-addressed, so a
    /// verified pack can be cached forever under its hash.
    pub async fn get(&self, hash: &str) -> Result<Arc<VerifiedPack>, PackError> {
        if !is_hex64(hash) {
            return Err(PackError::NotFound);
        }
        if let Some(p) = self.cache.read().expect("pack cache lock").get(hash) {
            return Ok(p.clone());
        }
        let path = self.dir.join(format!("{hash}.json"));
        let meta = match tokio::fs::metadata(&path).await {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(PackError::NotFound),
            Err(e) => return Err(e.into()),
        };
        if !meta.is_file() || meta.len() > MAX_PACK_BYTES {
            return Err(PackError::Invalid("not a regular file or too large"));
        }
        let raw = tokio::fs::read(&path).await?;
        let (json, key_id) = verify(hash, &raw)?;
        let pack = Arc::new(VerifiedPack {
            hash: hash.to_owned(),
            key_id,
            bytes: raw.into(),
            json,
        });
        let mut cache = self.cache.write().expect("pack cache lock");
        if cache.len() >= CACHE_CAP {
            cache.clear();
        }
        cache.insert(hash.to_owned(), pack.clone());
        Ok(pack)
    }

    /// Read `latest.json` (re-read on every call so a new pack goes live by
    /// replacing one small file, with no restart).
    pub async fn latest(&self) -> Result<(Arc<VerifiedPack>, Value), PackError> {
        let raw = match tokio::fs::read(self.dir.join("latest.json")).await {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(PackError::NotFound),
            Err(e) => return Err(e.into()),
        };
        let pointer: Value =
            serde_json::from_slice(&raw).map_err(|_| PackError::Invalid("latest.json not JSON"))?;
        let hash = pointer
            .get("hash")
            .and_then(Value::as_str)
            .ok_or(PackError::Invalid("latest.json has no hash"))?;
        let version = pointer.get("version").cloned().unwrap_or(Value::Null);
        Ok((self.get(hash).await?, version))
    }
}

impl From<PackError> for ApiError {
    fn from(e: PackError) -> Self {
        match e {
            PackError::NotFound => ApiError::NotFound,
            PackError::Invalid(why) => {
                tracing::error!(why, "pack failed verification; refusing to serve");
                ApiError::Internal("pack verification failed")
            }
            PackError::Io(_) => ApiError::Internal("pack io"),
        }
    }
}

fn etag_for(hash: &str) -> HeaderValue {
    HeaderValue::from_str(&format!("\"{hash}\"")).expect("hex is a valid header value")
}

fn etag_matches(headers: &HeaderMap, hash: &str) -> bool {
    let want = format!("\"{hash}\"");
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().trim_start_matches("W/") == want)
}

/// `GET /v1/packs/latest`: which pack the phone should be running.
pub async fn latest(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let (pack, version) = st.packs.latest().await?;
    let mut resp = if etag_matches(&headers, &pack.hash) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        axum::Json(json!({
            "hash": pack.hash,
            "version": version,
            "key_id": pack.key_id,
            "url": format!("/v1/packs/{}", pack.hash),
        }))
        .into_response()
    };
    let h = resp.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(header::ETAG, etag_for(&pack.hash));
    Ok(resp)
}

/// `GET /v1/packs/{hash}`: the compiled, signed pack. Content-addressed, so
/// it can be cached forever.
pub async fn by_hash(
    State(st): State<AppState>,
    Path(hash): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let pack = st.packs.get(&hash).await?;
    let mut resp = if etag_matches(&headers, &pack.hash) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        Response::new(Body::from(pack.bytes.clone()))
    };
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    h.insert(header::ETAG, etag_for(&pack.hash));
    Ok(resp)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Build a compiled pack file body with a correct hash (signature is a
    /// placeholder; the server does not verify it).
    pub(crate) fn compiled(pack: Value) -> (String, Vec<u8>) {
        let hash = hex::encode(crate::crypto::sha256(&crate::canonical::to_vec(&pack)));
        let doc = json!({ "pack": pack, "hash": hash, "sig": "00", "key_id": "abcd" });
        (hash, serde_json::to_vec_pretty(&doc).unwrap())
    }

    #[test]
    fn verify_accepts_good_and_rejects_tampered() {
        let (hash, bytes) = compiled(json!({"protocols": [{"id": "hemorrhage"}], "version": 3}));
        assert!(verify(&hash, &bytes).is_ok());

        let tampered = String::from_utf8(bytes)
            .unwrap()
            .replace("hemorrhage", "hemorrhagX");
        assert!(matches!(
            verify(&hash, tampered.as_bytes()),
            Err(PackError::Invalid("hash mismatch"))
        ));

        let (other_hash, _) = compiled(json!({"x": 1}));
        let (_, bytes) = compiled(json!({"protocols": []}));
        assert!(verify(&other_hash, &bytes).is_err());
    }

    #[test]
    fn hash_format_is_strict() {
        assert!(is_hex64(&"a".repeat(64)));
        assert!(!is_hex64(&"A".repeat(64)));
        assert!(!is_hex64("../../etc/passwd"));
        assert!(!is_hex64(&"a".repeat(63)));
    }

    #[tokio::test]
    async fn store_serves_only_verified_files() {
        let dir = tempfile::tempdir().unwrap();
        let (good, good_bytes) = compiled(json!({"v": 1}));
        std::fs::write(dir.path().join(format!("{good}.json")), &good_bytes).unwrap();
        let (bad, _) = compiled(json!({"v": 2}));
        // File named for `bad` but containing `good`'s content.
        std::fs::write(dir.path().join(format!("{bad}.json")), &good_bytes).unwrap();
        std::fs::write(
            dir.path().join("latest.json"),
            format!(r#"{{"hash":"{good}","version":"2026.1"}}"#),
        )
        .unwrap();

        let store = PackStore::new(dir.path().to_path_buf());
        assert_eq!(
            store.get(&good).await.unwrap().bytes.as_ref(),
            good_bytes.as_slice()
        );
        assert!(matches!(store.get(&bad).await, Err(PackError::Invalid(_))));
        assert!(matches!(
            store.get(&"0".repeat(64)).await,
            Err(PackError::NotFound)
        ));
        let (latest, version) = store.latest().await.unwrap();
        assert_eq!(latest.hash, good);
        assert_eq!(version, json!("2026.1"));
    }
}
