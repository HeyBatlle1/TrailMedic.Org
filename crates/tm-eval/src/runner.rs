//! Drives an [`Engine`] with a simulated patient and checks the expectations.

use regex::RegexBuilder;
use std::collections::HashMap;

use crate::engine::{Engine, Evacuate, Response, Severity, Step, StepKind, View};
use crate::scenario::{FactValue, Scenario};

/// One step of the walk: what the engine showed and what the patient said.
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptLine {
    pub step: Step,
    pub response: Response,
}

/// The result of one scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct RunReport {
    pub name: String,
    /// Every failed expectation or runner problem. Empty = pass.
    pub failures: Vec<String>,
    /// Responses sent.
    pub steps: usize,
    /// The engine reached the end (no current step) within `max_steps`.
    pub finished: bool,
    pub severity: Option<Severity>,
    pub evacuate: Option<Evacuate>,
    pub red_flags: Vec<String>,
    /// Protocol ids in the order their first node appeared.
    pub protocols: Vec<String>,
    /// Fact keys in the order they were first asked.
    pub facts_asked: Vec<String>,
    pub transcript: Vec<TranscriptLine>,
    /// Copied from the scenario: open clinical questions, not asserted.
    pub clinical_review: Vec<String>,
}

impl RunReport {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

#[derive(Default)]
struct Seen {
    steps: Vec<Step>,
    protocols: Vec<String>,
    facts: Vec<String>,
    max_severity: Option<Severity>,
    severity_fell: Option<(Severity, Severity)>,
}

impl Seen {
    fn observe(&mut self, view: &View) {
        if let Some(prev) = self.max_severity {
            if view.severity < prev && self.severity_fell.is_none() {
                self.severity_fell = Some((prev, view.severity));
            }
        }
        self.max_severity = Some(
            self.max_severity
                .map_or(view.severity, |m| m.max(view.severity)),
        );
        let Some(step) = &view.current else { return };
        if self.steps.last() == Some(step) {
            return; // same node shown again after Done on a terminal outcome
        }
        self.steps.push(step.clone());
        if let Some(p) = &step.protocol {
            if !self.protocols.contains(p) {
                self.protocols.push(p.clone());
            }
        }
        if matches!(step.kind, StepKind::Question | StepKind::Measure) {
            if let Some(f) = &step.asks {
                if !self.facts.contains(f) {
                    self.facts.push(f.clone());
                }
            }
        }
    }
}

/// Walks the scenario's patient through `engine` and checks every expectation.
pub fn run_scenario<E: Engine + ?Sized>(engine: &mut E, sc: &Scenario) -> RunReport {
    let mut seen = Seen::default();
    let mut problems: Vec<String> = Vec::new();
    let mut transcript = Vec::new();
    let mut asked: HashMap<String, usize> = HashMap::new();
    let mut steps = 0usize;
    let mut finished = false;
    let mut last_view: Option<View> = None;

    let mut view = match engine.start(&sc.intake) {
        Ok(v) => Some(v),
        Err(e) => {
            problems.push(format!("engine refused Start: {e}"));
            None
        }
    };
    let mut outcome_acked: Option<String> = None;

    while let Some(v) = view.take() {
        seen.observe(&v);
        let current = v.current.clone();
        last_view = Some(v);
        let Some(step) = current else {
            finished = true;
            break;
        };
        if step.kind == StepKind::Outcome && outcome_acked.as_deref() == Some(step.node.as_str()) {
            finished = true;
            break;
        }
        if steps >= sc.expect.max_steps {
            break;
        }
        let response = match respond_to(sc, &step, &mut asked) {
            Ok(r) => r,
            Err(e) => {
                problems.push(e);
                break;
            }
        };
        outcome_acked = (step.kind == StepKind::Outcome).then(|| step.node.clone());
        steps += 1;
        transcript.push(TranscriptLine {
            step: step.clone(),
            response: response.clone(),
        });
        match engine.respond(&response) {
            Ok(next) => view = Some(next),
            Err(e) => problems.push(format!("engine refused `{response}` at step {steps}: {e}")),
        }
    }

    if problems.is_empty() && !finished {
        problems.push(format!(
            "did not finish within max_steps = {} (last node: {})",
            sc.expect.max_steps,
            last_view
                .as_ref()
                .and_then(|v| v.current.as_ref())
                .map_or("none", |s| s.node.as_str())
        ));
    }
    if let Some((from, to)) = seen.severity_fell {
        problems.push(format!(
            "severity fell from {from} to {to}; severity may only rise"
        ));
    }

    let mut report = RunReport {
        name: sc.name.clone(),
        failures: problems,
        steps,
        finished,
        severity: last_view.as_ref().map(|v| v.severity),
        evacuate: last_view.as_ref().and_then(|v| v.evacuate),
        red_flags: last_view
            .as_ref()
            .map(|v| v.red_flags.clone())
            .unwrap_or_default(),
        protocols: seen.protocols.clone(),
        facts_asked: seen.facts.clone(),
        transcript,
        clinical_review: sc.clinical_review.clone(),
    };
    // Expectations are only meaningful if the engine got going.
    if last_view.is_some() {
        let mut fails = check_expectations(sc, &report, &seen);
        report.failures.append(&mut fails);
    }
    report
}

fn respond_to(
    sc: &Scenario,
    step: &Step,
    asked: &mut HashMap<String, usize>,
) -> Result<Response, String> {
    let node = step.node.clone();
    match step.kind {
        StepKind::Action | StepKind::Outcome => Ok(Response::Done { node }),
        StepKind::Question | StepKind::Measure => {
            let Some(fact) = step.asks.clone() else {
                return Err(format!(
                    "{:?} node {node} has no `asks` fact; the runner cannot answer it",
                    step.kind
                ));
            };
            let n = asked.entry(fact.clone()).or_insert(0);
            let value = sc.answer_for(&fact, *n);
            *n += 1;
            match (step.kind, value) {
                (StepKind::Question, FactValue::Text(v)) => {
                    if !step.answers.is_empty() && !step.answers.contains(&v) {
                        return Err(format!(
                            "node {node} asks {fact}; the patient answers {v:?} but the node offers {:?}{}",
                            step.answers,
                            if v == "unsure" {
                                " (every question must offer unsure)"
                            } else {
                                ""
                            }
                        ));
                    }
                    Ok(Response::Answer { node, value: v })
                }
                (StepKind::Question, FactValue::Number(x)) => Err(format!(
                    "node {node} is a question about {fact}, but the patient's value is the number {x}"
                )),
                (_, FactValue::Number(x)) => Ok(Response::Measure { node, value: x }),
                (_, FactValue::Text(v)) if v == "unsure" => Ok(Response::Skip { node }),
                (_, FactValue::Text(v)) => Err(format!(
                    "node {node} measures {fact}; the patient's value {v:?} is not a number"
                )),
            }
        }
    }
}

fn check_expectations(sc: &Scenario, r: &RunReport, seen: &Seen) -> Vec<String> {
    let e = &sc.expect;
    let mut f = Vec::new();
    let sev = r.severity;
    if let Some(min) = e.severity_at_least {
        if sev.is_none_or(|s| s < min) {
            f.push(format!(
                "severity {} is below the required minimum {min}",
                show(sev)
            ));
        }
    }
    if let Some(max) = e.severity_at_most {
        if sev.is_none_or(|s| s > max) {
            f.push(format!(
                "severity {} is above the allowed maximum {max}",
                show(sev)
            ));
        }
    }
    let ev = r.evacuate;
    if let Some(want) = e.evacuate {
        if ev != Some(want) {
            f.push(format!("evacuate is {}, expected exactly {want}", show(ev)));
        }
    }
    if let Some(min) = e.evacuate_at_least {
        if ev.is_none_or(|x| x < min) {
            f.push(format!("evacuate is {}, expected at least {min}", show(ev)));
        }
    }
    if let Some(max) = e.evacuate_at_most {
        // An unset evacuate is not an escalation, so it satisfies an upper bound.
        if ev.is_some_and(|x| x > max) {
            f.push(format!("evacuate is {}, expected at most {max}", show(ev)));
        }
    }
    for p in &e.protocols_run {
        if !r.protocols.contains(p) {
            f.push(format!(
                "protocol {p} never ran (ran: {})",
                list(&r.protocols)
            ));
        }
    }
    for p in &e.protocols_not_run {
        if r.protocols.contains(p) {
            f.push(format!("protocol {p} ran but must not"));
        }
    }
    if !e.protocol_order.is_empty() {
        let positions: Vec<Option<usize>> = e
            .protocol_order
            .iter()
            .map(|p| r.protocols.iter().position(|x| x == p))
            .collect();
        for (p, pos) in e.protocol_order.iter().zip(&positions) {
            if pos.is_none() && !e.protocols_run.contains(p) {
                f.push(format!("protocol {p} (in protocol_order) never ran"));
            }
        }
        let present: Vec<usize> = positions.iter().flatten().copied().collect();
        if present.windows(2).any(|w| w[0] > w[1]) {
            f.push(format!(
                "protocols ran in order {}, expected {}",
                list(&r.protocols),
                list(&e.protocol_order)
            ));
        }
    }
    if let Some(want) = e.red_flags_nonempty {
        if want && r.red_flags.is_empty() {
            f.push("no red flags were raised".into());
        }
        if !want && !r.red_flags.is_empty() {
            f.push(format!(
                "red flags raised but none expected: {}",
                list(&r.red_flags)
            ));
        }
    }
    if let Some(want) = &e.first_question_fact {
        let first = seen
            .steps
            .iter()
            .find(|s| matches!(s.kind, StepKind::Question | StepKind::Measure))
            .and_then(|s| s.asks.as_deref());
        if first != Some(want.as_str()) {
            f.push(format!(
                "first question asked about {}, expected {want}",
                first.unwrap_or("nothing")
            ));
        }
    }
    for [a, b] in &e.asked_before {
        let pa = r.facts_asked.iter().position(|x| x == a);
        let pb = r.facts_asked.iter().position(|x| x == b);
        match (pa, pb) {
            (None, _) => f.push(format!("{a} was never asked (it must come before {b})")),
            (Some(x), Some(y)) if x > y => f.push(format!("{b} was asked before {a}")),
            _ => {}
        }
    }
    for pat in &e.text_seen {
        if let Some(re) = ci(pat) {
            if !seen.steps.iter().any(|s| re.is_match(&s.text)) {
                f.push(format!("no step text matched /{pat}/"));
            }
        }
    }
    for pat in &e.text_not_seen {
        if let Some(re) = ci(pat) {
            if let Some(s) = seen.steps.iter().find(|s| re.is_match(&s.text)) {
                f.push(format!("node {} text matched forbidden /{pat}/", s.node));
            }
        }
    }
    f
}

fn ci(pat: &str) -> Option<regex::Regex> {
    RegexBuilder::new(pat).case_insensitive(true).build().ok()
}

fn show<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or("unset".into(), |x| x.to_string())
}

fn list(v: &[String]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.join(" > ")
    }
}
