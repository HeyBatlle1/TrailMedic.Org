//! Adapter from tm-engine to tm-eval's [`Engine`] trait. Compiled only with the
//! `engine` feature.
//!
//! `load` takes either a pack source directory (built with `tm_packs::build_dir`) or a
//! compiled pack file (loaded without checking its signature: eval runs on unsigned
//! packs and never ships). tm-engine's View does not carry a question's `asks` fact, so
//! the adapter looks it up in the pack by node id.

use std::path::Path;

use crate::engine::{Engine, EngineFailure, Evacuate, Response, Severity, Step, StepKind, View};
use crate::scenario::{AgeBand, Intake};

pub struct TmEngineAdapter {
    pack: tm_engine::Pack,
    session: Option<tm_engine::Session>,
}

impl TmEngineAdapter {
    pub fn load(path: &Path) -> Result<Self, String> {
        let pack = if path.is_dir() {
            tm_packs::build_dir(path).map_err(|e| format!("building {}: {e}", path.display()))?
        } else {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            tm_packs::load_unsigned(&bytes).map_err(|e| format!("{}: {e}", path.display()))?
        };
        Ok(Self {
            pack,
            session: None,
        })
    }

    fn apply(&mut self, ev: tm_engine::Event) -> Result<View, EngineFailure> {
        let session = match (&ev, self.session.take()) {
            (tm_engine::Event::Start { .. }, _) | (_, None) => tm_engine::Session::new(&self.pack),
            (_, Some(s)) => s,
        };
        let (session, view) =
            tm_engine::apply(&self.pack, session, ev).map_err(|e| EngineFailure(e.to_string()))?;
        self.session = Some(session);
        Ok(self.convert(view))
    }

    fn convert(&self, v: tm_engine::View) -> View {
        View {
            severity: match v.severity_level {
                tm_engine::Severity::Minor => Severity::Minor,
                tm_engine::Severity::Moderate => Severity::Moderate,
                tm_engine::Severity::Serious => Severity::Serious,
                tm_engine::Severity::Critical => Severity::Critical,
            },
            evacuate: v.evacuate.map(evac),
            red_flags: v.red_flags,
            current: v.current.map(|c| {
                let asks = self.pack.node(&c.node).and_then(|n| match &n.body {
                    tm_engine::Body::Question { asks, .. }
                    | tm_engine::Body::Measure { asks, .. } => Some(asks.clone()),
                    _ => None,
                });
                Step {
                    kind: match c.kind {
                        tm_engine::NodeKind::Question => StepKind::Question,
                        tm_engine::NodeKind::Action => StepKind::Action,
                        tm_engine::NodeKind::Measure => StepKind::Measure,
                        tm_engine::NodeKind::Outcome => StepKind::Outcome,
                    },
                    node: c.node,
                    protocol: Some(c.protocol),
                    asks,
                    answers: c.answers.into_iter().map(|a| a.value).collect(),
                    unit: c.unit,
                    text: c.text,
                }
            }),
        }
    }
}

fn evac(e: tm_engine::Evacuate) -> Evacuate {
    match e {
        tm_engine::Evacuate::NotNeeded => Evacuate::None,
        tm_engine::Evacuate::OnOwn => Evacuate::SelfEvac,
        tm_engine::Evacuate::Soon => Evacuate::Soon,
        tm_engine::Evacuate::Now => Evacuate::Now,
    }
}

impl Engine for TmEngineAdapter {
    fn start(&mut self, intake: &Intake) -> Result<View, EngineFailure> {
        let intake = tm_engine::Intake {
            conscious: intake.conscious,
            breathing: intake.breathing,
            obvious_bleeding: intake.obvious_bleeding,
            age_band: intake.age_band.map(|a| match a {
                AgeBand::Infant => tm_engine::AgeBand::Infant,
                AgeBand::Child => tm_engine::AgeBand::Child,
                AgeBand::Adult => tm_engine::AgeBand::Adult,
                AgeBand::OlderAdult => tm_engine::AgeBand::OlderAdult,
            }),
            tags: intake.tags.clone(),
            mechanism: intake.mechanism.clone(),
        };
        self.apply(tm_engine::Event::Start { intake })
    }

    fn respond(&mut self, response: &Response) -> Result<View, EngineFailure> {
        let ev = match response.clone() {
            Response::Answer { node, value } => tm_engine::Event::Answer { node, value },
            Response::Measure { node, value } => tm_engine::Event::Measure { node, value },
            Response::Done { node } => tm_engine::Event::Done { node },
            Response::Skip { node } => tm_engine::Event::Skip { node },
        };
        self.apply(ev)
    }
}

impl TmEngineAdapter {
    /// The pack the adapter runs.
    pub fn pack(&self) -> &tm_engine::Pack {
        &self.pack
    }

    /// The View of the session so far, replayed from its event log. `None` before the
    /// first `start`.
    pub fn view(&self) -> Option<Result<tm_engine::View, EngineFailure>> {
        self.session
            .as_ref()
            .map(|s| tm_engine::replay(&self.pack, s).map_err(|e| EngineFailure(e.to_string())))
    }
}
