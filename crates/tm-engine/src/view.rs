//! The View: everything the UI draws, recomputed from the event log.
//!
//! It is a superset of the JSON the old Gemini call returned
//! (`severity_level, immediate_actions, assessment_steps, red_flags, next_steps`) so the
//! existing `TriageResult.tsx` keeps working while the new fields are wired in.
//! Field order in the structs is the field order in the JSON, which keeps the
//! serialized View byte-for-byte stable.

use serde::{Deserialize, Serialize};

use crate::model::{Evacuate, Level, NodeKind, Review, Severity};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub severity_level: Severity,
    pub immediate_actions: Vec<String>,
    pub assessment_steps: Vec<String>,
    pub red_flags: Vec<String>,
    pub next_steps: Vec<String>,
    /// The step on screen now; `null` once every protocol has finished.
    pub current: Option<CurrentView>,
    /// Most urgent evacuation any reached outcome asked for; `null` before any outcome.
    pub evacuate: Option<Evacuate>,
    /// Everything that happened, in order.
    pub trail: Vec<TrailItem>,
    /// True once the last queued protocol has finished.
    pub done: bool,
    /// Protocols queued to run after the current one, in the order they will run.
    pub pending_protocols: Vec<String>,
    pub pack_hash: String,
    pub engine_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentView {
    pub protocol: String,
    pub protocol_title: String,
    pub node: String,
    pub kind: NodeKind,
    pub text: String,
    /// Question answers in pack order. Empty for other kinds.
    pub answers: Vec<AnswerView>,
    /// Measure unit, e.g. `breaths_per_min`. `null` for other kinds.
    pub unit: Option<String>,
    /// Outcome evacuation. `null` for other kinds.
    pub evacuate: Option<Evacuate>,
    pub level: Level,
    pub review: Review,
    /// Which visit to this node this is (1 on the first).
    pub visit: u32,
    /// Visit budget for recheck nodes; `null` otherwise.
    pub max_visits: Option<u32>,
    pub cite: Vec<CiteView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerView {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiteView {
    pub source: String,
    /// The source's title from `sources.toml`.
    pub title: String,
    pub locator: String,
}

/// What kind of trail entry this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailEvent {
    Answer,
    Measure,
    Done,
    Skip,
    /// A recheck node's visit budget ran out and the engine moved on to `after_max`.
    VisitLimit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailItem {
    pub protocol: String,
    pub node: String,
    pub text: String,
    pub event: TrailEvent,
    /// The raw value: answer value, measured number (decimal string), or `null`.
    pub value: Option<String>,
    /// Plain-language result: the answer's label, the number and unit, "done", ...
    pub outcome: String,
}
