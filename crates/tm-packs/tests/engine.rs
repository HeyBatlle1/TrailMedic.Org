//! Engine behaviour on the fixture pack: scheduling, severity, unsure, recheck
//! bounds, errors, determinism, replay.

mod common;

use common::*;
use tm_engine::*;

fn view_json(v: &View) -> String {
    serde_json::to_string(v).unwrap()
}

#[test]
fn start_runs_primary_survey_first() {
    let pack = fixture_pack();
    let (session, view) = start(&pack, calm_intake()).unwrap();
    assert_eq!(session.events.len(), 1);
    assert_eq!(session.pack_hash, pack.hash());
    assert_eq!(session.engine_version, ENGINE_VERSION);
    let cur = view.current.as_ref().unwrap();
    assert_eq!(cur.protocol, "primary_survey");
    assert_eq!(cur.protocol_title, "Fixture primary survey");
    assert_eq!(cur.node, "ps_a");
    assert_eq!(cur.kind, NodeKind::Question);
    assert_eq!(cur.level, Level::Lay);
    assert_eq!(cur.review, Review::Unreviewed);
    assert_eq!(cur.visit, 1);
    let values: Vec<&str> = cur.answers.iter().map(|a| a.value.as_str()).collect();
    assert_eq!(values, ["yes", "no", "unsure"]);
    assert_eq!(cur.cite[0].title, "Fixture Source Manual");
    assert_eq!(cur.cite[0].locator, "Section 1");
    assert_eq!(view.severity_level, Severity::Minor);
    assert_eq!(view.evacuate, None);
    assert!(!view.done);
    assert!(view.pending_protocols.is_empty());
    assert_eq!(view.pack_hash, pack.hash());
}

#[test]
fn view_json_is_a_superset_of_the_old_ui_shape() {
    let pack = fixture_pack();
    let (_, view) = start(&pack, calm_intake()).unwrap();
    let v: serde_json::Value = serde_json::to_value(&view).unwrap();
    for key in [
        "severity_level",
        "immediate_actions",
        "assessment_steps",
        "red_flags",
        "next_steps",
        "current",
        "evacuate",
        "trail",
        "pack_hash",
        "engine_version",
    ] {
        assert!(v.get(key).is_some(), "missing {key}");
    }
    assert_eq!(v["severity_level"], "minor");
    assert_eq!(v["current"]["cite"][0]["title"], "Fixture Source Manual");
}

#[test]
fn full_walk_through_two_protocols() {
    let pack = fixture_pack();
    let (_, v) = run(&pack, calm_intake(), &[ev_answer("ps_a", "yes")]);
    assert_eq!(v.severity_level, Severity::Serious);
    assert_eq!(v.red_flags, ["Fixture flag A"]);
    assert_eq!(v.pending_protocols, ["loop_check"]);
    assert_eq!(v.current.as_ref().unwrap().node, "ps_act");
    assert_eq!(v.immediate_actions, ["Fixture action one"]);

    let (_, v) = run(
        &pack,
        calm_intake(),
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 5.0),
        ],
    );
    assert_eq!(v.severity_level, Severity::Critical);
    assert_eq!(v.red_flags, ["Fixture flag A", "Fixture rate low"]);
    let cur = v.current.as_ref().unwrap();
    assert_eq!(cur.node, "ps_out");
    assert_eq!(cur.evacuate, Some(Evacuate::Soon));
    assert_eq!(v.evacuate, Some(Evacuate::Soon));
    assert_eq!(v.next_steps, ["Fixture outcome: primary done"]);

    let (_, v) = run(
        &pack,
        calm_intake(),
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 5.0),
            ev_done("ps_out"),
            ev_answer("lp_color", "green"),
            ev_done("lp_ok"),
        ],
    );
    assert!(v.done);
    assert!(v.current.is_none());
    assert!(v.pending_protocols.is_empty());
    // Evacuation keeps the most urgent value: soon (primary) beats self (loop).
    assert_eq!(v.evacuate, Some(Evacuate::Soon));
    assert_eq!(v.severity_level, Severity::Critical);
    assert_eq!(v.trail.len(), 6);
    assert_eq!(v.trail[2].outcome, "5 per_min");
    assert_eq!(v.trail[2].value.as_deref(), Some("5"));
}

#[test]
fn no_answer_skips_straight_to_outcome() {
    let pack = fixture_pack();
    let (_, v) = run(
        &pack,
        calm_intake(),
        &[ev_answer("ps_a", "no"), ev_done("ps_out")],
    );
    assert!(v.done);
    assert_eq!(v.severity_level, Severity::Minor);
    assert!(v.red_flags.is_empty());
}

#[test]
fn finished_session_rejects_more_events() {
    let pack = fixture_pack();
    let (s, _) = run(
        &pack,
        calm_intake(),
        &[ev_answer("ps_a", "no"), ev_done("ps_out")],
    );
    assert_eq!(
        apply(&pack, s, ev_done("ps_out")).unwrap_err(),
        EngineError::Finished
    );
}

// --- unsure and skip ----------------------------------------------------------------

/// Everything but the trail (which records *how* the person got there).
fn without_trail(mut v: View) -> View {
    v.trail.clear();
    v
}

#[test]
fn unsure_routes_like_the_worst_answer() {
    let pack = fixture_pack();
    let (_, yes) = run(&pack, calm_intake(), &[ev_answer("ps_a", "yes")]);
    let (_, unsure) = run(&pack, calm_intake(), &[ev_answer("ps_a", "unsure")]);
    let (_, skip) = run(&pack, calm_intake(), &[ev_skip("ps_a")]);
    assert_eq!(unsure.current, yes.current);
    assert_eq!(unsure.severity_level, yes.severity_level);
    assert_eq!(unsure.pending_protocols, yes.pending_protocols);
    assert_eq!(without_trail(skip.clone()), without_trail(unsure));
    assert_eq!(skip.trail[0].outcome, "skipped, treated as: Not sure");
    assert_eq!(skip.trail[0].value.as_deref(), Some("unsure"));
}

#[test]
fn unsure_on_enum_question_routes_like_the_worst_value() {
    let pack = fixture_pack();
    let pre = [
        ev_answer("ps_a", "yes"),
        ev_done("ps_act"),
        ev_measure("ps_rate", 15.0),
        ev_done("ps_out"),
    ];
    let mut with = pre.to_vec();
    with.push(ev_answer("lp_color", "red"));
    let (_, red) = run(&pack, calm_intake(), &with);
    with.pop();
    with.push(ev_skip("lp_color"));
    let (_, skip) = run(&pack, calm_intake(), &with);
    assert_eq!(skip.current, red.current);
    assert_eq!(skip.severity_level, red.severity_level);
}

#[test]
fn skipped_measure_takes_the_worst_range() {
    let pack = fixture_pack();
    let pre = [ev_answer("ps_a", "yes"), ev_done("ps_act")];
    let mut a = pre.to_vec();
    a.push(ev_skip("ps_rate"));
    let (_, v) = run(&pack, calm_intake(), &a);
    assert_eq!(v.severity_level, Severity::Critical);
    assert!(v.red_flags.contains(&"Fixture rate low".to_string()));
    assert_eq!(v.trail.last().unwrap().event, TrailEvent::Skip);
}

#[test]
fn measure_ranges_first_match_wins_with_fixed_point_bounds() {
    let pack = fixture_pack();
    let case = |x: f64| {
        let (_, v) = run(
            &pack,
            calm_intake(),
            &[
                ev_answer("ps_a", "yes"),
                ev_done("ps_act"),
                ev_measure("ps_rate", x),
            ],
        );
        v.red_flags.last().cloned().unwrap_or_default()
    };
    assert_eq!(case(9.0), "Fixture rate low"); // max is inclusive
    assert_eq!(case(9.0004), "Fixture rate low"); // rounds to 9.000
    assert_eq!(case(9.0005), "Fixture flag A"); // rounds to 9.001: normal
    assert_eq!(case(-3.0), "Fixture rate low");
    assert_eq!(case(30.4), "Fixture flag A");
    assert_eq!(case(30.5), "Fixture rate high"); // min is inclusive
    assert_eq!(case(1e9), "Fixture rate high");
}

#[test]
fn bad_measurements_are_clean_errors() {
    let pack = fixture_pack();
    let (s, _) = run(
        &pack,
        calm_intake(),
        &[ev_answer("ps_a", "yes"), ev_done("ps_act")],
    );
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e13] {
        let err = apply(&pack, s.clone(), ev_measure("ps_rate", bad)).unwrap_err();
        assert!(
            matches!(err, EngineError::BadMeasure { .. }),
            "{bad}: {err:?}"
        );
    }
}

#[test]
fn skipped_action_still_moves_on() {
    let pack = fixture_pack();
    let (_, v) = run(
        &pack,
        calm_intake(),
        &[ev_answer("ps_a", "yes"), ev_skip("ps_act")],
    );
    assert_eq!(v.current.unwrap().node, "ps_rate");
    assert_eq!(v.trail[1].outcome, "skipped");
}

// --- severity -------------------------------------------------------------------------

#[test]
fn severity_never_drops() {
    let pack = fixture_pack();
    // Critical from the measure, then a moderate answer later: stays critical.
    let (_, v) = run(
        &pack,
        calm_intake(),
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 5.0),
            ev_done("ps_out"),
            ev_answer("lp_color", "blue"),
        ],
    );
    assert_eq!(v.severity_level, Severity::Critical);
}

// --- recheck loops ------------------------------------------------------------------

#[test]
fn recheck_loop_is_bounded_by_max_visits() {
    let pack = fixture_pack();
    let mut evs = vec![
        ev_answer("ps_a", "yes"),
        ev_done("ps_act"),
        ev_measure("ps_rate", 15.0),
        ev_done("ps_out"),
        ev_answer("lp_color", "red"),
        ev_done("lp_act"),
    ];
    // Three visits to the recheck node, each answered "no".
    for visit in 1..=3 {
        let (_, v) = run(&pack, calm_intake(), &evs);
        let cur = v.current.unwrap();
        assert_eq!(cur.node, "lp_recheck");
        assert_eq!(cur.visit, visit);
        assert_eq!(cur.max_visits, Some(3));
        evs.push(ev_answer("lp_recheck", "no"));
        evs.push(ev_done("lp_act"));
    }
    // The fourth attempt to enter it goes to after_max instead.
    let (_, v) = run(&pack, calm_intake(), &evs);
    let cur = v.current.unwrap();
    assert_eq!(cur.node, "lp_evac");
    assert_eq!(v.evacuate, Some(Evacuate::Now));
    let limit = v
        .trail
        .iter()
        .find(|t| t.event == TrailEvent::VisitLimit)
        .unwrap();
    assert_eq!(limit.node, "lp_recheck");
    // The repeated action is listed once, not three times.
    assert_eq!(v.assessment_steps, ["Fixture action two"]);
}

#[test]
fn recheck_can_exit_normally() {
    let pack = fixture_pack();
    let (_, v) = run(
        &pack,
        calm_intake(),
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 15.0),
            ev_done("ps_out"),
            ev_answer("lp_color", "red"),
            ev_done("lp_act"),
            ev_answer("lp_recheck", "yes"),
        ],
    );
    assert_eq!(v.current.unwrap().node, "lp_ok");
}

// --- scheduling -------------------------------------------------------------------------

#[test]
fn protocols_run_by_priority_then_id() {
    let pack = fixture_pack();
    let mut intake = calm_intake();
    intake.tags = vec!["fx:tie".into(), "fx:intake".into()];
    let (_, v) = start(&pack, intake.clone()).unwrap();
    assert_eq!(v.pending_protocols, ["intake_tag", "tie_alpha", "tie_beta"]);
    // An answer that adds a tag slots its protocol in by priority.
    let (_, v) = run(&pack, intake, &[ev_answer("ps_a", "yes")]);
    assert_eq!(
        v.pending_protocols,
        ["intake_tag", "loop_check", "tie_alpha", "tie_beta"]
    );
}

#[test]
fn a_protocol_runs_at_most_once() {
    let pack = fixture_pack();
    let mut intake = calm_intake();
    intake.tags = vec!["fx:intake".into()];
    // ps_a yes queues loop_check; intake_tag's yes adds the same tag again.
    let (_, v) = run(
        &pack,
        intake,
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 15.0),
            ev_done("ps_out"),
            ev_answer("it_b", "yes"),
        ],
    );
    assert_eq!(v.pending_protocols, ["loop_check"]);
}

#[test]
fn intake_derives_tags_and_unknown_is_never_the_fine_case() {
    assert_eq!(
        intake_tags(&Intake::default()),
        [
            "intake:responsive_unknown",
            "intake:breathing_unknown",
            "intake:bleeding_unknown",
            "age:unknown"
        ]
    );
    assert_eq!(intake_tags(&calm_intake()), ["age:adult"]);
    let bad = Intake {
        conscious: Some(false),
        breathing: Some(false),
        obvious_bleeding: Some(true),
        age_band: Some(AgeBand::OlderAdult),
        ..Intake::default()
    };
    assert_eq!(
        intake_tags(&bad),
        [
            "intake:unresponsive",
            "intake:not_breathing",
            "intake:bleeding",
            "age:older_adult"
        ]
    );

    // The fixture's intake_tag protocol triggers on intake:unresponsive.
    let pack = fixture_pack();
    let (_, v) = start(&pack, bad).unwrap();
    assert_eq!(v.pending_protocols, ["intake_tag"]);
    assert_eq!(v.current.unwrap().protocol, "primary_survey");
}

#[test]
fn mechanism_is_stored_but_never_used() {
    let pack = fixture_pack();
    let mut a = calm_intake();
    a.mechanism = Some("fell from a fixture ledge".into());
    let b = calm_intake();
    let evs = [ev_answer("ps_a", "yes"), ev_done("ps_act")];
    let (sa, va) = run(&pack, a, &evs);
    let (_, vb) = run(&pack, b, &evs);
    assert_eq!(view_json(&va), view_json(&vb));
    let json = serde_json::to_string(&sa).unwrap();
    assert!(json.contains("fell from a fixture ledge"));
}

#[test]
fn bad_intake_is_rejected() {
    let pack = fixture_pack();
    let mut i = calm_intake();
    i.tags = vec!["Not A Tag".into()];
    assert!(matches!(start(&pack, i), Err(EngineError::BadIntake(_))));
    let mut i = calm_intake();
    i.mechanism = Some("x".repeat(MAX_MECHANISM_BYTES + 1));
    assert!(matches!(start(&pack, i), Err(EngineError::BadIntake(_))));
    let mut i = calm_intake();
    i.tags = (0..=MAX_INTAKE_TAGS).map(|n| format!("t{n}")).collect();
    assert!(matches!(start(&pack, i), Err(EngineError::BadIntake(_))));
}

// --- errors -------------------------------------------------------------------------

#[test]
fn unknown_and_stale_nodes_are_clean_errors() {
    let pack = fixture_pack();
    let (s, _) = start(&pack, calm_intake()).unwrap();
    assert_eq!(
        apply(&pack, s.clone(), ev_answer("no_such_node", "yes")).unwrap_err(),
        EngineError::UnknownNode("no_such_node".into())
    );
    assert_eq!(
        apply(&pack, s.clone(), ev_answer("lp_color", "red")).unwrap_err(),
        EngineError::StaleNode {
            expected: "ps_a".into(),
            got: "lp_color".into()
        }
    );
    assert!(matches!(
        apply(&pack, s.clone(), ev_done("ps_a")).unwrap_err(),
        EngineError::WrongEvent { .. }
    ));
    assert!(matches!(
        apply(&pack, s.clone(), ev_measure("ps_a", 3.0)).unwrap_err(),
        EngineError::WrongEvent { .. }
    ));
    assert!(matches!(
        apply(&pack, s.clone(), ev_answer("ps_a", "maybe")).unwrap_err(),
        EngineError::UnknownAnswer { .. }
    ));
    assert_eq!(
        apply(
            &pack,
            s,
            Event::Start {
                intake: calm_intake()
            }
        )
        .unwrap_err(),
        EngineError::AlreadyStarted
    );
}

#[test]
fn events_before_start_are_rejected() {
    let pack = fixture_pack();
    let s = Session::new(&pack);
    assert_eq!(
        apply(&pack, s.clone(), ev_answer("ps_a", "yes")).unwrap_err(),
        EngineError::NotStarted
    );
    assert_eq!(replay(&pack, &s).unwrap_err(), EngineError::NotStarted);
}

#[test]
fn a_session_only_replays_against_its_own_pack() {
    let pack = fixture_pack();
    let (mut s, _) = start(&pack, calm_intake()).unwrap();
    s.pack_hash = "0".repeat(64);
    assert!(matches!(
        replay(&pack, &s),
        Err(EngineError::PackMismatch { .. })
    ));
    assert!(matches!(
        apply(&pack, s, ev_answer("ps_a", "yes")),
        Err(EngineError::PackMismatch { .. })
    ));
}

#[test]
fn replay_names_the_bad_event() {
    let pack = fixture_pack();
    let (mut s, _) = run(&pack, calm_intake(), &[ev_answer("ps_a", "yes")]);
    s.events.push(ev_answer("ps_a", "yes")); // stale: ps_act is current now
    match replay(&pack, &s).unwrap_err() {
        e @ EngineError::AtEvent { index: 2, .. } => assert_eq!(e.code(), "stale_node"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn error_codes_are_stable() {
    assert_eq!(EngineError::NotStarted.code(), "not_started");
    assert_eq!(EngineError::UnknownNode("x".into()).code(), "unknown_node");
    assert_eq!(EngineError::Internal("x").code(), "internal");
}

// --- determinism and replay ------------------------------------------------------------

#[test]
fn same_events_give_byte_identical_view_json() {
    let pack = fixture_pack();
    let evs = [
        ev_answer("ps_a", "yes"),
        ev_done("ps_act"),
        ev_measure("ps_rate", 31.25),
        ev_done("ps_out"),
    ];
    let (_, a) = run(&pack, calm_intake(), &evs);
    let (_, b) = run(&pack, calm_intake(), &evs);
    let c = replay(&pack, &run(&pack, calm_intake(), &evs).0).unwrap();
    // A pack rebuilt from source is the same pack.
    let pack2 = fixture_pack();
    let (_, d) = run(&pack2, calm_intake(), &evs);
    let ja = view_json(&a);
    assert_eq!(ja, view_json(&b));
    assert_eq!(ja, view_json(&c));
    assert_eq!(ja, view_json(&d));
}

#[test]
fn replay_equals_sequential_apply_at_every_step() {
    let pack = fixture_pack();
    let evs = [
        ev_answer("ps_a", "unsure"),
        ev_done("ps_act"),
        ev_skip("ps_rate"),
        ev_done("ps_out"),
        ev_answer("lp_color", "blue"),
        ev_done("lp_act"),
        ev_answer("lp_recheck", "no"),
        ev_done("lp_act"),
        ev_answer("lp_recheck", "yes"),
        ev_done("lp_ok"),
    ];
    let (mut s, _) = start(&pack, calm_intake()).unwrap();
    for ev in evs {
        let (s2, v) = apply(&pack, s, ev).unwrap();
        assert_eq!(view_json(&replay(&pack, &s2).unwrap()), view_json(&v));
        s = s2;
    }
}

#[test]
fn session_json_round_trips_and_has_a_stable_shape() {
    let pack = fixture_pack();
    let (s, v) = run(
        &pack,
        calm_intake(),
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 12.5),
        ],
    );
    let json = serde_json::to_string(&s).unwrap();
    assert!(
        json.contains(r#"{"type":"answer","node":"ps_a","value":"yes"}"#),
        "{json}"
    );
    assert!(
        json.contains(r#"{"type":"measure","node":"ps_rate","value":12.5}"#),
        "{json}"
    );
    assert!(json.contains(r#""type":"start","intake":{"#), "{json}");
    let back: Session = serde_json::from_str(&json).unwrap();
    assert_eq!(view_json(&replay(&pack, &back).unwrap()), view_json(&v));
}

#[test]
fn unknown_fields_in_events_are_rejected() {
    assert!(
        serde_json::from_str::<Event>(r#"{"type":"answer","node":"a","value":"yes","extra":1}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<Event>(r#"{"type":"teleport","node":"a"}"#).is_err());
    assert!(serde_json::from_str::<Intake>(r#"{"concious":true}"#).is_err());
}

/// A golden View for one fixed walk. If this changes, the engine's output changed:
/// make sure that was intended, then regenerate with `UPDATE_GOLDEN=1 cargo test`.
#[test]
fn golden_view() {
    let pack = fixture_pack();
    let mut intake = calm_intake();
    intake.tags = vec!["fx:tie".into()];
    let (_, v) = run(
        &pack,
        intake,
        &[
            ev_answer("ps_a", "yes"),
            ev_done("ps_act"),
            ev_measure("ps_rate", 31.25),
            ev_done("ps_out"),
            ev_skip("lp_color"),
        ],
    );
    let actual = serde_json::to_string_pretty(&v).unwrap() + "\n";
    let path = fixture_dir().join("../golden_view.json");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    }
    let expected =
        std::fs::read_to_string(&path).expect("golden file exists (run with UPDATE_GOLDEN=1)");
    assert_eq!(actual, expected);
}
