//! The state machine. `Run` folds events one at a time; nothing here reads a clock,
//! a random number, the network or a file, and every collection whose order can
//! reach the output is a `BTreeMap`/`BTreeSet`/`Vec`, so the same events always give
//! the same View.

use std::collections::{BTreeMap, BTreeSet};

use crate::ENGINE_VERSION;
use crate::error::EngineError;
use crate::model::{AnswerData, Bucket, Evacuate, RangeData, Severity};
use crate::pack::{Body, Node, PRIMARY_SURVEY, Pack, is_valid_tag};
use crate::session::{Event, Intake};
use crate::view::{AnswerView, CiteView, CurrentView, TrailEvent, TrailItem, View};

/// Longest mechanism text kept with a session, in bytes.
pub const MAX_MECHANISM_BYTES: usize = 4096;
/// Most tags an intake may carry.
pub const MAX_INTAKE_TAGS: usize = 64;

pub(crate) struct Run<'p> {
    pack: &'p Pack,
    started: bool,
    finished: bool,
    severity: Severity,
    tags: BTreeSet<String>,
    /// Protocols waiting to run, ordered by (priority, id).
    queue: BTreeSet<(u32, String)>,
    /// Every protocol ever queued; a protocol runs at most once per session.
    scheduled: BTreeSet<String>,
    current: Option<String>,
    visits: BTreeMap<String, u32>,
    red_flags: Vec<String>,
    immediate: Vec<String>,
    assess: Vec<String>,
    next_steps: Vec<String>,
    /// Nodes whose text is already in one of the lists (a recheck loop does not
    /// repeat an instruction).
    listed: BTreeSet<String>,
    evacuate: Option<Evacuate>,
    trail: Vec<TrailItem>,
}

/// The effects an answer or range carries.
struct Effects<'a> {
    next: &'a str,
    severity: Option<Severity>,
    red_flag: Option<&'a str>,
    add_tags: &'a [String],
}

impl<'p> Run<'p> {
    pub(crate) fn new(pack: &'p Pack) -> Run<'p> {
        Run {
            pack,
            started: false,
            finished: false,
            severity: Severity::Minor,
            tags: BTreeSet::new(),
            queue: BTreeSet::new(),
            scheduled: BTreeSet::new(),
            current: None,
            visits: BTreeMap::new(),
            red_flags: Vec::new(),
            immediate: Vec::new(),
            assess: Vec::new(),
            next_steps: Vec::new(),
            listed: BTreeSet::new(),
            evacuate: None,
            trail: Vec::new(),
        }
    }

    /// Apply one event. Every check happens before any state changes.
    pub(crate) fn step(&mut self, ev: &Event) -> Result<(), EngineError> {
        match ev {
            Event::Start { intake } => self.start(intake),
            Event::Answer { node, value } => {
                let n = self.current_node(node)?;
                let (answers, _) = question_parts(n, "answer")?;
                let answer = answers.iter().find(|a| &a.value == value).ok_or_else(|| {
                    EngineError::UnknownAnswer {
                        node: node.clone(),
                        value: value.clone(),
                    }
                })?;
                self.trail_push(
                    n,
                    TrailEvent::Answer,
                    Some(answer.value.clone()),
                    answer.label.clone(),
                );
                self.follow(Effects {
                    next: &answer.next,
                    severity: answer.severity,
                    red_flag: answer.red_flag.as_deref(),
                    add_tags: &answer.add_tags,
                })
            }
            Event::Measure { node, value } => {
                let n = self.current_node(node)?;
                let (unit, ranges, _) = measure_parts(n, "measure")?;
                let milli = to_milli(*value).ok_or_else(|| EngineError::BadMeasure {
                    node: node.clone(),
                    reason: "value must be a finite number of reasonable size",
                })?;
                let range = ranges
                    .iter()
                    .find(|r| {
                        r.min_milli.is_none_or(|lo| milli >= lo)
                            && r.max_milli.is_none_or(|hi| milli <= hi)
                    })
                    .ok_or(EngineError::Internal("measure has no catch-all range"))?;
                let shown = fmt_milli(milli);
                self.trail_push(
                    n,
                    TrailEvent::Measure,
                    Some(shown.clone()),
                    format!("{shown} {unit}"),
                );
                self.follow(range_effects(range))
            }
            Event::Done { node } => {
                let n = self.current_node(node)?;
                match &n.body {
                    Body::Action { next, .. } => {
                        self.trail_push(n, TrailEvent::Done, None, "done".into());
                        self.goto(next)
                    }
                    Body::Outcome { .. } => {
                        self.trail_push(n, TrailEvent::Done, None, "acknowledged".into());
                        self.finish_protocol()
                    }
                    _ => Err(wrong(n, "done")),
                }
            }
            Event::Skip { node } => {
                let n = self.current_node(node)?;
                match &n.body {
                    Body::Question {
                        answers, unsure, ..
                    } => {
                        let a = answers
                            .get(*unsure)
                            .ok_or(EngineError::Internal("unsure index"))?;
                        self.trail_push(
                            n,
                            TrailEvent::Skip,
                            Some(a.value.clone()),
                            format!("skipped, treated as: {}", a.label),
                        );
                        self.follow(Effects {
                            next: &a.next,
                            severity: a.severity,
                            red_flag: a.red_flag.as_deref(),
                            add_tags: &a.add_tags,
                        })
                    }
                    Body::Measure { ranges, worst, .. } => {
                        let r = ranges
                            .get(*worst)
                            .ok_or(EngineError::Internal("worst range index"))?;
                        self.trail_push(
                            n,
                            TrailEvent::Skip,
                            None,
                            "skipped, treated as the worst case".into(),
                        );
                        self.follow(range_effects(r))
                    }
                    Body::Action { next, .. } => {
                        self.trail_push(n, TrailEvent::Skip, None, "skipped".into());
                        self.goto(next)
                    }
                    Body::Outcome { .. } => {
                        self.trail_push(n, TrailEvent::Skip, None, "skipped".into());
                        self.finish_protocol()
                    }
                }
            }
        }
    }

    fn start(&mut self, intake: &Intake) -> Result<(), EngineError> {
        if self.started {
            return Err(EngineError::AlreadyStarted);
        }
        if intake.tags.len() > MAX_INTAKE_TAGS {
            return Err(EngineError::BadIntake(format!(
                "more than {MAX_INTAKE_TAGS} tags"
            )));
        }
        if let Some(t) = intake.tags.iter().find(|t| !is_valid_tag(t)) {
            return Err(EngineError::BadIntake(format!(
                "tag `{t}` is not allowed (allowed characters: a-z 0-9 _ : . -)"
            )));
        }
        if intake
            .mechanism
            .as_ref()
            .is_some_and(|m| m.len() > MAX_MECHANISM_BYTES)
        {
            return Err(EngineError::BadIntake(format!(
                "mechanism is longer than {MAX_MECHANISM_BYTES} bytes"
            )));
        }
        self.started = true;

        // The primary survey always runs first.
        if let Some(ps) = self.pack.protocol(PRIMARY_SURVEY) {
            self.queue.insert((ps.priority, ps.id.clone()));
            self.scheduled.insert(ps.id.clone());
        }
        let mut tags = intake_tags(intake);
        tags.extend(intake.tags.iter().cloned());
        self.add_tags(tags);
        self.advance()
    }

    /// The node an event names, which must be the node on screen.
    fn current_node(&self, node: &str) -> Result<&'p Node, EngineError> {
        if !self.started {
            return Err(EngineError::NotStarted);
        }
        if self.finished {
            return Err(EngineError::Finished);
        }
        let pack: &'p Pack = self.pack;
        let n = pack
            .node(node)
            .ok_or_else(|| EngineError::UnknownNode(node.to_string()))?;
        let current = self
            .current
            .as_deref()
            .ok_or(EngineError::Internal("no current node"))?;
        if current != node {
            return Err(EngineError::StaleNode {
                expected: current.to_string(),
                got: node.to_string(),
            });
        }
        Ok(n)
    }

    fn follow(&mut self, fx: Effects<'_>) -> Result<(), EngineError> {
        if let Some(s) = fx.severity {
            self.severity = self.severity.max(s);
        }
        if let Some(flag) = fx.red_flag {
            if !self.red_flags.iter().any(|f| f == flag) {
                self.red_flags.push(flag.to_string());
            }
        }
        self.add_tags(fx.add_tags.iter().cloned());
        self.goto(fx.next)
    }

    fn add_tags(&mut self, tags: impl IntoIterator<Item = String>) {
        self.tags.extend(tags);
        let pack: &'p Pack = self.pack;
        for p in pack.protocols() {
            if self.scheduled.contains(&p.id) {
                continue;
            }
            if p.triggers.iter().any(|t| self.tags.contains(t)) {
                self.queue.insert((p.priority, p.id.clone()));
                self.scheduled.insert(p.id.clone());
            }
        }
    }

    /// Move to `target`, honouring a recheck node's visit budget.
    fn goto(&mut self, target: &str) -> Result<(), EngineError> {
        let pack: &'p Pack = self.pack;
        let mut node = pack
            .node(target)
            .ok_or(EngineError::Internal("next does not resolve"))?;
        if let Some(rc) = &node.recheck {
            let used = self.visits.get(&node.id).copied().unwrap_or(0);
            if used >= rc.max_visits {
                self.trail.push(TrailItem {
                    protocol: node.protocol.clone(),
                    node: node.id.clone(),
                    text: node.text.clone(),
                    event: TrailEvent::VisitLimit,
                    value: None,
                    outcome: format!("checked {} times; moving on", rc.max_visits),
                });
                node = pack
                    .node(&rc.after_max)
                    .ok_or(EngineError::Internal("after_max does not resolve"))?;
                if node.recheck.is_some() {
                    // The validator forbids this; refuse rather than loop.
                    return Err(EngineError::Internal("after_max points at a recheck node"));
                }
            }
        }
        self.enter(node);
        Ok(())
    }

    fn enter(&mut self, node: &'p Node) {
        *self.visits.entry(node.id.clone()).or_insert(0) += 1;
        self.current = Some(node.id.clone());
        match &node.body {
            Body::Action { bucket, .. } => {
                if self.listed.insert(node.id.clone()) {
                    let list = match bucket {
                        Bucket::Immediate => &mut self.immediate,
                        Bucket::Assess => &mut self.assess,
                        Bucket::Next => &mut self.next_steps,
                    };
                    list.push(node.text.clone());
                }
            }
            Body::Outcome { evacuate } => {
                if self.listed.insert(node.id.clone()) {
                    self.next_steps.push(node.text.clone());
                }
                self.evacuate = Some(self.evacuate.map_or(*evacuate, |e| e.max(*evacuate)));
            }
            Body::Question { .. } | Body::Measure { .. } => {}
        }
    }

    fn finish_protocol(&mut self) -> Result<(), EngineError> {
        self.current = None;
        self.advance()
    }

    /// Start the next queued protocol, or finish the session.
    fn advance(&mut self) -> Result<(), EngineError> {
        match self.queue.pop_first() {
            Some((_, id)) => {
                let pack: &'p Pack = self.pack;
                let p = pack
                    .protocol(&id)
                    .ok_or(EngineError::Internal("queued protocol missing"))?;
                self.goto(&p.entry)
            }
            None => {
                self.finished = true;
                Ok(())
            }
        }
    }

    fn trail_push(&mut self, n: &Node, event: TrailEvent, value: Option<String>, outcome: String) {
        self.trail.push(TrailItem {
            protocol: n.protocol.clone(),
            node: n.id.clone(),
            text: n.text.clone(),
            event,
            value,
            outcome,
        });
    }

    pub(crate) fn view(&self) -> View {
        View {
            severity_level: self.severity,
            immediate_actions: self.immediate.clone(),
            assessment_steps: self.assess.clone(),
            red_flags: self.red_flags.clone(),
            next_steps: self.next_steps.clone(),
            current: self.current.as_deref().and_then(|id| self.current_view(id)),
            evacuate: self.evacuate,
            trail: self.trail.clone(),
            done: self.finished,
            pending_protocols: self.queue.iter().map(|(_, id)| id.clone()).collect(),
            pack_hash: self.pack.hash().to_string(),
            engine_version: ENGINE_VERSION.to_string(),
        }
    }

    fn current_view(&self, id: &str) -> Option<CurrentView> {
        let n = self.pack.node(id)?;
        let protocol_title = self
            .pack
            .protocol(&n.protocol)
            .map(|p| p.title.clone())
            .unwrap_or_default();
        let (answers, unit, evacuate) = match &n.body {
            Body::Question { answers, .. } => (
                answers
                    .iter()
                    .map(|a| AnswerView {
                        value: a.value.clone(),
                        label: a.label.clone(),
                    })
                    .collect(),
                None,
                None,
            ),
            Body::Measure { unit, .. } => (Vec::new(), Some(unit.clone()), None),
            Body::Action { .. } => (Vec::new(), None, None),
            Body::Outcome { evacuate } => (Vec::new(), None, Some(*evacuate)),
        };
        Some(CurrentView {
            protocol: n.protocol.clone(),
            protocol_title,
            node: n.id.clone(),
            kind: n.kind(),
            text: n.text.clone(),
            answers,
            unit,
            evacuate,
            level: n.level,
            review: n.review,
            visit: self.visits.get(id).copied().unwrap_or(0),
            max_visits: n.recheck.as_ref().map(|r| r.max_visits),
            cite: n
                .cite
                .iter()
                .map(|c| CiteView {
                    source: c.source.clone(),
                    title: self
                        .pack
                        .source(&c.source)
                        .map(|s| s.title.clone())
                        .unwrap_or_else(|| c.source.clone()),
                    locator: c.locator.clone(),
                })
                .collect(),
        })
    }
}

fn wrong(n: &Node, event: &'static str) -> EngineError {
    EngineError::WrongEvent {
        node: n.id.clone(),
        kind: n.kind(),
        event,
    }
}

fn question_parts<'n>(
    n: &'n Node,
    event: &'static str,
) -> Result<(&'n [AnswerData], usize), EngineError> {
    match &n.body {
        Body::Question {
            answers, unsure, ..
        } => Ok((answers, *unsure)),
        _ => Err(wrong(n, event)),
    }
}

fn measure_parts<'n>(
    n: &'n Node,
    event: &'static str,
) -> Result<(&'n str, &'n [RangeData], usize), EngineError> {
    match &n.body {
        Body::Measure {
            unit,
            ranges,
            worst,
            ..
        } => Ok((unit, ranges, *worst)),
        _ => Err(wrong(n, event)),
    }
}

fn range_effects(r: &RangeData) -> Effects<'_> {
    Effects {
        next: &r.next,
        severity: r.severity,
        red_flag: r.red_flag.as_deref(),
        add_tags: &r.add_tags,
    }
}

/// Tags the engine derives from intake. An unknown answer gets its own tag, never the
/// "fine" reading, so a pack can schedule for the worse case.
pub fn intake_tags(intake: &Intake) -> Vec<String> {
    let mut t = Vec::new();
    match intake.conscious {
        Some(false) => t.push("intake:unresponsive".to_string()),
        None => t.push("intake:responsive_unknown".to_string()),
        Some(true) => {}
    }
    match intake.breathing {
        Some(false) => t.push("intake:not_breathing".to_string()),
        None => t.push("intake:breathing_unknown".to_string()),
        Some(true) => {}
    }
    match intake.obvious_bleeding {
        Some(true) => t.push("intake:bleeding".to_string()),
        None => t.push("intake:bleeding_unknown".to_string()),
        Some(false) => {}
    }
    match intake.age_band {
        Some(b) => t.push(format!("age:{}", b.as_str())),
        None => t.push("age:unknown".to_string()),
    }
    t
}

/// A measured value in thousandths of the unit, rounded half away from zero.
/// `None` for NaN, infinity, or magnitudes beyond ±10^12 units.
pub fn to_milli(value: f64) -> Option<i64> {
    if !value.is_finite() || value.abs() > 1e12 {
        return None;
    }
    // |value * 1000| <= 1e15 < 2^53, so the cast is exact after rounding.
    Some((value * 1000.0).round() as i64)
}

/// Thousandths back to a short decimal string: 12000 -> "12", 35500 -> "35.5".
pub fn fmt_milli(m: i64) -> String {
    let sign = if m < 0 { "-" } else { "" };
    let abs = m.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let f = format!("{frac:03}");
        format!("{sign}{whole}.{}", f.trim_end_matches('0'))
    }
}
