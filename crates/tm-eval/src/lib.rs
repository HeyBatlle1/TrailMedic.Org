//! tm-eval: proves that the TrailMedic engine plus protocol content behave safely.
//!
//! Two halves:
//!
//! * **Simulated patients** ([`scenario`], [`runner`]). A scenario is a fact sheet about a
//!   patient, keyed by the fact vocabulary in `docs/REBUILD-PLAN.md`, plus expectations.
//!   The runner drives any [`Engine`] by answering each question from the fact sheet and
//!   checks the result. Because questions are keyed to facts, not node ids, scenarios
//!   survive content rewrites.
//! * **Safety lint** ([`lint`]). Reads `packs/protocols/*.toml` directly (no engine) and
//!   checks every piece of node text against `eval/forbidden.toml`.
//!
//! The crate codes against its own [`Engine`] trait. The integrator writes a thin
//! adapter from tm-engine (see `src/adapter.rs`, behind the `engine` feature).

pub mod engine;
pub mod facts;
pub mod lint;
pub mod mock;
pub mod report;
pub mod runner;
pub mod scenario;

#[cfg(feature = "engine")]
pub mod adapter;

pub use engine::{Engine, EngineFailure, Evacuate, Response, Severity, Step, StepKind, View};
pub use facts::{FactKind, Vocabulary};
pub use runner::{RunReport, run_scenario};
pub use scenario::{Intake, Scenario};

/// Protocol ids fixed by the plan (plus `field_care`, added by the Field-care lane).
/// Scenarios may only name these.
pub const PROTOCOL_IDS: &[&str] = &[
    "primary_survey",
    "hemorrhage",
    "shock",
    "choking",
    "unresponsive",
    "head_spine",
    "fracture",
    "burns",
    "hypothermia",
    "heat_illness",
    "envenomation",
    "anaphylaxis",
    "field_care",
];
