//! Everything that can go wrong while running events. Every variant is a clean,
//! reportable error; the engine never panics on bad input.

use crate::model::NodeKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("session was recorded against pack {session}, but the loaded pack is {pack}")]
    PackMismatch { session: String, pack: String },
    #[error("session has not started: the first event must be `start`")]
    NotStarted,
    #[error("session already started: `start` may only be the first event")]
    AlreadyStarted,
    #[error("session is finished: every protocol has reached its outcome")]
    Finished,
    #[error("node `{0}` does not exist in this pack")]
    UnknownNode(String),
    #[error("event is for node `{got}`, but the current step is `{expected}`")]
    StaleNode { expected: String, got: String },
    #[error("`{event}` does not apply to node `{node}`, which is a {kind:?} node")]
    WrongEvent {
        node: String,
        kind: NodeKind,
        event: &'static str,
    },
    #[error("`{value}` is not an answer to node `{node}`")]
    UnknownAnswer { node: String, value: String },
    #[error("bad measurement for node `{node}`: {reason}")]
    BadMeasure { node: String, reason: &'static str },
    #[error("bad intake: {0}")]
    BadIntake(String),
    #[error("event {index} was rejected: {error}")]
    AtEvent {
        index: usize,
        error: Box<EngineError>,
    },
    #[error("internal engine error ({0}); this is a bug, please report the session")]
    Internal(&'static str),
}

impl EngineError {
    /// A stable machine-readable code for the UI (and for the WASM error JSON).
    pub fn code(&self) -> &'static str {
        match self {
            EngineError::PackMismatch { .. } => "pack_mismatch",
            EngineError::NotStarted => "not_started",
            EngineError::AlreadyStarted => "already_started",
            EngineError::Finished => "finished",
            EngineError::UnknownNode(_) => "unknown_node",
            EngineError::StaleNode { .. } => "stale_node",
            EngineError::WrongEvent { .. } => "wrong_event",
            EngineError::UnknownAnswer { .. } => "unknown_answer",
            EngineError::BadMeasure { .. } => "bad_measure",
            EngineError::BadIntake(_) => "bad_intake",
            EngineError::AtEvent { error, .. } => error.code(),
            EngineError::Internal(_) => "internal",
        }
    }
}
