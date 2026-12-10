//! tm-server: TrailMedic's sync and protocol-pack server.
//!
//! What it does: hands out signed protocol packs, and (for people who choose
//! to make an account) backs up engine sessions and emergency contacts so they
//! follow the person to a new phone.
//!
//! What it never does: make a medical decision. The engine runs on the phone.
//! The server only re-runs that same deterministic engine to catch bugs (see
//! `replay`). Its one model call, `POST /v1/explain` (see `explain`), only
//! explains the step the replayed engine is on, and every answer passes
//! through `tm_guard::check` first. See README.md for the full picture.

pub mod auth;
pub mod canonical;
pub mod config;
pub mod crypto;
pub mod error;
pub mod explain;
pub mod http;
pub mod packs;
pub mod replay;
pub mod sync;

use std::sync::Arc;

use sqlx::PgPool;
use webauthn_rs::prelude::Webauthn;

pub use http::{HttpConfig, router};

/// Embedded SQL migrations (crates/tm-server/migrations).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Shared, cheaply clonable state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub keys: Arc<crypto::Keys>,
    pub webauthn: Arc<Webauthn>,
    pub packs: Arc<packs::PackStore>,
    pub replayer: Arc<dyn replay::Replayer>,
    /// Model client for `POST /v1/explain`; `None` turns the route off (503).
    pub explainer: Option<Arc<dyn explain::ModelClient>>,
}

impl AppState {
    pub fn new(
        cfg: &config::Config,
        pool: PgPool,
        replayer: Arc<dyn replay::Replayer>,
    ) -> Result<Self, String> {
        let webauthn = auth::passkey::build_webauthn(&cfg.rp_id, &cfg.rp_origin)
            .map_err(|e| format!("WebAuthn config (TM_RP_ID / TM_RP_ORIGIN): {e}"))?;
        Ok(AppState {
            pool,
            keys: Arc::new(crypto::Keys::from_master(&cfg.master_key)),
            webauthn: Arc::new(webauthn),
            packs: Arc::new(packs::PackStore::new(cfg.packs_dir.clone())),
            replayer,
            explainer: None,
        })
    }

    /// Turn on `POST /v1/explain` with this model client.
    pub fn with_explainer(mut self, explainer: Option<Arc<dyn explain::ModelClient>>) -> Self {
        self.explainer = explainer;
        self
    }
}
