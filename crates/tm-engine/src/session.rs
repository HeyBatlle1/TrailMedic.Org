//! Sessions: the whole state of one emergency is an append-only list of events.
//!
//! Nothing else is stored. The screen the person sees (the [`View`](crate::View)) is
//! recomputed from the events every time, so a session saved on a phone and uploaded
//! later replays to exactly the same screen on a server, and a bug report is just the
//! event list.

use serde::{Deserialize, Serialize};

use crate::ENGINE_VERSION;
use crate::pack::Pack;

/// Age band chosen at intake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeBand {
    Infant,
    Child,
    Adult,
    OlderAdult,
}

impl AgeBand {
    pub fn as_str(self) -> &'static str {
        match self {
            AgeBand::Infant => "infant",
            AgeBand::Child => "child",
            AgeBand::Adult => "adult",
            AgeBand::OlderAdult => "older_adult",
        }
    }
}

/// What the person told the app before the first question.
///
/// Every field is optional because a panicking bystander may skip all of it. An
/// unknown answer is never read as the better case (see the engine README).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intake {
    #[serde(default)]
    pub conscious: Option<bool>,
    #[serde(default)]
    pub breathing: Option<bool>,
    #[serde(default)]
    pub obvious_bleeding: Option<bool>,
    #[serde(default)]
    pub age_band: Option<AgeBand>,
    /// Tags picked in the UI, e.g. `injury:bleeding`. Charset `a-z 0-9 _ : . -`.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Free text ("fell off a ledge"). Stored with the session for the record.
    /// The engine never reads it for any decision.
    #[serde(default)]
    pub mechanism: Option<String>,
}

/// One thing the person did.
///
/// JSON shape: internally tagged, e.g. `{"type":"answer","node":"q1","value":"yes"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// Always the first event, exactly once.
    Start { intake: Intake },
    /// Pick an answer on the current question.
    Answer { node: String, value: String },
    /// Enter a number on the current measure node, in the node's unit.
    Measure { node: String, value: f64 },
    /// Finished the current action, or acknowledged the current outcome.
    Done { node: String },
    /// Could not do it / does not know. On a question this is `unsure`; on a measure
    /// it takes the worst-case range; on an action or outcome it moves on.
    Skip { node: String },
}

/// The whole state of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    /// Hash of the pack the events were recorded against. Node ids only mean
    /// something inside that exact pack, so replay refuses any other pack.
    pub pack_hash: String,
    /// Engine version that created the session (informational; see README).
    pub engine_version: String,
    pub events: Vec<Event>,
}

impl Session {
    /// An empty session for `pack`. The first event applied must be `Start`.
    pub fn new(pack: &Pack) -> Session {
        Session {
            pack_hash: pack.hash().to_string(),
            engine_version: ENGINE_VERSION.to_string(),
            events: Vec::new(),
        }
    }
}
