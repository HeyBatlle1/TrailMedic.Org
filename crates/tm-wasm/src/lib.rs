//! tm-wasm: the engine for the browser.
//!
//! JavaScript gets one class, `TrailMedicEngine`, built from a compiled pack and the
//! public key the app trusts. Every method takes and returns JSON strings; errors are
//! thrown as `Error` whose `message` is `{"code": "...", "message": "..."}`.
//! See README.md in this crate for the JS API and an example.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod api;

use tm_engine::Pack;
use wasm_bindgen::prelude::*;

fn js_err(e: api::ApiError) -> JsError {
    JsError::new(&e.to_json())
}

/// A loaded, verified pack, ready to run sessions.
#[wasm_bindgen]
pub struct TrailMedicEngine {
    pack: Pack,
}

#[wasm_bindgen]
impl TrailMedicEngine {
    /// Verify `pack_bytes` (a compiled pack file) against `trusted_pubkey_hex` and load it.
    /// Throws if the signature, hash or content is not valid.
    #[wasm_bindgen(constructor)]
    pub fn new(pack_bytes: &[u8], trusted_pubkey_hex: &str) -> Result<TrailMedicEngine, JsError> {
        Ok(TrailMedicEngine {
            pack: api::load_pack(pack_bytes, trusted_pubkey_hex).map_err(js_err)?,
        })
    }

    /// Load a pack without checking its signature. Exists only in `dev-unsigned` builds.
    #[cfg(feature = "dev-unsigned")]
    #[wasm_bindgen(js_name = loadUnsigned)]
    pub fn load_unsigned(pack_bytes: &[u8]) -> Result<TrailMedicEngine, JsError> {
        Ok(TrailMedicEngine {
            pack: api::load_pack_unsigned(pack_bytes).map_err(js_err)?,
        })
    }

    /// Hash of the loaded pack (hex).
    #[wasm_bindgen(getter, js_name = packHash)]
    pub fn pack_hash(&self) -> String {
        self.pack.hash().to_string()
    }

    /// `start(intakeJson)` -> `{"session": ..., "view": ...}` as a JSON string.
    pub fn start(&self, intake_json: &str) -> Result<String, JsError> {
        api::start(&self.pack, intake_json).map_err(js_err)
    }

    /// `apply(sessionJson, eventJson)` -> `{"session": ..., "view": ...}` as a JSON string.
    pub fn apply(&self, session_json: &str, event_json: &str) -> Result<String, JsError> {
        api::apply(&self.pack, session_json, event_json).map_err(js_err)
    }

    /// `replay(sessionJson)` -> the View as a JSON string.
    pub fn replay(&self, session_json: &str) -> Result<String, JsError> {
        api::replay(&self.pack, session_json).map_err(js_err)
    }
}

/// Version of the engine compiled into this module.
#[wasm_bindgen(js_name = engineVersion)]
pub fn engine_version() -> String {
    tm_engine::ENGINE_VERSION.to_string()
}
