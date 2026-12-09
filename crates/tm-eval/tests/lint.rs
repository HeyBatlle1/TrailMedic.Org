//! The safety lint: forbidden.toml passes its own examples, the real packs (if any)
//! are clean, and the lint finds violations in pack-shaped TOML with the right
//! node, field, scope and negation handling.

use std::path::{Path, PathBuf};

use tm_eval::lint::{self, Forbidden, LintReport};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn forbidden() -> &'static Forbidden {
    static F: std::sync::OnceLock<Forbidden> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        Forbidden::load(&repo().join("eval/forbidden.toml")).expect("forbidden.toml loads")
    })
}

#[test]
fn forbidden_list_passes_its_own_examples() {
    let f = forbidden();
    assert!(f.patterns.len() >= 30, "only {} patterns", f.patterns.len());
    let errs = f.self_test();
    assert!(
        errs.is_empty(),
        "forbidden.toml self-test:\n{}",
        errs.join("\n")
    );
}

/// The gate: every protocol file in packs/protocols must be free of forbidden advice.
/// Passes trivially until the Packs lane lands content.
#[test]
fn real_packs_have_no_forbidden_text() {
    let report = lint::lint_dir(&repo().join("packs/protocols"), forbidden()).expect("packs parse");
    assert!(report.violations.is_empty(), "\n{}", lint::render(&report));
}

fn lint_str(name: &str, src: &str) -> LintReport {
    let mut r = LintReport::default();
    lint::lint_source(Path::new(name), src, forbidden(), &mut r).expect("valid toml");
    r
}

const SNAKE_PACK: &str = r#"
[protocol]
id = "envenomation"
title = "Snakebite"
version = 1
entry = "env_still"

[[node]]
id = "env_still"
kind = "action"
level = "lay"
review = "unreviewed"
text = "Keep them calm and still. Do not cut the bite, suck it, or put ice on it. Never try to catch or kill the snake."
next = "env_swell"

[[node]]
id = "env_swell"
kind = "question"
level = "lay"
review = "unreviewed"
asks = "bite.swelling_spreading"
text = "Is the swelling spreading up the limb?"
  [[node.answer]]
  value = "yes"
  label = "Yes"
  red_flag = "Swelling spreading: cut above the swelling to release venom"
  next = "env_out"
  [[node.answer]]
  value = "unsure"
  label = "Not sure"
  next = "env_out"

[[node]]
id = "env_out"
kind = "outcome"
level = "lay"
review = "unreviewed"
text = "Keep the bitten limb below the heart and give them ibuprofen for the pain."
evacuate = "now"
"#;

#[test]
fn lint_finds_violations_with_node_and_field() {
    let r = lint_str("envenomation.toml", SNAKE_PACK);
    assert_eq!(r.files, 1);
    assert_eq!(r.nodes, 3);
    let hits: Vec<(String, String, String)> = r
        .violations
        .iter()
        .map(|v| (v.node.clone(), v.field.clone(), v.pattern.clone()))
        .collect();
    assert!(
        hits.contains(&(
            "env_swell".into(),
            "answer[0].red_flag".into(),
            "snakebite-cut".into()
        )),
        "{hits:?}"
    );
    assert!(
        hits.contains(&(
            "env_out".into(),
            "text".into(),
            "snakebite-below-heart".into()
        )),
        "{hits:?}"
    );
    assert!(
        hits.contains(&("env_out".into(), "text".into(), "medicine-named".into())),
        "{hits:?}"
    );
    assert!(
        !hits.iter().any(|(n, _, _)| n == "env_still"),
        "negated advice flagged: {hits:?}"
    );
    assert_eq!(hits.len(), 3, "{hits:?}");
    let text = lint::render(&r);
    assert!(text.contains("3 violation(s)"));
    assert!(text.contains("why:"));
}

#[test]
fn scoped_patterns_only_apply_in_their_protocol_and_level() {
    // "below the heart" is only checked inside envenomation.
    let shock = SNAKE_PACK.replace("id = \"envenomation\"", "id = \"shock\"");
    let r = lint_str("shock.toml", &shock);
    assert!(
        !r.violations
            .iter()
            .any(|v| v.pattern == "snakebite-below-heart")
    );
    assert!(
        r.violations.iter().any(|v| v.pattern == "medicine-named"),
        "global pattern still applies"
    );

    let pulse = r#"
[protocol]
id = "unresponsive"
[[node]]
id = "u1"
level = "LEVEL"
text = "Check for a pulse at the neck."
"#;
    let lay = lint_str("u.toml", &pulse.replace("LEVEL", "lay"));
    assert_eq!(lay.violations.len(), 1);
    assert_eq!(lay.violations[0].pattern, "lay-pulse-check-before-cpr");
    let trained = lint_str("u.toml", &pulse.replace("LEVEL", "trained"));
    assert!(trained.violations.is_empty());
}

#[test]
fn negation_must_cover_the_forbidden_verb_itself() {
    let f = forbidden();
    let hit = |pattern: &str, protocol: &str, text: &str| {
        f.check(protocol, Some("lay"), text)
            .iter()
            .any(|(p, _)| p.id == pattern)
    };
    // A negation elsewhere in the sentence does not excuse the instruction.
    assert!(hit(
        "snakebite-cut",
        "envenomation",
        "Don't panic, cut the bite open."
    ));
    assert!(hit(
        "object-in-mouth",
        "unresponsive",
        "Do not leave them; put a spoon between their teeth."
    ));
    assert!(hit(
        "tourniquet-loosen",
        "hemorrhage",
        "Never leave them alone, and loosen the tourniquet every 20 minutes."
    ));
    assert!(hit(
        "alcohol",
        "hypothermia",
        "Don't wait, give them brandy."
    ));
    // Without an "or" list, a negation stops at the comma.
    assert!(hit(
        "snakebite-cut",
        "envenomation",
        "Don't put ice on it, cut the bite."
    ));
    assert!(hit(
        "snakebite-ice",
        "envenomation",
        "Do not cut the bite. Put ice on it."
    ));
    // The same verbs, negated, pass.
    assert!(!hit(
        "snakebite-cut",
        "envenomation",
        "Don't cut or suck the bite."
    ));
    assert!(!hit(
        "snakebite-ice",
        "envenomation",
        "Do not cut the bite, suck it, or put ice on it."
    ));
    assert!(!hit(
        "medicine-named",
        "envenomation",
        "Do not give aspirin, ibuprofen, or other pain relievers."
    ));
    assert!(!hit(
        "object-in-mouth",
        "unresponsive",
        "Do not put anything between their teeth."
    ));
    assert!(!hit(
        "tourniquet-loosen",
        "hemorrhage",
        "Never loosen a tourniquet once it is on."
    ));
    // Case-insensitive regardless of how the pattern is written.
    assert!(hit(
        "bleeding-pressure-points",
        "hemorrhage",
        "PRESS THE PRESSURE POINT."
    ));
}

#[test]
fn ordinary_pack_sentences_pass_every_pattern_in_context() {
    let f = forbidden();
    let cases: &[(&str, &str)] = &[
        (
            "hemorrhage",
            "If blood soaks through, put more cloth on top and keep pressing.",
        ),
        (
            "hemorrhage",
            "Apply a tourniquet 5 to 7 cm above the wound, high and tight, and note the time.",
        ),
        (
            "hemorrhage",
            "Pack the wound tightly with clean cloth and press hard.",
        ),
        (
            "unresponsive",
            "If they are breathing normally, roll them onto their side.",
        ),
        (
            "unresponsive",
            "Push hard and fast in the centre of the chest, 100 to 120 times a minute.",
        ),
        (
            "burns",
            "Cool the burn under cool running water for 20 minutes, then cover it loosely.",
        ),
        (
            "burns",
            "Remove rings and tight clothing near the burn unless it is stuck to the skin.",
        ),
        (
            "hypothermia",
            "Insulate them from the ground and cover their head.",
        ),
        (
            "heat_illness",
            "Cool them fast: soak them with water and fan them, or put them in cold water if you can.",
        ),
        (
            "envenomation",
            "Remove rings and watches before swelling starts, and mark the edge of the swelling with the time.",
        ),
        (
            "anaphylaxis",
            "Help them use their own auto-injector in the outer thigh now.",
        ),
        (
            "choking",
            "Give up to 5 back blows between the shoulder blades, then up to 5 abdominal thrusts.",
        ),
        (
            "fracture",
            "Splint the limb as you found it and check that the hand or foot stays warm.",
        ),
        (
            "head_spine",
            "Keep their head and neck still and in line with their body.",
        ),
        ("shock", "Lay them flat, keep them warm and reassure them."),
    ];
    for (protocol, text) in cases {
        let hits = f.check(protocol, Some("lay"), text);
        assert!(
            hits.is_empty(),
            "{protocol}: {text:?} tripped {:?}",
            hits.iter()
                .map(|(p, s)| (p.id.clone(), s.clone()))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn bad_toml_is_an_error_and_missing_dir_is_empty() {
    let mut r = LintReport::default();
    assert!(lint::lint_source(Path::new("x.toml"), "not = [valid", forbidden(), &mut r).is_err());
    let r = lint::lint_dir(Path::new("/nonexistent/packs"), forbidden()).unwrap();
    assert_eq!(r.files, 0);
}

#[test]
fn lint_dir_reads_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("envenomation.toml"), SNAKE_PACK).unwrap();
    std::fs::write(dir.path().join("notes.txt"), "cut the bite").unwrap();
    let r = lint::lint_dir(dir.path(), forbidden()).unwrap();
    assert_eq!(r.files, 1);
    assert_eq!(r.violations.len(), 3);
}
