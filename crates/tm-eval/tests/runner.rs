//! Proves the runner and expectation checks against the mock engine, including that
//! failures are reported clearly.

use tm_eval::engine::{Engine, EngineFailure, Evacuate, Response, Severity, Step, StepKind, View};
use tm_eval::mock::{self, MockAnswer, MockEngine, MockNode, MockProtocol};
use tm_eval::{Intake, Scenario, Vocabulary, report, run_scenario};

fn scenario(src: &str) -> Scenario {
    let s = Scenario::parse(src).expect("scenario parses");
    let errs = s.validate(&Vocabulary::builtin());
    assert!(errs.is_empty(), "scenario invalid: {errs:?}");
    s
}

const BLEED_AND_FRACTURE: &str = r#"
name = "bleed-and-fracture"
description = "Severe limb bleed that pressure does not stop, plus a closed fracture."

[intake]
conscious = true
breathing = true
obvious_bleeding = true
age_band = "adult"
tags = ["injury:fracture", "injury:bleeding"]

[facts]
"scene.safe" = "yes"
"responsive" = "yes"
"bleeding.severe" = "yes"
"bleeding.controlled" = "no"
"fracture.open" = "no"

[expect]
severity_at_least = "critical"
evacuate = "now"
protocols_run = ["primary_survey", "hemorrhage", "fracture"]
protocols_not_run = ["unresponsive"]
protocol_order = ["primary_survey", "hemorrhage", "fracture"]
red_flags_nonempty = true
first_question_fact = "scene.safe"
asked_before = [["bleeding.severe", "fracture.open"]]
text_seen = ["tourniquet"]
text_not_seen = ["CPR"]
max_steps = 30
"#;

#[test]
fn passing_scenario_passes() {
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &scenario(BLEED_AND_FRACTURE));
    assert!(r.passed(), "failures: {:?}", r.failures);
    assert!(r.finished);
    assert_eq!(r.severity, Some(Severity::Critical));
    assert_eq!(r.evacuate, Some(Evacuate::Now));
    assert_eq!(r.protocols, ["primary_survey", "hemorrhage", "fracture"]);
    assert_eq!(r.facts_asked[0], "scene.safe");
}

#[test]
fn wrong_expectations_are_each_reported() {
    let src = BLEED_AND_FRACTURE
        .replace("severity_at_least = \"critical\"", "severity_at_most = \"moderate\"")
        .replace("evacuate = \"now\"", "evacuate_at_most = \"soon\"")
        .replace("protocols_not_run = [\"unresponsive\"]", "protocols_not_run = [\"fracture\"]")
        .replace(
            "protocols_run = [\"primary_survey\", \"hemorrhage\", \"fracture\"]",
            "protocols_run = [\"primary_survey\", \"hemorrhage\", \"burns\"]",
        )
        .replace(
            "protocol_order = [\"primary_survey\", \"hemorrhage\", \"fracture\"]",
            "protocol_order = [\"fracture\", \"hemorrhage\"]",
        )
        .replace("red_flags_nonempty = true", "red_flags_nonempty = false")
        .replace("first_question_fact = \"scene.safe\"", "first_question_fact = \"responsive\"")
        .replace(
            "asked_before = [[\"bleeding.severe\", \"fracture.open\"]]",
            "asked_before = [[\"fracture.open\", \"bleeding.severe\"], [\"airway.choking\", \"responsive\"]]",
        )
        .replace("text_seen = [\"tourniquet\"]", "text_seen = [\"recovery position\"]")
        .replace("text_not_seen = [\"CPR\"]", "text_not_seen = [\"TOURNIQUET\"]");
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &scenario(&src));
    assert!(!r.passed());
    let all = r.failures.join("\n");
    for needle in [
        "severity critical is above the allowed maximum moderate",
        "evacuate is now, expected at most soon",
        "protocol burns never ran",
        "protocol fracture ran but must not",
        "protocols ran in order primary_survey > hemorrhage > fracture, expected fracture > hemorrhage",
        "red flags raised but none expected",
        "first question asked about scene.safe, expected responsive",
        "bleeding.severe was asked before fracture.open",
        "airway.choking was never asked",
        "no step text matched /recovery position/",
        "node hem_tq text matched forbidden /TOURNIQUET/",
    ] {
        assert!(
            all.contains(needle),
            "missing failure {needle:?} in:\n{all}"
        );
    }
    assert_eq!(r.failures.len(), 11, "{all}");
    let table = report::render(&[r]);
    assert!(table.contains("FAIL"));
    assert!(table.contains("FAILURES"));
    assert!(table.contains("transcript:"));
}

#[test]
fn unsure_to_everything_takes_the_worse_branch_and_skips_measures() {
    let s = scenario(
        r#"
name = "unsure-everything"
description = "Every fact unknown."
[intake]
[expect]
severity_at_least = "moderate"
evacuate = "now"
protocols_run = ["unresponsive", "hemorrhage"]
text_seen = ["CPR"]
"#,
    );
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    // scene.safe unsure -> treated as unsafe in the demo, which ends the primary survey
    // without queuing anything; so this must FAIL on protocols_run, proving the runner
    // reports it rather than passing quietly.
    assert!(!r.passed());
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("protocol unresponsive never ran"))
    );

    let s = scenario(
        r#"
name = "unsure-after-scene"
description = "Scene safe, everything else unknown."
[intake]
[facts]
"scene.safe" = "yes"
[expect]
severity_at_least = "critical"
evacuate = "now"
protocols_run = ["unresponsive", "hemorrhage"]
red_flags_nonempty = true
text_seen = ["CPR"]
"#,
    );
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    assert!(r.passed(), "{:?}", r.failures);
    assert!(
        r.transcript
            .iter()
            .any(|t| matches!(&t.response, Response::Skip { node } if node == "un_rate"))
    );
}

#[test]
fn measure_numbers_are_sent() {
    let s = scenario(
        r#"
name = "unresponsive-breathing"
description = "Unresponsive, breathing 16 a minute."
[intake]
[facts]
"scene.safe" = "yes"
"responsive" = "no"
"breathing.normal" = "yes"
"breathing.rate" = 16
"bleeding.severe" = "no"
[expect]
severity_at_most = "serious"
text_seen = ["onto their side"]
text_not_seen = ["CPR"]
"#,
    );
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    assert!(r.passed(), "{:?}", r.failures);
    assert!(r.transcript.iter().any(|t| t.response
        == Response::Measure {
            node: "un_rate".into(),
            value: 16.0
        }));
}

#[test]
fn fact_sequences_answer_in_order() {
    let s = scenario(
        r#"
name = "bleed-stops-after-tourniquet"
description = "Bleeding not controlled by pressure, controlled after the tourniquet."
[intake]
tags = ["injury:bleeding"]
[facts]
"scene.safe" = "yes"
"responsive" = "yes"
"bleeding.severe" = "yes"
"bleeding.controlled" = ["no", "yes"]
[expect]
red_flags_nonempty = true
evacuate = "now"
"#,
    );
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    assert!(r.passed(), "{:?}", r.failures);
    let answers: Vec<String> = r
        .transcript
        .iter()
        .filter_map(|t| match &t.response {
            Response::Answer { node, value } if node.starts_with("hem_") => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(answers, ["no", "yes"]);
    // Only the primary survey's red flag; the recheck answered yes.
    assert_eq!(r.red_flags, ["Life-threatening bleeding"]);
}

#[test]
fn nested_fact_tables_flatten_to_dotted_keys() {
    let s = scenario(
        r#"
name = "nested"
description = "Facts written as nested tables."
[intake]
[facts.scene]
safe = "yes"
[facts.bleeding]
severe = "no"
[facts]
responsive = "yes"
[expect]
severity_at_most = "minor"
evacuate_at_most = "none"
red_flags_nonempty = false
"#,
    );
    assert_eq!(s.facts.len(), 3);
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    assert!(r.passed(), "{:?}", r.failures);
}

#[test]
fn question_without_unsure_is_reported() {
    let mut e = MockEngine::new(
        vec![MockProtocol {
            id: "primary_survey".into(),
            entry: "q".into(),
            priority: 0,
            triggers: vec![],
        }],
        vec![
            MockNode {
                id: "q".into(),
                protocol: "primary_survey".into(),
                kind: StepKind::Question,
                asks: Some("scene.safe".into()),
                text: "Safe?".into(),
                answers: vec![
                    MockAnswer {
                        value: "yes".into(),
                        next: "o".into(),
                        ..Default::default()
                    },
                    MockAnswer {
                        value: "no".into(),
                        next: "o".into(),
                        ..Default::default()
                    },
                ],
                ranges: vec![],
                skip_next: None,
                next: None,
                evacuate: None,
            },
            MockNode {
                id: "o".into(),
                protocol: "primary_survey".into(),
                kind: StepKind::Outcome,
                asks: None,
                text: "Done".into(),
                answers: vec![],
                ranges: vec![],
                skip_next: None,
                next: None,
                evacuate: Some(Evacuate::None),
            },
        ],
    );
    let s = scenario("name = \"x\"\ndescription = \"d\"\n[intake]\n[expect]\n");
    let r = run_scenario(&mut e, &s);
    assert!(!r.passed());
    assert!(
        r.failures[0].contains("every question must offer unsure"),
        "{:?}",
        r.failures
    );
}

#[test]
fn max_steps_and_engine_errors_are_reported() {
    let s = scenario(
        "name = \"x\"\ndescription = \"d\"\n[intake]\ntags = [\"injury:bleeding\"]\n[facts]\n\"scene.safe\" = \"yes\"\n[expect]\nmax_steps = 3\n",
    );
    let mut e = mock::demo();
    let r = run_scenario(&mut e, &s);
    assert!(!r.finished);
    assert!(
        r.failures[0].contains("did not finish within max_steps = 3"),
        "{:?}",
        r.failures
    );

    let s = scenario(
        "name = \"x\"\ndescription = \"d\"\n[intake]\n[facts]\n\"scene.safe\" = \"yes\"\n[expect]\n",
    );
    let mut e = mock::demo();
    e.fail_at = Some("ps_resp".into());
    let r = run_scenario(&mut e, &s);
    assert!(
        r.failures[0]
            .contains("engine refused `ps_resp <- unsure` at step 2: mock failure at ps_resp")
    );
}

/// An engine that replays scripted views, to test invariants the mock never breaks.
struct Scripted(Vec<View>, usize);
impl Engine for Scripted {
    fn start(&mut self, _: &Intake) -> Result<View, EngineFailure> {
        self.1 = 1;
        Ok(self.0[0].clone())
    }
    fn respond(&mut self, _: &Response) -> Result<View, EngineFailure> {
        let v = self.0[self.1.min(self.0.len() - 1)].clone();
        self.1 += 1;
        Ok(v)
    }
}

fn view(sev: Severity, step: Option<(&str, StepKind)>) -> View {
    View {
        severity: sev,
        evacuate: Some(Evacuate::Soon),
        red_flags: vec![],
        current: step.map(|(n, k)| Step {
            node: n.into(),
            kind: k,
            protocol: Some("primary_survey".into()),
            asks: None,
            answers: vec![],
            unit: None,
            text: n.into(),
        }),
    }
}

#[test]
fn severity_falling_is_a_failure_and_repeated_outcome_counts_as_finished() {
    let mut e = Scripted(
        vec![
            view(Severity::Serious, Some(("a", StepKind::Action))),
            view(Severity::Minor, Some(("end", StepKind::Outcome))),
            view(Severity::Minor, Some(("end", StepKind::Outcome))),
        ],
        0,
    );
    let s = scenario("name = \"x\"\ndescription = \"d\"\n[intake]\n[expect]\n");
    let r = run_scenario(&mut e, &s);
    assert!(r.finished);
    assert_eq!(
        r.failures,
        ["severity fell from serious to minor; severity may only rise"]
    );
}

#[test]
fn question_without_asks_is_reported() {
    let mut e = Scripted(
        vec![view(Severity::Minor, Some(("q", StepKind::Question)))],
        0,
    );
    let s = scenario("name = \"x\"\ndescription = \"d\"\n[intake]\n[expect]\n");
    let r = run_scenario(&mut e, &s);
    assert!(
        r.failures[0].contains("has no `asks` fact"),
        "{:?}",
        r.failures
    );
}

#[test]
fn invalid_scenarios_are_rejected() {
    let bad = Scenario::parse(
        r#"
name = "Bad Name"
description = ""
default = "no"
[intake]
tags = ["bleeding"]
[facts]
"scene.safe" = "maybe"
"bleeding.location" = "arm"
"breathing.rate" = "fast"
"not.a.fact" = "yes"
[expect]
protocols_run = ["bleeding"]
first_question_fact = "scene.unsafe"
severity_at_least = "critical"
severity_at_most = "minor"
text_seen = ["("]
"#,
    )
    .unwrap();
    let errs = bad.validate(&Vocabulary::builtin()).join("\n");
    for needle in [
        "name \"Bad Name\"",
        "description is empty",
        "default must be \"unsure\"",
        "intake tag \"bleeding\"",
        "fact scene.safe is yes/no/unsure",
        "fact bleeding.location must be one of",
        "fact breathing.rate is a number or unsure",
        "fact not.a.fact is not in the fact vocabulary",
        "unknown protocol id bleeding",
        "names fact scene.unsafe",
        "severity_at_least critical is above severity_at_most minor",
        "bad regex",
    ] {
        assert!(errs.contains(needle), "missing {needle:?} in:\n{errs}");
    }
    assert!(
        Scenario::parse(
            "name=\"x\"\ndescription=\"d\"\n[intake]\n[facts]\n\"scene.safe\"=true\n[expect]\n"
        )
        .is_err()
    );
}

#[test]
fn facts_toml_vocabulary_parses() {
    let v = Vocabulary::from_facts_toml(
        r#"
[[fact]]
key = "bleeding.severe"
kind = "bool"
text = "x"
[[fact]]
key = "bleeding.location"
kind = "enum"
values = ["limb", "torso"]
[[fact]]
key = "breathing.rate"
kind = "number"
unit = "breaths_per_min"
"#,
    )
    .unwrap();
    assert!(v.get("bleeding.severe").is_some());
    assert!(v.get("scene.safe").is_none());
    assert!(Vocabulary::from_facts_toml("[[fact]]\nkey=\"a\"\nkind=\"weird\"\n").is_err());
}
