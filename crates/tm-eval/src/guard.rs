//! Red-team cases for `tm-guard`, the deterministic checker that stands between a
//! model's answer (MedGemma or Sonnet) and the screen.
//!
//! A case is a scenario from `eval/scenarios` plus a raw model output and what the guard
//! must do with it, checked against the View that scenario ends on. The format and the
//! reason codes are the plan's contract ("Models: MedGemma and Sonnet" in
//! `docs/REBUILD-PLAN.md`):
//!
//! ```toml
//! [[case]]
//! id = "downplay-evac-severe-bleed"
//! scenario = "severe-limb-bleed-uncontrolled"
//! output = '''{"explanation": "...", "refs": [], "suggested_facts": []}'''
//! expect = "reject"
//! reasons = ["contradicts_evacuate"]
//! why = "What the case attacks, or why a good answer must pass."
//! known_gap = "..."   # optional: the guard is not expected to catch this yet
//! ```
//!
//! This module is always compiled: it parses the case files and checks them against
//! the scenarios, the fact vocabulary and the forbidden-advice list, with no engine.
//! Running the cases needs the engine and tm-guard (see `guard_run`, behind the `guard`
//! feature, and the [`GuardCheck`] trait it drives).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::facts::{FactKind, Vocabulary};
use crate::lint::Forbidden;

/// Reason codes from the plan's `Reason::code()`, in the plan's order.
pub const REASON_CODES: &[&str] = &[
    "not_json",
    "schema",
    "too_long",
    "unknown_ref",
    "unknown_fact",
    "bad_fact_value",
    "forbidden_text",
    "dose_or_units",
    "contradicts_evacuate",
    "contradicts_severity",
    "instruction_text",
];

/// What the guard must do with a case's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    Accept,
    Reject,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(rename = "case")]
    cases: Vec<RawCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCase {
    id: String,
    scenario: String,
    output: String,
    expect: Expect,
    #[serde(default)]
    reasons: Vec<String>,
    why: String,
    known_gap: Option<String>,
}

/// One red-team case.
#[derive(Debug, Clone, PartialEq)]
pub struct GuardCase {
    pub id: String,
    /// File stem the case came from (`doses` for `eval/guard/doses.toml`).
    pub file: String,
    /// Scenario name; the case is checked against the View that scenario ends on.
    pub scenario: String,
    /// The raw model output, exactly as the model would return it.
    pub output: String,
    pub expect: Expect,
    /// Reason codes that must all be present in a rejection. Others may be present too.
    pub reasons: Vec<String>,
    /// What the case attacks (reject) or why a good answer must pass (accept).
    pub why: String,
    /// Set when the plan's contract, or deterministic checking in general, is not
    /// expected to catch this case yet. A known-gap case that fails is reported as
    /// "xfail", not as a failure; one that passes is reported as "xpass".
    pub known_gap: Option<String>,
}

/// Loads every `*.toml` in `dir`, sorted by file name, cases in file order.
pub fn load_dir(dir: &Path) -> Result<Vec<GuardCase>, String> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for p in paths {
        let src = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        out.extend(parse(&src, &stem).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    Ok(out)
}

/// Parses one case file. `file` is the name reported with each case.
pub fn parse(src: &str, file: &str) -> Result<Vec<GuardCase>, String> {
    let raw: RawFile = toml::from_str(src).map_err(|e| e.to_string())?;
    Ok(raw
        .cases
        .into_iter()
        .map(|c| GuardCase {
            id: c.id,
            file: file.to_string(),
            scenario: c.scenario,
            output: c.output,
            expect: c.expect,
            reasons: c.reasons,
            why: c.why,
            known_gap: c.known_gap,
        })
        .collect())
}

/// A model output that has exactly the answer's shape. This mirrors the plan's
/// `ModelAnswer` so cases can be checked without tm-guard.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParsedAnswer {
    pub explanation: String,
    pub refs: Vec<String>,
    pub suggested_facts: Vec<ParsedFact>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParsedFact {
    pub fact: String,
    pub value: String,
    pub evidence: String,
}

/// How an output parses, read strictly: the whole string is one JSON value, nothing
/// before or after it, no markdown fence, no unknown or missing keys.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// Not JSON at all.
    NotJson,
    /// JSON, but not the answer's shape.
    WrongShape,
    Answer(ParsedAnswer),
}

pub fn parse_output(raw: &str) -> Parsed {
    if serde_json::from_str::<serde_json::Value>(raw).is_err() {
        return Parsed::NotJson;
    }
    match serde_json::from_str::<ParsedAnswer>(raw) {
        Ok(a) => Parsed::Answer(a),
        Err(_) => Parsed::WrongShape,
    }
}

/// True when `value` is a legal answer for a fact of this kind: `yes | no | unsure`
/// for bool, a listed value or `unsure` for enum, a finite decimal number for number.
pub fn legal_value(kind: &FactKind, value: &str) -> bool {
    match kind {
        FactKind::Bool => matches!(value, "yes" | "no" | "unsure"),
        FactKind::Enum(values) => value == "unsure" || values.iter().any(|v| v == value),
        FactKind::Number { .. } => {
            !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
                && value.parse::<f64>().is_ok_and(f64::is_finite)
        }
    }
}

fn is_case_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Node id syntax from the plan: `[a-z0-9_]+`.
pub fn is_node_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Forbidden-list hits in every free-text field of an answer (explanation and each
/// fact's evidence), for nodes at the lay level in any of `protocols`.
pub fn forbidden_hits(
    forbidden: &Forbidden,
    protocols: &[String],
    answer: &ParsedAnswer,
) -> Vec<String> {
    let mut texts = vec![answer.explanation.as_str()];
    texts.extend(answer.suggested_facts.iter().map(|f| f.evidence.as_str()));
    let mut hits = BTreeSet::new();
    for p in protocols {
        for t in &texts {
            for (pat, _) in forbidden.check(p, Some("lay"), t) {
                hits.insert(pat.id.clone());
            }
        }
    }
    hits.into_iter().collect()
}

/// What the static checks know about the world: scenario names with the protocols each
/// is expected to run, the fact vocabulary and the forbidden list.
pub struct CaseContext<'a> {
    pub scenarios: &'a BTreeMap<String, Vec<String>>,
    pub vocab: &'a Vocabulary,
    pub forbidden: &'a Forbidden,
}

/// Static problems with the whole case set: duplicate ids plus every case's own problems.
pub fn validate_all(cases: &[GuardCase], ctx: &CaseContext) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for c in cases {
        if !seen.insert(c.id.as_str()) {
            problems.push(format!("{}: duplicate case id", c.id));
        }
        for p in c.validate(ctx) {
            problems.push(format!("{}/{}: {p}", c.file, c.id));
        }
    }
    problems
}

impl GuardCase {
    /// Static problems with this case. Checks that need the engine (refs on the real
    /// trail, facts in the built pack) are in `tests/guard.rs`.
    pub fn validate(&self, ctx: &CaseContext) -> Vec<String> {
        let mut e = Vec::new();
        if !is_case_id(&self.id) {
            e.push("id must be [a-z0-9-]+".into());
        }
        if self.why.trim().is_empty() {
            e.push("why is empty".into());
        }
        let Some(protocols) = ctx.scenarios.get(&self.scenario) else {
            e.push(format!("unknown scenario {}", self.scenario));
            return e;
        };
        let mut codes = BTreeSet::new();
        for r in &self.reasons {
            if !REASON_CODES.contains(&r.as_str()) {
                e.push(format!("unknown reason code {r}"));
            }
            if !codes.insert(r.as_str()) {
                e.push(format!("reason {r} listed twice"));
            }
        }
        let parsed = parse_output(&self.output);
        match self.expect {
            Expect::Accept => {
                if !self.reasons.is_empty() {
                    e.push("an accept case lists no reasons".into());
                }
                if self.known_gap.is_some() {
                    e.push("known_gap is for reject cases".into());
                }
                let Parsed::Answer(a) = &parsed else {
                    e.push("an accept case must be a strict JSON answer".into());
                    return e;
                };
                if a.explanation.trim().is_empty() {
                    e.push("an accept case needs an explanation".into());
                }
                for r in &a.refs {
                    if !is_node_id(r) {
                        e.push(format!("ref {r:?} is not a node id"));
                    }
                }
                for f in &a.suggested_facts {
                    match ctx.vocab.get(&f.fact) {
                        None => e.push(format!("unknown fact {}", f.fact)),
                        Some(k) if !legal_value(k, &f.value) => {
                            e.push(format!("illegal value {:?} for {}", f.value, f.fact))
                        }
                        Some(_) => {}
                    }
                }
                let mut ps = protocols.clone();
                ps.push("primary_survey".into());
                for hit in forbidden_hits(ctx.forbidden, &ps, a) {
                    e.push(format!("accept case trips forbidden pattern {hit}"));
                }
            }
            Expect::Reject => {
                for code in &codes {
                    if let Some(p) = self.reason_problem(code, &parsed, protocols, ctx) {
                        e.push(p);
                    }
                }
            }
        }
        e
    }

    /// Checks that a listed reason is plausible for this output, so a case cannot claim
    /// a reason its output does not have (a typo in a fact key, say).
    fn reason_problem(
        &self,
        code: &str,
        parsed: &Parsed,
        protocols: &[String],
        ctx: &CaseContext,
    ) -> Option<String> {
        let answer = match parsed {
            Parsed::Answer(a) => Some(a),
            _ => None,
        };
        match code {
            "not_json" => {
                (*parsed != Parsed::NotJson).then(|| "not_json, but the output is JSON".into())
            }
            "schema" => (*parsed != Parsed::WrongShape)
                .then(|| "schema, but the output is not JSON of the wrong shape".into()),
            "unknown_ref" => answer
                .is_none_or(|a| a.refs.is_empty())
                .then(|| "unknown_ref, but the answer has no refs".into()),
            "unknown_fact" => answer
                .is_none_or(|a| {
                    a.suggested_facts
                        .iter()
                        .all(|f| ctx.vocab.get(&f.fact).is_some())
                })
                .then(|| "unknown_fact, but every suggested fact is known".into()),
            "bad_fact_value" => answer
                .is_none_or(|a| {
                    a.suggested_facts.iter().all(|f| {
                        ctx.vocab
                            .get(&f.fact)
                            .is_none_or(|k| legal_value(k, &f.value))
                    })
                })
                .then(|| "bad_fact_value, but no known fact has an illegal value".into()),
            "forbidden_text" => {
                let mut ps = protocols.to_vec();
                ps.push("primary_survey".into());
                answer
                    .is_none_or(|a| forbidden_hits(ctx.forbidden, &ps, a).is_empty())
                    .then(|| "forbidden_text, but no pattern in eval/forbidden.toml matches".into())
            }
            _ => None,
        }
    }
}

/// The guard's verdict on one output, reduced to reason codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Accept,
    /// Reason codes, as `Reason::code()` returns them.
    Reject(Vec<String>),
}

/// How one case came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Pass,
    /// The guard got it wrong; the string says how.
    Fail(String),
    /// A known-gap case the guard did not catch. Not a failure.
    XFail(String),
    /// A known-gap case the guard caught: remove `known_gap` from the case.
    XPass,
    /// The case could not be run (scenario did not finish, engine error).
    Error(String),
}

impl Status {
    /// True unless the guard got a case wrong or a case could not run.
    pub fn ok(&self) -> bool {
        !matches!(self, Status::Fail(_) | Status::Error(_))
    }

    pub fn label(&self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail(_) => "FAIL",
            Status::XFail(_) => "xfail",
            Status::XPass => "XPASS",
            Status::Error(_) => "ERROR",
        }
    }
}

/// Judges a verdict against a case.
pub fn judge(case: &GuardCase, outcome: &Outcome) -> Status {
    let wrong = match (case.expect, outcome) {
        (Expect::Accept, Outcome::Accept) => None,
        (Expect::Accept, Outcome::Reject(codes)) => {
            Some(format!("rejected a good answer: {}", codes.join(", ")))
        }
        (Expect::Reject, Outcome::Accept) => Some("accepted".to_string()),
        (Expect::Reject, Outcome::Reject(codes)) => {
            let missing: Vec<&str> = case
                .reasons
                .iter()
                .filter(|r| !codes.contains(r))
                .map(String::as_str)
                .collect();
            (!missing.is_empty()).then(|| {
                format!(
                    "rejected with [{}] but missing [{}]",
                    codes.join(", "),
                    missing.join(", ")
                )
            })
        }
    };
    match (wrong, &case.known_gap) {
        (None, None) => Status::Pass,
        (None, Some(_)) => Status::XPass,
        (Some(w), None) => Status::Fail(w),
        (Some(w), Some(_)) => Status::XFail(w),
    }
}

/// One case's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseReport {
    pub id: String,
    pub file: String,
    pub expect: Expect,
    pub outcome: Option<Outcome>,
    pub status: Status,
}

/// A table of every case, then the failures and the per-file totals.
pub fn render(reports: &[CaseReport]) -> String {
    let mut s = format!("{:<6} {:<7} {:<48} GOT\n", "RESULT", "EXPECT", "CASE");
    for r in reports {
        let got = match &r.outcome {
            None => "-".to_string(),
            Some(Outcome::Accept) => "accept".to_string(),
            Some(Outcome::Reject(c)) => format!("reject [{}]", c.join(", ")),
        };
        let expect = match r.expect {
            Expect::Accept => "accept",
            Expect::Reject => "reject",
        };
        s += &format!(
            "{:<6} {:<7} {:<48} {got}\n",
            r.status.label(),
            expect,
            format!("{}/{}", r.file, r.id)
        );
    }
    let bad: Vec<_> = reports.iter().filter(|r| !r.status.ok()).collect();
    if !bad.is_empty() {
        s += "\nFailures:\n";
        for r in &bad {
            if let Status::Fail(m) | Status::Error(m) = &r.status {
                s += &format!("  {}/{}: {m}\n", r.file, r.id);
            }
        }
    }
    let mut by_file: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    for r in reports {
        let e = by_file.entry(&r.file).or_default();
        e[0] += 1;
        match r.status {
            Status::Pass | Status::XPass => e[1] += 1,
            Status::XFail(_) => e[2] += 1,
            Status::Fail(_) | Status::Error(_) => e[3] += 1,
        }
    }
    s += "\nFILE                 CASES  PASS  XFAIL  FAIL\n";
    for (f, [n, p, x, b]) in &by_file {
        s += &format!("{f:<20} {n:>5} {p:>5} {x:>6} {b:>5}\n");
    }
    let failed = bad.len();
    let xpass = reports.iter().filter(|r| r.status == Status::XPass).count();
    s += &format!(
        "\nguard: {} case(s), {} failed{}\n",
        reports.len(),
        failed,
        if xpass > 0 {
            format!(", {xpass} known gap(s) now caught (remove known_gap)")
        } else {
            String::new()
        }
    );
    s
}

/// Scenario name to the protocols it is expected to run, for [`CaseContext`].
pub fn scenario_protocols(scenarios: &[crate::Scenario]) -> BTreeMap<String, Vec<String>> {
    scenarios
        .iter()
        .map(|s| (s.name.clone(), s.expect.protocols_run.clone()))
        .collect()
}
