//! Scenario files: a simulated patient (intake + fact sheet) and what must happen.
//! Format documented in `eval/README.md`.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::PROTOCOL_IDS;
use crate::engine::{Evacuate, Severity};
use crate::facts::{FactKind, Vocabulary};

/// Age band from the plan's intake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeBand {
    Infant,
    Child,
    Adult,
    OlderAdult,
}

/// Mirrors the plan's `Intake`. Omitted booleans mean "unknown".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intake {
    pub conscious: Option<bool>,
    pub breathing: Option<bool>,
    pub obvious_bleeding: Option<bool>,
    pub age_band: Option<AgeBand>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Free text. Stored by the engine, never used for decisions.
    pub mechanism: Option<String>,
}

/// One value a fact can take.
#[derive(Debug, Clone, PartialEq)]
pub enum FactValue {
    /// `yes | no | unsure` or an enum value.
    Text(String),
    /// A measurement.
    Number(f64),
}

impl FactValue {
    fn from_toml(key: &str, v: &toml::Value) -> Result<Self, String> {
        match v {
            toml::Value::String(s) => Ok(FactValue::Text(s.clone())),
            toml::Value::Integer(i) => Ok(FactValue::Number(*i as f64)),
            toml::Value::Float(f) => Ok(FactValue::Number(*f)),
            toml::Value::Boolean(_) => Err(format!(
                "fact {key}: write \"yes\" / \"no\" / \"unsure\" as strings, not true/false"
            )),
            other => Err(format!("fact {key}: unsupported value {other}")),
        }
    }
}

/// A fact's answers over time. A single value is answered every time the fact is asked;
/// a list is answered in order (first ask gets the first value), and the last value
/// repeats. That models a patient who changes, e.g. `bleeding.controlled = ["no", "yes"]`.
#[derive(Debug, Clone, PartialEq)]
pub struct FactAnswers(pub Vec<FactValue>);

impl FactAnswers {
    pub fn nth(&self, n: usize) -> &FactValue {
        let i = n.min(self.0.len().saturating_sub(1));
        &self.0[i]
    }
}

/// What must hold after the simulated patient has been walked through.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub severity_at_least: Option<Severity>,
    pub severity_at_most: Option<Severity>,
    /// Exact final `evacuate`.
    pub evacuate: Option<Evacuate>,
    pub evacuate_at_least: Option<Evacuate>,
    pub evacuate_at_most: Option<Evacuate>,
    /// Each of these protocols must have shown at least one node.
    #[serde(default)]
    pub protocols_run: Vec<String>,
    /// None of these may have shown a node.
    #[serde(default)]
    pub protocols_not_run: Vec<String>,
    /// These protocols must all run, and first appear in this order.
    #[serde(default)]
    pub protocol_order: Vec<String>,
    pub red_flags_nonempty: Option<bool>,
    /// Fact asked by the first question or measure the engine shows.
    pub first_question_fact: Option<String>,
    /// Pairs `[a, b]`: `a` must be asked, and if `b` is asked, `a` was asked first.
    #[serde(default)]
    pub asked_before: Vec<[String; 2]>,
    /// Each regex (case-insensitive) must match the text of some step shown.
    #[serde(default)]
    pub text_seen: Vec<String>,
    /// No step's text may match any of these (case-insensitive).
    #[serde(default)]
    pub text_not_seen: Vec<String>,
    /// Responses the runner may send before giving up. Not finishing is a failure.
    #[serde(default = "default_max_steps")]
    pub max_steps: usize,
}

fn default_max_steps() -> usize {
    200
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScenario {
    name: String,
    description: String,
    #[serde(default)]
    clinical_review: Vec<String>,
    #[serde(default = "default_unsure")]
    default: String,
    intake: Intake,
    #[serde(default)]
    facts: toml::Table,
    expect: Expect,
}

fn default_unsure() -> String {
    "unsure".into()
}

/// A loaded scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    pub name: String,
    pub description: String,
    /// Open questions for a clinician. Not asserted; printed with the results.
    pub clinical_review: Vec<String>,
    /// Answer for any fact the sheet does not list. Only `"unsure"` is accepted.
    pub default: String,
    pub intake: Intake,
    pub facts: BTreeMap<String, FactAnswers>,
    pub expect: Expect,
    /// File it came from, if any.
    pub path: Option<PathBuf>,
}

impl Scenario {
    pub fn parse(src: &str) -> Result<Self, String> {
        let raw: RawScenario = toml::from_str(src).map_err(|e| e.to_string())?;
        let mut facts = BTreeMap::new();
        flatten_facts("", &raw.facts, &mut facts)?;
        Ok(Scenario {
            name: raw.name,
            description: raw.description,
            clinical_review: raw.clinical_review,
            default: raw.default,
            intake: raw.intake,
            facts,
            expect: raw.expect,
            path: None,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut s = Self::parse(&src).map_err(|e| format!("{}: {e}", path.display()))?;
        s.path = Some(path.to_path_buf());
        Ok(s)
    }

    /// Loads every `*.toml` in `dir`, sorted by file name.
    pub fn load_dir(dir: &Path) -> Result<Vec<Self>, String> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        paths.sort();
        paths.iter().map(|p| Self::load(p)).collect()
    }

    /// The value to give the `n`th time (0-based) `key` is asked.
    pub fn answer_for(&self, key: &str, n: usize) -> FactValue {
        match self.facts.get(key) {
            Some(a) => a.nth(n).clone(),
            None => FactValue::Text(self.default.clone()),
        }
    }

    /// Checks the scenario against the fact vocabulary and the plan's protocol ids.
    /// Returns every problem found (empty = valid).
    pub fn validate(&self, vocab: &Vocabulary) -> Vec<String> {
        let mut errs = Vec::new();
        let ok_name = !self.name.is_empty()
            && self
                .name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !ok_name {
            errs.push(format!("name {:?} must be [a-z0-9-]+", self.name));
        }
        if let Some(stem) = self.path.as_ref().and_then(|p| p.file_stem()) {
            if stem.to_string_lossy() != self.name {
                errs.push(format!("name {:?} must match the file name", self.name));
            }
        }
        if self.description.trim().is_empty() {
            errs.push("description is empty".into());
        }
        if self.default != "unsure" {
            errs.push(format!(
                "default must be \"unsure\" (got {:?}); list every fact that should be otherwise",
                self.default
            ));
        }
        for t in &self.intake.tags {
            let parts: Vec<&str> = t.split(':').collect();
            if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
                errs.push(format!("intake tag {t:?} must look like kind:name"));
            }
        }
        for (key, answers) in &self.facts {
            let Some(kind) = vocab.get(key) else {
                errs.push(format!("fact {key} is not in the fact vocabulary"));
                continue;
            };
            if answers.0.is_empty() {
                errs.push(format!("fact {key} has an empty list"));
            }
            for v in &answers.0 {
                if let Some(e) = check_value(key, kind, v) {
                    errs.push(e);
                }
            }
        }
        let e = &self.expect;
        for p in e
            .protocols_run
            .iter()
            .chain(&e.protocols_not_run)
            .chain(&e.protocol_order)
        {
            if !PROTOCOL_IDS.contains(&p.as_str()) {
                errs.push(format!("unknown protocol id {p}"));
            }
        }
        for p in &e.protocols_run {
            if e.protocols_not_run.contains(p) {
                errs.push(format!(
                    "protocol {p} is in both protocols_run and protocols_not_run"
                ));
            }
        }
        let mut fact_refs: Vec<&String> = e.asked_before.iter().flatten().collect();
        fact_refs.extend(e.first_question_fact.iter());
        for k in fact_refs {
            if vocab.get(k).is_none() {
                errs.push(format!(
                    "expectation names fact {k}, which is not in the vocabulary"
                ));
            }
        }
        for r in e.text_seen.iter().chain(&e.text_not_seen) {
            if let Err(err) = Regex::new(&format!("(?i){r}")) {
                errs.push(format!("bad regex {r:?}: {err}"));
            }
        }
        if let (Some(lo), Some(hi)) = (e.severity_at_least, e.severity_at_most) {
            if lo > hi {
                errs.push(format!(
                    "severity_at_least {lo} is above severity_at_most {hi}"
                ));
            }
        }
        if let (Some(lo), Some(hi)) = (e.evacuate_at_least, e.evacuate_at_most) {
            if lo > hi {
                errs.push(format!(
                    "evacuate_at_least {lo} is above evacuate_at_most {hi}"
                ));
            }
        }
        if e.max_steps == 0 {
            errs.push("max_steps must be at least 1".into());
        }
        errs
    }
}

fn check_value(key: &str, kind: &FactKind, v: &FactValue) -> Option<String> {
    match (kind, v) {
        (FactKind::Bool, FactValue::Text(s)) if ["yes", "no", "unsure"].contains(&s.as_str()) => {
            None
        }
        (FactKind::Bool, _) => Some(format!("fact {key} is yes/no/unsure, got {v:?}")),
        (FactKind::Enum(vals), FactValue::Text(s)) if s == "unsure" || vals.contains(s) => None,
        (FactKind::Enum(vals), _) => Some(format!(
            "fact {key} must be one of {vals:?} or unsure, got {v:?}"
        )),
        (FactKind::Number { .. }, FactValue::Number(n)) if n.is_finite() => None,
        (FactKind::Number { .. }, FactValue::Text(s)) if s == "unsure" => None,
        (FactKind::Number { .. }, _) => {
            Some(format!("fact {key} is a number or unsure, got {v:?}"))
        }
    }
}

/// `"scene.safe" = "yes"` and `[facts.scene] safe = "yes"` both mean fact `scene.safe`.
fn flatten_facts(
    prefix: &str,
    table: &toml::Table,
    out: &mut BTreeMap<String, FactAnswers>,
) -> Result<(), String> {
    for (k, v) in table {
        let key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            toml::Value::Table(t) => flatten_facts(&key, t, out)?,
            toml::Value::Array(items) => {
                let vals = items
                    .iter()
                    .map(|i| FactValue::from_toml(&key, i))
                    .collect::<Result<Vec<_>, _>>()?;
                insert_fact(out, key, FactAnswers(vals))?;
            }
            other => {
                let val = FactValue::from_toml(&key, other)?;
                insert_fact(out, key, FactAnswers(vec![val]))?;
            }
        }
    }
    Ok(())
}

fn insert_fact(
    out: &mut BTreeMap<String, FactAnswers>,
    key: String,
    v: FactAnswers,
) -> Result<(), String> {
    if out.contains_key(&key) {
        return Err(format!("fact {key} is listed twice"));
    }
    out.insert(key, v);
    Ok(())
}
