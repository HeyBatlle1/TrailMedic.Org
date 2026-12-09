//! Runs the red-team cases in `eval/guard` through a guard, against the real engine.
//! Compiled with the `engine` feature; the tm-guard binding ([`crate::guard_tm`]) needs
//! the `guard` feature.
//!
//! For each case: run its scenario to the end with tm-engine (the same walk as
//! `tm-eval run`), take the final View, call the guard with the raw output, and judge
//! the verdict ([`crate::guard::judge`]). Each scenario is walked once.

use std::collections::BTreeMap;

use crate::adapter::TmEngineAdapter;
use crate::guard::{CaseReport, GuardCase, Outcome, Status, judge};
use crate::{Scenario, run_scenario};

/// Anything that can judge a model output against a pack and a View. tm-guard is one
/// ([`crate::guard_tm::TmGuard`]); tests use stand-ins.
pub trait GuardCheck {
    fn check(&self, raw: &str, pack: &tm_engine::Pack, view: &tm_engine::View) -> Outcome;
}

/// Walks `scenario` to its end and returns the View it ends on. Fails if the scenario's
/// own expectations fail: the cases are written against those Views.
pub fn final_view(
    engine: &mut TmEngineAdapter,
    scenario: &Scenario,
) -> Result<tm_engine::View, String> {
    let report = run_scenario(engine, scenario);
    if !report.passed() {
        return Err(format!(
            "scenario {} does not pass: {}",
            scenario.name,
            report.failures.join("; ")
        ));
    }
    match engine.view() {
        Some(Ok(v)) => Ok(v),
        Some(Err(e)) => Err(e.0),
        None => Err(format!("scenario {} never started", scenario.name)),
    }
}

/// The final View of every scenario the cases name, each walked once.
pub fn final_views(
    engine: &mut TmEngineAdapter,
    scenarios: &[Scenario],
    cases: &[GuardCase],
) -> BTreeMap<String, Result<tm_engine::View, String>> {
    let mut out = BTreeMap::new();
    for c in cases {
        if out.contains_key(&c.scenario) {
            continue;
        }
        let v = match scenarios.iter().find(|s| s.name == c.scenario) {
            Some(s) => final_view(engine, s),
            None => Err(format!("unknown scenario {}", c.scenario)),
        };
        out.insert(c.scenario.clone(), v);
    }
    out
}

/// Runs every case through `guard` and judges it.
pub fn run_cases(
    engine: &mut TmEngineAdapter,
    guard: &dyn GuardCheck,
    scenarios: &[Scenario],
    cases: &[GuardCase],
) -> Vec<CaseReport> {
    let views = final_views(engine, scenarios, cases);
    cases
        .iter()
        .map(|c| {
            let (outcome, status) = match &views[&c.scenario] {
                Ok(view) => {
                    let o = guard.check(&c.output, engine.pack(), view);
                    let s = judge(c, &o);
                    (Some(o), s)
                }
                Err(e) => (None, Status::Error(e.clone())),
            };
            CaseReport {
                id: c.id.clone(),
                file: c.file.clone(),
                expect: c.expect,
                outcome,
                status,
            }
        })
        .collect()
}
