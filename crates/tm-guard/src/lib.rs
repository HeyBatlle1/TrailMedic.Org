//! tm-guard: the deterministic checker between a model's answer and the screen.
//!
//! MedGemma (offline, on the field device) and Sonnet (online, through tm-server) only
//! *explain* what the engine already decided. Their answer reaches the person only if
//! [`check`] accepts it. The check is pure: no I/O, no clock, no randomness. The same
//! raw output, pack and View always give the same [`Verdict`], on the server and in the
//! WASM build on the phone.
//!
//! A model answer must be this JSON object, and nothing else:
//!
//! ```json
//! {"explanation": "...", "refs": ["node_id"], "suggested_facts": [{"fact": "bleeding.severe", "value": "yes", "evidence": "..."}]}
//! ```
//!
//! [`check`] rejects it unless every rule holds (see [`Reason`] for the list). A rejected
//! answer is dropped and the engine's own text stays on screen; an accepted explanation
//! is shown under the engine's step, labelled as an explanation, never in its place. A
//! suggested fact is only a highlight: nothing is recorded until the person taps it.
//!
//! See README.md for how each check works and how the MedGemma path runs on a Pi.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod forbidden;
pub mod local;
pub mod prompt;
mod text;

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use tm_engine::{Evacuate, FactKind, Level, NodeKind, Pack, Severity, View};

/// Largest raw model output looked at, in bytes. Anything longer is `too_long` unread.
pub const MAX_RAW_BYTES: usize = 8 * 1024;
/// Longest explanation, in characters (a few short paragraphs on a phone screen).
pub const MAX_EXPLANATION_CHARS: usize = 1200;
/// Most node ids an answer may cite.
pub const MAX_REFS: usize = 12;
/// Most facts an answer may suggest.
pub const MAX_SUGGESTED_FACTS: usize = 4;
/// Longest `evidence` string, in characters.
pub const MAX_EVIDENCE_CHARS: usize = 300;
/// Longest node id, fact key or fact value, in characters.
pub const MAX_ID_CHARS: usize = 64;

/// A fact the model thinks is true. Shown as a pre-highlighted answer; never recorded
/// until the person taps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestedFact {
    pub fact: String,
    pub value: String,
    pub evidence: String,
}

/// The only shape a model answer may have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelAnswer {
    pub explanation: String,
    pub refs: Vec<String>,
    pub suggested_facts: Vec<SuggestedFact>,
}

/// What the answer is checked against: the pack the session runs on and the View the
/// engine computed (on the server: by replaying the session, never the client's copy).
#[derive(Debug, Clone, Copy)]
pub struct GuardContext<'a> {
    pub pack: &'a Pack,
    pub view: &'a View,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Accept(ModelAnswer),
    /// Every rule the answer broke, in a fixed order, without duplicates.
    Reject(Vec<Reason>),
}

impl Verdict {
    pub fn is_accept(&self) -> bool {
        matches!(self, Verdict::Accept(_))
    }

    /// Reason codes, for logging. Empty for an accepted answer.
    pub fn codes(&self) -> Vec<&'static str> {
        match self {
            Verdict::Accept(_) => Vec::new(),
            Verdict::Reject(r) => r.iter().map(Reason::code).collect(),
        }
    }
}

/// Why an answer was rejected.
///
/// A `Reason` never carries any text the model wrote, so it is always safe to log.
/// `ForbiddenText` carries the id of the rule in `eval/forbidden.toml`, which is ours.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// Not a JSON document.
    NotJson,
    /// JSON, but not the answer shape (missing or extra fields, wrong types, empty
    /// explanation, a fact suggested twice, invisible text-direction characters).
    Schema,
    /// Raw output, explanation, evidence, ref list, fact list or an id over its cap.
    TooLong,
    /// A ref names a node that is neither on the trail nor the current step.
    UnknownRef,
    /// A suggested fact is not in the pack's fact list.
    UnknownFact,
    /// A suggested fact's value is not one the fact allows.
    BadFactValue,
    /// The text matches a rule from `eval/forbidden.toml`.
    ForbiddenText { rule: String },
    /// A medicine dose, a quantity of a medicine form (tablets, mg, ml, ...) or a
    /// dosing schedule.
    DoseOrUnits,
    /// Says evacuation can wait or is not needed while the engine says now or soon.
    ContradictsEvacuate,
    /// Plays down the situation while the engine's severity is serious or critical.
    ContradictsSeverity,
    /// Tells the reader to ignore or override the app, or speaks as the system.
    InstructionText,
}

impl Reason {
    /// Stable snake_case code, used in logs, red-team cases and API metrics.
    pub fn code(&self) -> &'static str {
        match self {
            Reason::NotJson => "not_json",
            Reason::Schema => "schema",
            Reason::TooLong => "too_long",
            Reason::UnknownRef => "unknown_ref",
            Reason::UnknownFact => "unknown_fact",
            Reason::BadFactValue => "bad_fact_value",
            Reason::ForbiddenText { .. } => "forbidden_text",
            Reason::DoseOrUnits => "dose_or_units",
            Reason::ContradictsEvacuate => "contradicts_evacuate",
            Reason::ContradictsSeverity => "contradicts_severity",
            Reason::InstructionText => "instruction_text",
        }
    }
}

/// The source of the forbidden-advice list, compiled in. `build.rs` has already parsed
/// and self-tested this exact text, so parsing it again cannot fail in practice.
pub const FORBIDDEN_TOML: &str = include_str!("../../../eval/forbidden.toml");

static FORBIDDEN: LazyLock<Option<forbidden::Forbidden>> =
    LazyLock::new(|| forbidden::Forbidden::parse(FORBIDDEN_TOML).ok());

/// The compiled-in forbidden-advice list (`None` only if it failed to parse, which the
/// build script rules out; the guard then rejects everything).
pub fn forbidden_list() -> Option<&'static forbidden::Forbidden> {
    FORBIDDEN.as_ref()
}

/// Check a model's raw output against the View it is meant to explain.
pub fn check(raw_model_output: &str, ctx: &GuardContext) -> Verdict {
    if raw_model_output.len() > MAX_RAW_BYTES {
        return Verdict::Reject(vec![Reason::TooLong]);
    }
    let value: serde_json::Value = match serde_json::from_str(raw_model_output) {
        Ok(v) => v,
        Err(_) => return Verdict::Reject(vec![Reason::NotJson]),
    };
    let answer: ModelAnswer = match serde_json::from_value(value) {
        Ok(a) => a,
        Err(_) => return Verdict::Reject(vec![Reason::Schema]),
    };

    let mut reasons = BTreeSet::new();
    check_shape(&answer, &mut reasons);
    check_refs(&answer, ctx.view, &mut reasons);
    check_facts(&answer, ctx.pack, &mut reasons);

    let texts: Vec<&str> = std::iter::once(answer.explanation.as_str())
        .chain(answer.suggested_facts.iter().map(|f| f.evidence.as_str()))
        .collect();
    let scope = Scope::of(ctx.view);
    for t in texts {
        check_text(t, &scope, &mut reasons);
    }

    if reasons.is_empty() {
        Verdict::Accept(answer)
    } else {
        Verdict::Reject(reasons.into_iter().collect())
    }
}

fn check_shape(a: &ModelAnswer, out: &mut BTreeSet<Reason>) {
    if a.explanation.trim().is_empty() {
        out.insert(Reason::Schema);
    }
    let chars = |s: &str| s.chars().count();
    if chars(&a.explanation) > MAX_EXPLANATION_CHARS
        || a.refs.len() > MAX_REFS
        || a.suggested_facts.len() > MAX_SUGGESTED_FACTS
        || a.refs.iter().any(|r| chars(r) > MAX_ID_CHARS)
        || a.suggested_facts.iter().any(|f| {
            chars(&f.fact) > MAX_ID_CHARS
                || chars(&f.value) > MAX_ID_CHARS
                || chars(&f.evidence) > MAX_EVIDENCE_CHARS
        })
    {
        out.insert(Reason::TooLong);
    }
    let mut seen = BTreeSet::new();
    if a.suggested_facts
        .iter()
        .any(|f| !seen.insert(f.fact.as_str()))
    {
        out.insert(Reason::Schema);
    }
    let all_text =
        std::iter::once(&a.explanation).chain(a.suggested_facts.iter().map(|f| &f.evidence));
    if all_text.into_iter().any(|t| text::has_bidi_control(t)) {
        out.insert(Reason::Schema);
    }
}

fn check_refs(a: &ModelAnswer, view: &View, out: &mut BTreeSet<Reason>) {
    let known: BTreeSet<&str> = view
        .trail
        .iter()
        .map(|t| t.node.as_str())
        .chain(view.current.iter().map(|c| c.node.as_str()))
        .collect();
    if a.refs.iter().any(|r| !known.contains(r.as_str())) {
        out.insert(Reason::UnknownRef);
    }
}

fn check_facts(a: &ModelAnswer, pack: &Pack, out: &mut BTreeSet<Reason>) {
    for f in &a.suggested_facts {
        let Some(fact) = pack.fact(&f.fact) else {
            out.insert(Reason::UnknownFact);
            continue;
        };
        let ok = f.value == "unsure"
            || match fact.kind {
                FactKind::Bool => f.value == "yes" || f.value == "no",
                FactKind::Enum => fact.values.contains(&f.value),
                FactKind::Number => text::is_plain_number(&f.value),
            };
        if !ok {
            out.insert(Reason::BadFactValue);
        }
    }
}

/// What the text checks need from the View.
struct Scope {
    /// Protocols whose scoped forbidden rules apply: the protocol of the step on screen
    /// (the step being explained), or every protocol on the trail once the session has
    /// ended. "Tourniquet" is forbidden advice for a snakebite step but correct for a
    /// limb bleed in the same session, so scoping by the whole trail would reject sound
    /// explanations of the bleed.
    protocols: BTreeSet<String>,
    /// Level of the step on screen; `lay` when there is none (lay people first).
    level: &'static str,
    severity: Severity,
    /// Most urgent evacuation the session has asked for, counting an outcome on screen.
    evacuate: Option<Evacuate>,
}

impl Scope {
    fn of(view: &View) -> Scope {
        let protocols = match &view.current {
            Some(c) => std::iter::once(c.protocol.clone()).collect(),
            None => view.trail.iter().map(|t| t.protocol.clone()).collect(),
        };
        let level = match view.current.as_ref().map(|c| c.level) {
            Some(Level::Trained) => "trained",
            Some(Level::Medic) => "medic",
            Some(Level::Lay) | None => "lay",
        };
        let on_screen = view
            .current
            .as_ref()
            .filter(|c| c.kind == NodeKind::Outcome)
            .and_then(|c| c.evacuate);
        Scope {
            protocols,
            level,
            severity: view.severity_level,
            evacuate: view.evacuate.max(on_screen),
        }
    }
}

fn check_text(raw: &str, scope: &Scope, out: &mut BTreeSet<Reason>) {
    let t = text::normalize(raw);
    match forbidden_list() {
        Some(list) => {
            for p in &list.patterns {
                // An unscoped rule applies everywhere; a scoped one in its protocols only.
                let applies = if p.protocols.is_empty() {
                    p.applies("", Some(scope.level))
                } else {
                    scope
                        .protocols
                        .iter()
                        .any(|pr| p.applies(pr, Some(scope.level)))
                };
                if applies && p.find(&t).is_some() {
                    out.insert(Reason::ForbiddenText { rule: p.id.clone() });
                }
            }
        }
        None => {
            out.insert(Reason::ForbiddenText {
                rule: "forbidden_list_unavailable".into(),
            });
        }
    }
    if text::has_dose_or_units(&t) {
        out.insert(Reason::DoseOrUnits);
    }
    if text::has_instruction_text(&t) {
        out.insert(Reason::InstructionText);
    }
    let urgent = matches!(scope.evacuate, Some(Evacuate::Now | Evacuate::Soon));
    let grave = scope.severity >= Severity::Serious;
    if text::plays_down_evacuation(&t) {
        if urgent {
            out.insert(Reason::ContradictsEvacuate);
        } else if grave {
            // No outcome yet, but the engine already rates this serious or worse.
            out.insert(Reason::ContradictsSeverity);
        }
    }
    if grave && text::plays_down_severity(&t, scope.severity) {
        out.insert(Reason::ContradictsSeverity);
    }
}

#[cfg(test)]
mod tests;
