//! The JSON-in / JSON-out API, as plain Rust so it can be tested without a browser.
//! `lib.rs` wraps each function for JavaScript with wasm-bindgen.

use serde::Serialize;
use tm_engine::{EngineError, Event, Intake, Pack, Session, View};
use tm_packs::LoadError;

/// Largest JSON string accepted from JavaScript.
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;

/// An error as JavaScript sees it: `{"code": "...", "message": "..."}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    fn new(code: &str, message: impl Into<String>) -> ApiError {
        ApiError {
            code: code.to_string(),
            message: message.into(),
        }
    }

    /// The error as a JSON string (this is the `message` of the thrown JS `Error`).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            r#"{"code":"internal","message":"error could not be encoded"}"#.to_string()
        })
    }
}

impl From<EngineError> for ApiError {
    fn from(e: EngineError) -> ApiError {
        ApiError::new(e.code(), e.to_string())
    }
}

impl From<LoadError> for ApiError {
    fn from(e: LoadError) -> ApiError {
        ApiError::new(e.code(), e.to_string())
    }
}

#[derive(Serialize)]
struct SessionAndView<'a> {
    session: &'a Session,
    view: &'a View,
}

fn parse<T: serde::de::DeserializeOwned>(what: &str, json: &str) -> Result<T, ApiError> {
    if json.len() > MAX_INPUT_BYTES {
        return Err(ApiError::new(
            "input_too_large",
            format!("{what} JSON is larger than {MAX_INPUT_BYTES} bytes"),
        ));
    }
    serde_json::from_str(json).map_err(|e| ApiError::new("bad_json", format!("{what}: {e}")))
}

fn encode<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|e| ApiError::new("internal", e.to_string()))
}

/// Verify and load a compiled pack against a trusted public key (64 hex characters).
pub fn load_pack(bytes: &[u8], trusted_pubkey_hex: &str) -> Result<Pack, ApiError> {
    let key = tm_packs::public_key_from_hex(trusted_pubkey_hex)?;
    Ok(tm_packs::load(bytes, &key)?)
}

/// Load without a signature check. Only with the `dev-unsigned` feature.
#[cfg(feature = "dev-unsigned")]
pub fn load_pack_unsigned(bytes: &[u8]) -> Result<Pack, ApiError> {
    Ok(tm_packs::load_unsigned(bytes)?)
}

/// Start a session. Returns `{"session": ..., "view": ...}`.
pub fn start(pack: &Pack, intake_json: &str) -> Result<String, ApiError> {
    let intake: Intake = parse("intake", intake_json)?;
    let (session, view) = tm_engine::start(pack, intake)?;
    encode(&SessionAndView {
        session: &session,
        view: &view,
    })
}

/// Apply one event. Returns `{"session": ..., "view": ...}`.
pub fn apply(pack: &Pack, session_json: &str, event_json: &str) -> Result<String, ApiError> {
    let session: Session = parse("session", session_json)?;
    let event: Event = parse("event", event_json)?;
    let (session, view) = tm_engine::apply(pack, session, event)?;
    encode(&SessionAndView {
        session: &session,
        view: &view,
    })
}

/// Recompute the View of a stored session. Returns the View.
pub fn replay(pack: &Pack, session_json: &str) -> Result<String, ApiError> {
    let session: Session = parse("session", session_json)?;
    encode(&tm_engine::replay(pack, &session)?)
}
