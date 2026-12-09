//! A tiny in-memory engine used to test the runner, and a reference for how an engine
//! is expected to behave toward tm-eval. It is NOT medical content: the demo pack's
//! wording exists only to exercise the runner.
//!
//! Behaviour it shares with the plan: the primary survey always runs first; protocols
//! are queued by intake tags or by answers (`add_protocol`) and run by priority then
//! id; severity only rises; an outcome ends its protocol and the next one starts; when
//! nothing is left, `current` is `None`.

use std::collections::BTreeMap;

use crate::engine::{Engine, EngineFailure, Evacuate, Response, Severity, Step, StepKind, View};
use crate::scenario::Intake;

#[derive(Debug, Clone, Default)]
pub struct MockAnswer {
    pub value: String,
    pub next: String,
    pub severity: Option<Severity>,
    pub red_flag: Option<String>,
    pub add_protocol: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MockRange {
    /// Inclusive upper bound; `None` = anything.
    pub max: Option<f64>,
    pub next: String,
    pub severity: Option<Severity>,
}

#[derive(Debug, Clone)]
pub struct MockNode {
    pub id: String,
    pub protocol: String,
    pub kind: StepKind,
    pub asks: Option<String>,
    pub text: String,
    pub answers: Vec<MockAnswer>,
    pub ranges: Vec<MockRange>,
    /// For a Skip on a measure: where to go (should be the worse branch).
    pub skip_next: Option<String>,
    /// For actions.
    pub next: Option<String>,
    /// For outcomes.
    pub evacuate: Option<Evacuate>,
}

#[derive(Debug, Clone)]
pub struct MockProtocol {
    pub id: String,
    pub entry: String,
    pub priority: u32,
    pub triggers: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MockEngine {
    pub protocols: Vec<MockProtocol>,
    pub nodes: BTreeMap<String, MockNode>,
    /// If set, responding to this node fails (to test error reporting).
    pub fail_at: Option<String>,
    queue: Vec<String>,
    started: Vec<String>,
    current: Option<String>,
    severity: Option<Severity>,
    evacuate: Option<Evacuate>,
    red_flags: Vec<String>,
}

impl MockEngine {
    pub fn new(protocols: Vec<MockProtocol>, nodes: Vec<MockNode>) -> Self {
        MockEngine {
            protocols,
            nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
            ..Default::default()
        }
    }

    fn view(&self) -> View {
        View {
            severity: self.severity.unwrap_or(Severity::Minor),
            evacuate: self.evacuate,
            red_flags: self.red_flags.clone(),
            current: self.current.as_ref().map(|id| {
                let n = &self.nodes[id];
                Step {
                    node: n.id.clone(),
                    kind: n.kind,
                    protocol: Some(n.protocol.clone()),
                    asks: n.asks.clone(),
                    answers: n.answers.iter().map(|a| a.value.clone()).collect(),
                    unit: None,
                    text: n.text.clone(),
                }
            }),
        }
    }

    fn raise(&mut self, s: Option<Severity>) {
        if let Some(s) = s {
            self.severity = Some(self.severity.map_or(s, |c| c.max(s)));
        }
    }

    fn enqueue(&mut self, protocol: &str) {
        if !self.started.iter().any(|p| p == protocol) && !self.queue.iter().any(|p| p == protocol)
        {
            self.queue.push(protocol.to_string());
        }
    }

    fn next_protocol(&mut self) {
        let prio = |id: &String| {
            self.protocols
                .iter()
                .find(|p| &p.id == id)
                .map_or(u32::MAX, |p| p.priority)
        };
        let mut q = std::mem::take(&mut self.queue);
        q.sort_by(|a, b| prio(a).cmp(&prio(b)).then(a.cmp(b)));
        self.queue = q;
        if self.queue.is_empty() {
            self.current = None;
            return;
        }
        let id = self.queue.remove(0);
        self.started.push(id.clone());
        self.current = self
            .protocols
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.entry.clone());
    }

    fn goto(&mut self, next: &str) -> Result<(), EngineFailure> {
        if !self.nodes.contains_key(next) {
            return Err(EngineFailure(format!("no node {next}")));
        }
        self.current = Some(next.to_string());
        Ok(())
    }
}

impl Engine for MockEngine {
    fn start(&mut self, intake: &Intake) -> Result<View, EngineFailure> {
        self.queue.clear();
        self.started.clear();
        self.severity = None;
        self.evacuate = None;
        self.red_flags.clear();
        self.enqueue("primary_survey");
        let triggered: Vec<String> = self
            .protocols
            .iter()
            .filter(|p| p.triggers.iter().any(|t| intake.tags.contains(t)))
            .map(|p| p.id.clone())
            .collect();
        for p in triggered {
            self.enqueue(&p);
        }
        self.next_protocol();
        Ok(self.view())
    }

    fn respond(&mut self, response: &Response) -> Result<View, EngineFailure> {
        let Some(cur) = self.current.clone() else {
            return Err(EngineFailure("session already finished".into()));
        };
        let node_of = |r: &Response| match r {
            Response::Answer { node, .. }
            | Response::Measure { node, .. }
            | Response::Done { node }
            | Response::Skip { node } => node.clone(),
        };
        if node_of(response) != cur {
            return Err(EngineFailure(format!(
                "event for {}, but current is {cur}",
                node_of(response)
            )));
        }
        if self.fail_at.as_deref() == Some(cur.as_str()) {
            return Err(EngineFailure(format!("mock failure at {cur}")));
        }
        let node = self.nodes[&cur].clone();
        match (node.kind, response) {
            (StepKind::Question, Response::Answer { value, .. }) => {
                let a = node
                    .answers
                    .iter()
                    .find(|a| &a.value == value)
                    .ok_or_else(|| EngineFailure(format!("{cur} has no answer {value}")))?
                    .clone();
                self.raise(a.severity);
                if let Some(f) = a.red_flag {
                    self.red_flags.push(f);
                }
                if let Some(p) = a.add_protocol {
                    self.enqueue(&p);
                }
                self.goto(&a.next)?;
            }
            (StepKind::Measure, Response::Measure { value, .. }) => {
                let r = node
                    .ranges
                    .iter()
                    .find(|r| r.max.is_none_or(|m| *value <= m))
                    .ok_or_else(|| EngineFailure(format!("{cur}: no range for {value}")))?
                    .clone();
                self.raise(r.severity);
                self.goto(&r.next)?;
            }
            (StepKind::Measure, Response::Skip { .. }) => {
                let worst = node.ranges.iter().max_by_key(|r| r.severity).cloned();
                if let Some(r) = &worst {
                    self.raise(r.severity);
                }
                let next = node.skip_next.or(worst.map(|r| r.next)).unwrap_or_default();
                self.goto(&next)?;
            }
            (StepKind::Action, Response::Done { .. }) => {
                let next = node.next.clone().unwrap_or_default();
                self.goto(&next)?;
            }
            (StepKind::Outcome, Response::Done { .. }) => {
                if let Some(e) = node.evacuate {
                    self.evacuate = Some(self.evacuate.map_or(e, |c| c.max(e)));
                }
                self.next_protocol();
            }
            (k, r) => return Err(EngineFailure(format!("{r:?} does not fit a {k:?} node"))),
        }
        Ok(self.view())
    }
}

// ---- demo pack builders -------------------------------------------------------------

fn bool_q(id: &str, protocol: &str, asks: &str, text: &str, answers: Vec<MockAnswer>) -> MockNode {
    MockNode {
        id: id.into(),
        protocol: protocol.into(),
        kind: StepKind::Question,
        asks: Some(asks.into()),
        text: text.into(),
        answers,
        ranges: vec![],
        skip_next: None,
        next: None,
        evacuate: None,
    }
}

fn ans(value: &str, next: &str) -> MockAnswer {
    MockAnswer {
        value: value.into(),
        next: next.into(),
        ..Default::default()
    }
}

fn worse(
    value: &str,
    next: &str,
    sev: Severity,
    flag: Option<&str>,
    add: Option<&str>,
) -> MockAnswer {
    MockAnswer {
        value: value.into(),
        next: next.into(),
        severity: Some(sev),
        red_flag: flag.map(str::to_string),
        add_protocol: add.map(str::to_string),
    }
}

fn action(id: &str, protocol: &str, text: &str, next: &str) -> MockNode {
    MockNode {
        id: id.into(),
        protocol: protocol.into(),
        kind: StepKind::Action,
        asks: None,
        text: text.into(),
        answers: vec![],
        ranges: vec![],
        skip_next: None,
        next: Some(next.into()),
        evacuate: None,
    }
}

fn outcome(id: &str, protocol: &str, text: &str, evac: Evacuate) -> MockNode {
    MockNode {
        id: id.into(),
        protocol: protocol.into(),
        kind: StepKind::Outcome,
        asks: None,
        text: text.into(),
        answers: vec![],
        ranges: vec![],
        skip_next: None,
        next: None,
        evacuate: Some(evac),
    }
}

/// A small demo pack: primary_survey, unresponsive, hemorrhage, fracture.
/// Every question offers `unsure`, routed to the worse branch.
pub fn demo() -> MockEngine {
    use Severity::*;
    let ps = "primary_survey";
    let un = "unresponsive";
    let hem = "hemorrhage";
    let fx = "fracture";
    let protocols = vec![
        MockProtocol {
            id: ps.into(),
            entry: "ps_scene".into(),
            priority: 0,
            triggers: vec![],
        },
        MockProtocol {
            id: un.into(),
            entry: "un_rate".into(),
            priority: 5,
            triggers: vec![],
        },
        MockProtocol {
            id: hem.into(),
            entry: "hem_pressure".into(),
            priority: 10,
            triggers: vec!["injury:bleeding".into()],
        },
        MockProtocol {
            id: fx.into(),
            entry: "fx_open".into(),
            priority: 30,
            triggers: vec!["injury:fracture".into()],
        },
    ];
    let flag_ub = Some("Not breathing normally");
    let flag_bleed = Some("Life-threatening bleeding");
    let nodes = vec![
        bool_q(
            "ps_scene",
            ps,
            "scene.safe",
            "Is it safe for you to reach them?",
            vec![
                ans("yes", "ps_resp"),
                worse("no", "ps_unsafe", Serious, Some("Scene not safe"), None),
                worse("unsure", "ps_unsafe", Serious, Some("Scene not safe"), None),
            ],
        ),
        outcome(
            "ps_unsafe",
            ps,
            "Stay back and call for help.",
            Evacuate::Now,
        ),
        bool_q(
            "ps_resp",
            ps,
            "responsive",
            "Do they respond to your voice or touch?",
            vec![
                ans("yes", "ps_bleed"),
                worse("no", "ps_breath", Serious, None, Some(un)),
                worse("unsure", "ps_breath", Serious, None, Some(un)),
            ],
        ),
        bool_q(
            "ps_breath",
            ps,
            "breathing.normal",
            "Are they breathing normally?",
            vec![
                ans("yes", "ps_bleed"),
                worse("no", "ps_bleed", Critical, flag_ub, None),
                worse("unsure", "ps_bleed", Critical, flag_ub, None),
            ],
        ),
        bool_q(
            "ps_bleed",
            ps,
            "bleeding.severe",
            "Is blood spurting or pouring?",
            vec![
                ans("no", "ps_out"),
                worse("yes", "ps_out", Critical, flag_bleed, Some(hem)),
                worse("unsure", "ps_out", Critical, flag_bleed, Some(hem)),
            ],
        ),
        outcome("ps_out", ps, "Primary survey done.", Evacuate::None),
        MockNode {
            id: "un_rate".into(),
            protocol: un.into(),
            kind: StepKind::Measure,
            asks: Some("breathing.rate".into()),
            text: "Count breaths for 30 seconds and double it.".into(),
            answers: vec![],
            ranges: vec![
                MockRange {
                    max: Some(8.0),
                    next: "un_cpr".into(),
                    severity: Some(Critical),
                },
                MockRange {
                    max: None,
                    next: "un_side".into(),
                    severity: Some(Serious),
                },
            ],
            skip_next: Some("un_cpr".into()),
            next: None,
            evacuate: None,
        },
        action(
            "un_cpr",
            un,
            "Start CPR: push hard and fast in the centre of the chest.",
            "un_out",
        ),
        action("un_side", un, "Roll them onto their side.", "un_out"),
        outcome("un_out", un, "Get help now.", Evacuate::Now),
        action(
            "hem_pressure",
            hem,
            "Press hard on the wound.",
            "hem_controlled",
        ),
        bool_q(
            "hem_controlled",
            hem,
            "bleeding.controlled",
            "Has the bleeding stopped?",
            vec![
                ans("yes", "hem_soon"),
                worse("no", "hem_tq", Critical, None, None),
                worse("unsure", "hem_tq", Critical, None, None),
            ],
        ),
        action(
            "hem_tq",
            hem,
            "Apply a tourniquet high and tight.",
            "hem_recheck",
        ),
        bool_q(
            "hem_recheck",
            hem,
            "bleeding.controlled",
            "Has the bleeding stopped now?",
            vec![
                ans("yes", "hem_now"),
                worse(
                    "no",
                    "hem_now",
                    Critical,
                    Some("Bleeding not controlled"),
                    None,
                ),
                worse(
                    "unsure",
                    "hem_now",
                    Critical,
                    Some("Bleeding not controlled"),
                    None,
                ),
            ],
        ),
        outcome("hem_soon", hem, "Get them to care soon.", Evacuate::Soon),
        outcome("hem_now", hem, "Get them to care now.", Evacuate::Now),
        bool_q(
            "fx_open",
            fx,
            "fracture.open",
            "Is bone showing or is there a wound over the injury?",
            vec![
                ans("no", "fx_out"),
                worse("yes", "fx_out", Serious, None, None),
                worse("unsure", "fx_out", Serious, None, None),
            ],
        ),
        outcome("fx_out", fx, "Splint it where it lies.", Evacuate::Soon),
    ];
    MockEngine::new(protocols, nodes)
}
