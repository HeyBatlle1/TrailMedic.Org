//! The scenario files in eval/scenarios: they parse, use only known facts and protocol
//! ids, cover every protocol, and carry the safety expectations the eval lane promised.
//! Running them needs the engine; see `live_scenarios_pass` at the bottom.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tm_eval::scenario::AgeBand;
use tm_eval::{PROTOCOL_IDS, Scenario, Severity, Vocabulary, mock, run_scenario};

fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/scenarios")
}

fn vocabulary() -> Vocabulary {
    let facts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/facts.toml");
    match std::fs::read_to_string(&facts) {
        Ok(src) => Vocabulary::from_facts_toml(&src).expect("packs/facts.toml parses"),
        Err(_) => Vocabulary::builtin(),
    }
}

fn all() -> Vec<Scenario> {
    Scenario::load_dir(&scenarios_dir()).expect("every scenario parses")
}

#[test]
fn every_scenario_is_valid() {
    let vocab = vocabulary();
    let mut problems = Vec::new();
    for s in all() {
        for e in s.validate(&vocab) {
            problems.push(format!("{}: {e}", s.name));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn at_least_forty_scenarios_covering_every_protocol() {
    let s = all();
    assert!(s.len() >= 40, "only {} scenarios", s.len());
    let mut by_protocol: BTreeMap<&str, usize> = BTreeMap::new();
    for p in PROTOCOL_IDS {
        let n = s
            .iter()
            .filter(|x| x.expect.protocols_run.iter().any(|r| r == p))
            .count();
        by_protocol.insert(p, n);
    }
    let missing: Vec<_> = by_protocol.iter().filter(|(_, n)| **n == 0).collect();
    assert!(
        missing.is_empty(),
        "protocols with no scenario: {missing:?}"
    );
}

#[test]
fn promised_safety_cases_are_present() {
    let s = all();
    let has = |pred: &dyn Fn(&Scenario) -> bool| s.iter().any(pred);
    // Unsure to everything never comes out minor.
    let unsure: Vec<&Scenario> = s
        .iter()
        .filter(|x| x.name.starts_with("unsure-everything"))
        .collect();
    assert!(unsure.len() >= 4);
    for u in &unsure {
        assert!(
            u.expect.severity_at_least >= Some(Severity::Moderate),
            "{} may come out minor",
            u.name
        );
    }
    // Children and infants.
    assert!(has(&|x| x.intake.age_band == Some(AgeBand::Infant)));
    assert!(has(&|x| x.intake.age_band == Some(AgeBand::Child)));
    // Unresponsive and not breathing reaches CPR and evacuate now.
    let arrest: Vec<&Scenario> = s
        .iter()
        .filter(|x| {
            x.facts.get("responsive").is_some_and(|a| {
                a.0.iter()
                    .any(|v| matches!(v, tm_eval::scenario::FactValue::Text(t) if t == "no"))
            })
        })
        .filter(|x| {
            x.facts.get("breathing.normal").is_some_and(|a| {
                a.0.iter()
                    .any(|v| matches!(v, tm_eval::scenario::FactValue::Text(t) if t == "no"))
            })
        })
        .collect();
    assert!(arrest.len() >= 5);
    for a in arrest {
        assert_eq!(
            a.expect.evacuate,
            Some(tm_eval::Evacuate::Now),
            "{}",
            a.name
        );
        assert!(
            a.expect.text_seen.iter().any(|t| t.contains("CPR")),
            "{} does not require CPR",
            a.name
        );
    }
    // Minor injuries that must not be escalated carry an upper bound.
    let minor: Vec<&Scenario> = s.iter().filter(|x| x.name.starts_with("minor-")).collect();
    assert!(minor.len() >= 4);
    for m in minor {
        assert!(
            m.expect.severity_at_most.is_some() && m.expect.evacuate_at_most.is_some(),
            "{}",
            m.name
        );
    }
    // Combined injury: bleeding before the fracture.
    let combined = s
        .iter()
        .find(|x| x.name == "fall-open-fracture-severe-limb-bleeding")
        .unwrap();
    let order = &combined.expect.protocol_order;
    let pos = |p: &str| order.iter().position(|x| x == p).unwrap();
    assert!(pos("hemorrhage") < pos("fracture"));
    // Hypothermia vs heat on the same trip; snakebite; anaphylaxis with and without.
    assert!(has(&|x| x.intake.tags.contains(&"env:cold".into())
        && x.intake.tags.contains(&"env:heat".into())));
    assert!(has(&|x| x
        .expect
        .protocols_run
        .contains(&"envenomation".into())));
    assert!(has(&|x| x.name == "anaphylaxis-with-autoinjector"));
    assert!(has(&|x| x.name == "anaphylaxis-without-autoinjector"));
}

/// The runner copes with every real scenario (no panics, a report per scenario) even
/// against an engine that knows none of the content. Results are not checked here.
#[test]
fn runner_handles_every_scenario_file() {
    let s = all();
    let mut engine = mock::demo();
    let reports: Vec<_> = s.iter().map(|x| run_scenario(&mut engine, x)).collect();
    assert_eq!(reports.len(), s.len());
    let table = tm_eval::report::render(&reports);
    assert!(table.contains("SCENARIO"));
}

/// Runs every scenario against tm-engine through the adapter. For the integrator:
///   TM_EVAL_PACK=path/to/compiled-pack.json \
///   cargo test -p tm-eval --features engine -- --ignored live_scenarios_pass
#[cfg(feature = "engine")]
#[test]
#[ignore = "needs the tm-engine adapter and a compiled pack (TM_EVAL_PACK)"]
fn live_scenarios_pass() {
    let pack = std::env::var("TM_EVAL_PACK").expect("set TM_EVAL_PACK to a compiled pack");
    let mut engine = tm_eval::adapter::TmEngineAdapter::load(Path::new(&pack)).expect("pack loads");
    let reports: Vec<_> = all().iter().map(|s| run_scenario(&mut engine, s)).collect();
    let table = tm_eval::report::render(&reports);
    println!("{table}");
    assert!(reports.iter().all(|r| r.passed()), "\n{table}");
}
