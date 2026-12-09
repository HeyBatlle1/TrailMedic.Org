//! Server-side replay: the server re-runs the phone's engine on every uploaded
//! session and compares the result with what the phone showed.
//!
//! The engine is deterministic (same pack + same event log = same View), so any
//! difference is a bug: a stale engine build, a pack mismatch, or a real engine
//! defect. The server records the difference (field names only) and moves on.
//! Replay never changes what is stored for the user and never blocks a sync.
//!
//! `tm-engine` is being written in parallel. Until it lands, `StubReplayer`
//! reports itself unavailable. The integrator swaps in an adapter like:
//!
//! ```ignore
//! struct EngineReplayer;
//! impl Replayer for EngineReplayer {
//!     fn engine_version(&self) -> Option<&str> { Some(tm_engine::VERSION) }
//!     fn replay(&self, pack: &Value, session: &Value) -> Result<Value, ReplayError> {
//!         let pack = tm_packs::load_verified(pack).map_err(|e| ReplayError::Engine(e.to_string()))?;
//!         let session: tm_engine::Session = serde_json::from_value(session.clone())
//!             .map_err(|e| ReplayError::Engine(e.to_string()))?;
//!         let view = tm_engine::replay(&pack, &session).map_err(|e| ReplayError::Engine(e.to_string()))?;
//!         serde_json::to_value(view).map_err(|e| ReplayError::Engine(e.to_string()))
//!     }
//! }
//! ```

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    /// No engine is wired in (the stub), so nothing was checked.
    #[error("replay engine not available")]
    Unavailable,
    /// The engine refused the session or pack. The message is never logged or
    /// stored, because engine errors may quote answer values.
    #[error("engine error")]
    Engine(String),
}

/// Shaped like the plan's `replay(pack, session) -> View`, over JSON values so
/// tm-server does not depend on engine types.
pub trait Replayer: Send + Sync + 'static {
    /// Version string of the engine doing the replay, if there is one.
    fn engine_version(&self) -> Option<&str>;
    /// `pack` is the whole compiled pack document (`{pack, hash, sig, key_id}`),
    /// already hash-checked. `session` is the uploaded Session JSON.
    fn replay(&self, pack: &Value, session: &Value) -> Result<Value, ReplayError>;
}

/// Placeholder until tm-engine is merged.
pub struct StubReplayer;

impl Replayer for StubReplayer {
    fn engine_version(&self) -> Option<&str> {
        None
    }
    fn replay(&self, _pack: &Value, _session: &Value) -> Result<Value, ReplayError> {
        Err(ReplayError::Unavailable)
    }
}

/// Outcome of a replay, as stored in `sync_sessions.replay_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayStatus {
    Match,
    Diverged,
    /// The session names a pack hash this server does not have.
    PackUnavailable,
    EngineUnavailable,
    EngineError,
}

impl ReplayStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ReplayStatus::Match => "match",
            ReplayStatus::Diverged => "diverged",
            ReplayStatus::PackUnavailable => "pack_unavailable",
            ReplayStatus::EngineUnavailable => "engine_unavailable",
            ReplayStatus::EngineError => "engine_error",
        }
    }
}

/// The phone uploads a View *summary*: a subset of the View's top-level
/// fields. Every field the phone sent must equal the server's field exactly.
/// Returns the names of fields that differ (or that the server's View lacks).
pub fn differing_keys(client_view: &Value, server_view: &Value) -> Vec<String> {
    let (Some(client), Some(server)) = (client_view.as_object(), server_view.as_object()) else {
        return vec!["<not an object>".to_string()];
    };
    let mut diff: Vec<String> = client
        .iter()
        .filter(|(k, v)| server.get(k.as_str()) != Some(*v))
        .map(|(k, _)| k.clone())
        .collect();
    diff.sort();
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn summary_subset_matches() {
        let server = json!({"severity_level": "critical", "red_flags": ["x"], "trail": []});
        assert!(differing_keys(&json!({"severity_level": "critical"}), &server).is_empty());
    }

    #[test]
    fn reports_only_names_of_differing_fields() {
        let server = json!({"severity_level": "critical", "red_flags": ["x"]});
        let client = json!({"severity_level": "minor", "red_flags": ["x"], "evacuate": "now"});
        assert_eq!(
            differing_keys(&client, &server),
            vec!["evacuate", "severity_level"]
        );
    }

    #[test]
    fn stub_is_unavailable() {
        assert!(matches!(
            StubReplayer.replay(&json!({}), &json!({})),
            Err(ReplayError::Unavailable)
        ));
        assert!(StubReplayer.engine_version().is_none());
    }
}
