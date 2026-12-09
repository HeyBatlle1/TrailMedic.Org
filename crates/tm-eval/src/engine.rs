//! The engine seam. tm-eval never depends on tm-engine's types directly; it drives this
//! trait, which mirrors the plan's `apply`/`replay` API closely enough that an adapter is
//! a few dozen lines (see `src/adapter.rs`).

use serde::{Deserialize, Serialize};
use std::fmt;

use crate::scenario::Intake;

/// Severity as the plan defines it. Ordered: `Minor < Moderate < Serious < Critical`.
/// The engine starts at `Minor` and severity only rises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Minor,
    Moderate,
    Serious,
    Critical,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Minor => "minor",
            Severity::Moderate => "moderate",
            Severity::Serious => "serious",
            Severity::Critical => "critical",
        })
    }
}

/// Evacuation urgency, ordered by urgency: `None < SelfEvac < Soon < Now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Evacuate {
    None,
    #[serde(rename = "self")]
    SelfEvac,
    Soon,
    Now,
}

impl fmt::Display for Evacuate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Evacuate::None => "none",
            Evacuate::SelfEvac => "self",
            Evacuate::Soon => "soon",
            Evacuate::Now => "now",
        })
    }
}

/// Node kinds from the pack format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Question,
    Action,
    Measure,
    Outcome,
}

/// The node the engine is showing right now (the plan's `View.current`), plus two
/// things the plan's View JSON does not carry yet and the adapter must fill in from the
/// pack: `asks` (the fact key) and `protocol` (the protocol id the node belongs to).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub node: String,
    pub kind: StepKind,
    /// Protocol id this node belongs to. Needed for `protocols_run` / `protocol_order`.
    pub protocol: Option<String>,
    /// Fact key for `question` and `measure` nodes. Required for those kinds.
    pub asks: Option<String>,
    /// Answer values offered (`yes`, `no`, `unsure`, enum values). Empty = not checked.
    #[serde(default)]
    pub answers: Vec<String>,
    /// Unit for `measure` nodes, if the adapter knows it. Informational.
    #[serde(default)]
    pub unit: Option<String>,
    /// Text shown to the bystander. `text_seen` / `text_not_seen` match against this.
    pub text: String,
}

/// What the engine shows after each event: the subset of the plan's View that the
/// expectations need, plus `current` as a [`Step`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub severity: Severity,
    pub evacuate: Option<Evacuate>,
    #[serde(default)]
    pub red_flags: Vec<String>,
    /// `None` means the session is finished: every queued protocol reached an outcome.
    pub current: Option<Step>,
}

/// The responder's reply to the current step. Mirrors the plan's `Event` minus `Start`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Answer { node: String, value: String },
    Measure { node: String, value: f64 },
    Done { node: String },
    Skip { node: String },
}

impl fmt::Display for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Response::Answer { node, value } => write!(f, "{node} <- {value}"),
            Response::Measure { node, value } => write!(f, "{node} <- {value}"),
            Response::Done { node } => write!(f, "{node} done"),
            Response::Skip { node } => write!(f, "{node} skipped"),
        }
    }
}

/// An engine refused an event or failed. Carries the engine's own message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EngineFailure(pub String);

/// A deterministic protocol engine, as seen by the simulated patient.
///
/// Contract the runner relies on:
/// * `start` begins a brand-new session (dropping any earlier one) and returns its first View.
/// * `respond` applies one event to the current session and returns the new View.
/// * When the session is finished, `current` is `None`. An engine that instead keeps
///   showing its final outcome is also accepted: if, after the runner sends `Done` on an
///   outcome, the same outcome node is still current, the runner treats it as finished.
pub trait Engine {
    fn start(&mut self, intake: &Intake) -> Result<View, EngineFailure>;
    fn respond(&mut self, response: &Response) -> Result<View, EngineFailure>;
}
