//! Server-side replay: the server re-runs the phone's engine on every uploaded
//! session and compares the result with what the phone showed.
//!
//! The engine is deterministic (same pack + same event log = same View), so any
//! difference is a bug: a stale engine build, a pack mismatch, or a real engine
//! defect. The server records the difference (field names only) and moves on.
//! Replay never changes what is stored for the user and never blocks a sync.
//!
//! `EngineReplayer` does the work. It verifies the pack's signature against the
//! configured signer key before replaying, so a pack file dropped into
//! `TM_PACKS_DIR` by anyone else is never run. With no key configured the server
//! uses `StubReplayer`, which reports itself unavailable.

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

/// Shaped like the plan's `replay(pack, session) -> View`, over JSON values.
pub trait Replayer: Send + Sync + 'static {
    /// Version string of the engine doing the replay, if there is one.
    fn engine_version(&self) -> Option<&str>;
    /// `pack` is the whole compiled pack document (`{pack, hash, sig, key_id}`),
    /// already hash-checked. `session` is the uploaded Session JSON.
    fn replay(&self, pack: &Value, session: &Value) -> Result<Value, ReplayError>;
    /// The same replay, keeping the engine's own types: `POST /v1/explain` needs
    /// the verified pack (for step text) and the authoritative View (for the
    /// output check). Replayers that cannot provide them report `Unavailable`.
    fn replay_typed(
        &self,
        _pack: &Value,
        _session: &Value,
    ) -> Result<(tm_engine::Pack, tm_engine::View), ReplayError> {
        Err(ReplayError::Unavailable)
    }
}

/// Replays sessions with tm-engine against signature-checked packs.
pub struct EngineReplayer {
    key: tm_packs::VerifyingKey,
}

impl EngineReplayer {
    pub fn new(key: tm_packs::VerifyingKey) -> Self {
        EngineReplayer { key }
    }
}

impl Replayer for EngineReplayer {
    fn engine_version(&self) -> Option<&str> {
        Some(tm_engine::ENGINE_VERSION)
    }

    fn replay(&self, pack: &Value, session: &Value) -> Result<Value, ReplayError> {
        let (_, view) = self.replay_typed(pack, session)?;
        serde_json::to_value(view).map_err(|e| ReplayError::Engine(e.to_string()))
    }

    fn replay_typed(
        &self,
        pack: &Value,
        session: &Value,
    ) -> Result<(tm_engine::Pack, tm_engine::View), ReplayError> {
        let bytes = serde_json::to_vec(pack).map_err(|e| ReplayError::Engine(e.to_string()))?;
        let pack =
            tm_packs::load(&bytes, &self.key).map_err(|e| ReplayError::Engine(e.to_string()))?;
        let session: tm_engine::Session = serde_json::from_value(session.clone())
            .map_err(|e| ReplayError::Engine(e.to_string()))?;
        let view =
            tm_engine::replay(&pack, &session).map_err(|e| ReplayError::Engine(e.to_string()))?;
        Ok((pack, view))
    }
}

/// Used when no pack signer key is configured: replay reports itself unavailable.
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

    /// The real packs, signed with a fixed test key, as the server would read them
    /// from TM_PACKS_DIR.
    fn signed_real_pack() -> (tm_packs::SigningKey, tm_engine::Pack, Vec<u8>) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
        let pack = tm_packs::build_dir(&dir).expect("real packs build");
        let key = tm_packs::SigningKey::from_bytes(&[7u8; 32]);
        let bytes = tm_packs::sign(&pack, &key).expect("sign");
        (key, pack, bytes)
    }

    #[test]
    fn server_hash_check_agrees_with_the_pack_build() {
        let (_, pack, bytes) = signed_real_pack();
        let (doc, key_id) = crate::packs::verify(pack.hash(), &bytes).expect("server accepts it");
        assert!(doc.get("pack").is_some());
        assert!(key_id.is_some());
    }

    #[test]
    fn engine_replayer_reproduces_the_phone_view() {
        let (key, pack, bytes) = signed_real_pack();
        let intake = tm_engine::Intake {
            conscious: Some(true),
            breathing: Some(true),
            obvious_bleeding: Some(true),
            tags: vec!["injury:bleeding".into()],
            ..Default::default()
        };
        let (session, _) = tm_engine::start(&pack, intake).expect("start");
        let (session, phone_view) = tm_engine::apply(
            &pack,
            session,
            tm_engine::Event::Answer {
                node: "ps_scene".into(),
                value: "yes".into(),
            },
        )
        .expect("answer");

        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        let replayer = EngineReplayer::new(key.verifying_key());
        let server_view = replayer
            .replay(&doc, &serde_json::to_value(&session).unwrap())
            .expect("replay");
        assert_eq!(server_view, serde_json::to_value(&phone_view).unwrap());
        assert!(replayer.engine_version().is_some());
    }

    #[test]
    fn engine_replayer_refuses_a_pack_signed_by_someone_else() {
        let (_, pack, bytes) = signed_real_pack();
        let (session, _) = tm_engine::start(&pack, tm_engine::Intake::default()).expect("start");
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        let other = tm_packs::SigningKey::from_bytes(&[9u8; 32]).verifying_key();
        assert!(matches!(
            EngineReplayer::new(other).replay(&doc, &serde_json::to_value(&session).unwrap()),
            Err(ReplayError::Engine(_))
        ));
    }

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
