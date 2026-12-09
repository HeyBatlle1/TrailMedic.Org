//! Property tests: random walks through the fixture pack and random junk events.

mod common;

use common::*;
use proptest::prelude::*;
use tm_engine::*;

fn intake_strategy() -> impl Strategy<Value = Intake> {
    (
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(prop_oneof![
            Just(AgeBand::Infant),
            Just(AgeBand::Child),
            Just(AgeBand::Adult),
            Just(AgeBand::OlderAdult)
        ]),
        proptest::sample::subsequence(vec!["fx:intake", "fx:tie", "fx:loop", "other:tag"], 0..=4),
        proptest::option::of("[ -~]{0,40}"),
    )
        .prop_map(
            |(conscious, breathing, obvious_bleeding, age_band, tags, mechanism)| Intake {
                conscious,
                breathing,
                obvious_bleeding,
                age_band,
                tags: tags.into_iter().map(String::from).collect(),
                mechanism,
            },
        )
}

/// Walk the pack choosing among the valid events at each step.
fn walk(pack: &Pack, intake: Intake, choices: &[u8]) -> Vec<(Session, View)> {
    let (mut s, mut v) = start(pack, intake).unwrap();
    let mut out = vec![(s.clone(), v.clone())];
    for c in choices {
        let evs = valid_events(pack, &v);
        if evs.is_empty() {
            break;
        }
        let ev = evs[*c as usize % evs.len()].clone();
        let (s2, v2) = apply(pack, s, ev).unwrap();
        s = s2;
        v = v2;
        out.push((s.clone(), v.clone()));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Severity, evacuation urgency and red flags only ever grow.
    #[test]
    fn severity_and_evacuation_are_monotonic(intake in intake_strategy(), choices in proptest::collection::vec(any::<u8>(), 0..60)) {
        let pack = fixture_pack();
        let steps = walk(&pack, intake, &choices);
        for pair in steps.windows(2) {
            let (a, b) = (&pair[0].1, &pair[1].1);
            prop_assert!(b.severity_level >= a.severity_level);
            prop_assert!(b.evacuate >= a.evacuate);
            prop_assert!(b.red_flags.starts_with(&a.red_flags));
            prop_assert!(b.trail.len() > a.trail.len());
        }
    }

    /// Replaying the final session gives exactly the View the last apply returned,
    /// and running the same walk twice gives identical JSON.
    #[test]
    fn replay_matches_apply_and_is_deterministic(intake in intake_strategy(), choices in proptest::collection::vec(any::<u8>(), 0..60)) {
        let pack = fixture_pack();
        let a = walk(&pack, intake.clone(), &choices);
        let b = walk(&pack, intake, &choices);
        let (s, v) = a.last().unwrap();
        let replayed = replay(&pack, s).unwrap();
        prop_assert_eq!(serde_json::to_string(&replayed).unwrap(), serde_json::to_string(v).unwrap());
        prop_assert_eq!(
            serde_json::to_string(&b.last().unwrap().1).unwrap(),
            serde_json::to_string(v).unwrap()
        );
    }

    /// Every walk ends: with enough steps the session is always finished.
    #[test]
    fn every_walk_terminates(intake in intake_strategy(), choices in proptest::collection::vec(any::<u8>(), 200)) {
        let pack = fixture_pack();
        let steps = walk(&pack, intake, &choices);
        prop_assert!(steps.last().unwrap().1.done);
    }
}

fn junk_event() -> impl Strategy<Value = Event> {
    let node = prop_oneof![
        Just("ps_a".to_string()),
        Just("ps_act".to_string()),
        Just("ps_rate".to_string()),
        Just("ps_out".to_string()),
        Just("lp_color".to_string()),
        Just("lp_recheck".to_string()),
        Just("lp_act".to_string()),
        "[a-z_]{0,12}",
        ".{0,8}",
    ];
    let value = prop_oneof![
        Just("yes".to_string()),
        Just("no".to_string()),
        Just("unsure".to_string()),
        Just("red".to_string()),
        ".{0,8}",
    ];
    let num = prop_oneof![
        any::<f64>(),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(-0.0),
        Just(9.0),
        Just(30.5),
        -1e15f64..1e15f64,
    ];
    prop_oneof![
        (node.clone(), value).prop_map(|(node, value)| Event::Answer { node, value }),
        (node.clone(), num).prop_map(|(node, value)| Event::Measure { node, value }),
        node.clone().prop_map(|node| Event::Done { node }),
        node.prop_map(|node| Event::Skip { node }),
        intake_strategy().prop_map(|intake| Event::Start { intake }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Arbitrary event streams never panic; a rejected event leaves the session as it was.
    #[test]
    fn junk_events_never_panic(intake in intake_strategy(), events in proptest::collection::vec(junk_event(), 0..80)) {
        let pack = fixture_pack();
        let (mut s, _) = start(&pack, intake).unwrap();
        for ev in events {
            let before = s.clone();
            match apply(&pack, s, ev) {
                Ok((s2, v)) => {
                    prop_assert_eq!(&replay(&pack, &s2).unwrap(), &v);
                    s = s2;
                }
                Err(e) => {
                    prop_assert!(!e.code().is_empty());
                    prop_assert_eq!(replay(&pack, &before).is_ok(), true);
                    s = before;
                }
            }
        }
    }

    /// Arbitrary JSON thrown at the session parser never panics.
    #[test]
    fn junk_session_json_never_panics(text in ".{0,200}") {
        let pack = fixture_pack();
        if let Ok(s) = serde_json::from_str::<Session>(&text) {
            let _ = replay(&pack, &s);
        }
    }
}
