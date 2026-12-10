//! The wire format of a pack: exactly what is hashed, signed, shipped and loaded.
//!
//! These structs are a faithful, unvalidated mirror of the compiled JSON. Field names
//! follow the TOML source (`node`, `answer`, `range`, `cite`, `source`, `fact`) so a
//! pack author reading the compiled JSON sees the same words they wrote.
//!
//! Canonical form rule: an optional field that is absent, an empty list and a `false`
//! flag are all *omitted* when serialized. Deserializing then re-serializing is the
//! identity on canonical JSON, which is what lets a loader prove the bytes it was given
//! are the one canonical encoding of the content (see `Pack::new` and tm-packs).
//!
//! Numbers: the only numbers in a pack are integers. Measure range bounds are stored as
//! fixed-point thousandths (`min_milli`, `max_milli`), so `35.5` is `35500`. No float
//! ever enters the hash, so there is no question of how a float prints.

use serde::{Deserialize, Serialize};

/// Version of the compiled pack layout this engine understands.
pub const PACK_FORMAT: u32 = 1;

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackData {
    pub format: u32,
    #[serde(rename = "source")]
    pub sources: Vec<SourceData>,
    #[serde(rename = "fact")]
    pub facts: Vec<FactData>,
    #[serde(rename = "protocol")]
    pub protocols: Vec<ProtocolData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceUse {
    /// Content may be paraphrased from this source.
    Ingest,
    /// Reference only; no content taken from it.
    CiteOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceData {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distribution: Option<String>,
    #[serde(rename = "use")]
    pub usage: SourceUse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactKind {
    Bool,
    Enum,
    Number,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactData {
    pub key: String,
    pub kind: FactKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolData {
    pub id: String,
    pub title: String,
    pub version: u32,
    pub entry: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<String>,
    pub priority: u32,
    #[serde(rename = "node")]
    pub nodes: Vec<NodeData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Question,
    Action,
    Measure,
    Outcome,
}

/// Who a step is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Lay,
    Trained,
    Medic,
}

/// Clinical review state. Everything is `unreviewed` until a clinician signs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    Unreviewed,
    Reviewed,
}

/// Severity only ever rises during a session. Declaration order is the ranking.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    #[default]
    Minor,
    Moderate,
    Serious,
    Critical,
}

/// Which of the old UI lists an action lands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Immediate,
    Assess,
    Next,
}

/// How urgently to get the person out. Declaration order is the ranking; the session
/// keeps the most urgent value any reached outcome asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Evacuate {
    #[serde(rename = "none")]
    NotNeeded,
    #[serde(rename = "self")]
    OnOwn,
    #[serde(rename = "soon")]
    Soon,
    #[serde(rename = "now")]
    Now,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CiteData {
    pub source: String,
    pub locator: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeData {
    pub id: String,
    pub kind: NodeKind,
    /// Optional in the wire format only so the validator can say "missing level"
    /// instead of a serde error; a pack without it never validates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<CiteData>,
    /// question / measure: the fact key this node asks about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<String>,
    /// measure: unit, must equal the fact's unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(rename = "answer", default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<AnswerData>,
    #[serde(rename = "range", default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<RangeData>,
    /// action: the single next node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<Bucket>,
    /// outcome: evacuation urgency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evacuate: Option<Evacuate>,
    /// A node that loops may be entered again, at most `max_visits` times in total.
    #[serde(default, skip_serializing_if = "is_false")]
    pub recheck: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_visits: Option<u32>,
    /// Where to go instead once the visit budget is spent. Required with `recheck`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_max: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerData {
    pub value: String,
    pub label: String,
    pub next: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_flag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<String>,
    /// Marks this answer as the worst case when severity alone does not single one out.
    #[serde(default, skip_serializing_if = "is_false")]
    pub worst: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeData {
    /// Inclusive lower bound in thousandths of the unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_milli: Option<i64>,
    /// Inclusive upper bound in thousandths of the unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_milli: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub next: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_flag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub worst: bool,
}
