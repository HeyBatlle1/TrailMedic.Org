//! Every validation rule has a test that breaks exactly that rule in the fixture pack
//! and checks the validator names it.

mod common;

use common::*;
use tm_engine::*;

/// Mutate the fixture, validate, and require an error matching `want`.
fn rejects(mutate: impl FnOnce(&mut PackData), want: impl Fn(&ErrorKind) -> bool) {
    let mut d = fixture_data();
    mutate(&mut d);
    match Pack::new(d) {
        Ok(_) => panic!("pack should have been rejected"),
        Err(errs) => assert!(
            errs.kinds().any(&want),
            "expected error not found; got:\n{errs}"
        ),
    }
}

#[test]
fn fixture_is_valid() {
    let p = fixture_pack();
    assert_eq!(p.protocols().count(), 5);
    assert_eq!(p.hash().len(), 64);
}

#[test]
fn reports_every_problem_at_once() {
    let mut d = fixture_data();
    node_mut(&mut d, "ps_a").cite.clear();
    node_mut(&mut d, "lp_act").level = None;
    let errs = Pack::new(d).unwrap_err();
    assert!(errs.kinds().any(|k| *k == ErrorKind::NoCitation));
    assert!(errs.kinds().any(|k| *k == ErrorKind::MissingField("level")));
    let text = errs.to_string();
    assert!(
        text.contains("protocol primary_survey / node ps_a"),
        "{text}"
    );
}

// --- pack level ---------------------------------------------------------------

#[test]
fn unsupported_format() {
    rejects(
        |d| d.format = 99,
        |k| matches!(k, ErrorKind::UnsupportedFormat { found: 99, .. }),
    );
}

#[test]
fn missing_primary_survey() {
    rejects(
        |d| {
            let p = proto_mut(d, "primary_survey");
            p.id = "first".into();
            p.priority = 1;
        },
        |k| *k == ErrorKind::MissingPrimarySurvey,
    );
}

#[test]
fn primary_survey_priority_must_be_zero() {
    rejects(
        |d| proto_mut(d, "primary_survey").priority = 3,
        |k| *k == ErrorKind::PrimarySurveyPriority,
    );
}

#[test]
fn priority_zero_is_reserved() {
    rejects(
        |d| proto_mut(d, "loop_check").priority = 0,
        |k| *k == ErrorKind::PriorityZeroReserved,
    );
}

#[test]
fn version_must_be_positive() {
    rejects(
        |d| proto_mut(d, "loop_check").version = 0,
        |k| *k == ErrorKind::BadVersion,
    );
}

// --- ids --------------------------------------------------------------------

#[test]
fn bad_protocol_id() {
    rejects(
        |d| proto_mut(d, "tie_beta").id = "Tie-Beta".into(),
        |k| {
            matches!(
                k,
                ErrorKind::BadId {
                    what: "protocol id",
                    ..
                }
            )
        },
    );
}

#[test]
fn bad_node_id() {
    rejects(
        |d| {
            node_mut(d, "tb_out").id = "tb out".into();
            proto_mut(d, "tie_beta").entry = "tb out".into();
        },
        |k| {
            matches!(
                k,
                ErrorKind::BadId {
                    what: "node id",
                    ..
                }
            )
        },
    );
}

#[test]
fn overlong_id() {
    let long = "a".repeat(65);
    rejects(
        move |d| {
            node_mut(d, "tb_out").id = long.clone();
            proto_mut(d, "tie_beta").entry = long;
        },
        |k| {
            matches!(
                k,
                ErrorKind::BadId {
                    what: "node id",
                    ..
                }
            )
        },
    );
}

#[test]
fn bad_source_id() {
    rejects(
        |d| d.sources[0].id = "Fixture Src".into(),
        |k| {
            matches!(
                k,
                ErrorKind::BadId {
                    what: "source id",
                    ..
                }
            )
        },
    );
}

#[test]
fn bad_fact_key() {
    rejects(
        |d| d.facts[0].key = "FX-A".into(),
        |k| {
            matches!(
                k,
                ErrorKind::BadId {
                    what: "fact key",
                    ..
                }
            )
        },
    );
}

#[test]
fn duplicate_node_id_across_protocols() {
    rejects(
        |d| {
            node_mut(d, "tb_out").id = "ta_out".into();
            proto_mut(d, "tie_beta").entry = "ta_out".into();
        },
        |k| matches!(k, ErrorKind::DuplicateId { what: "node", .. }),
    );
}

#[test]
fn duplicate_protocol_id() {
    rejects(
        |d| {
            let mut p = proto_mut(d, "tie_beta").clone();
            for n in &mut p.nodes {
                n.id = format!("{}_x", n.id);
            }
            p.entry = "tb_out_x".into();
            d.protocols.push(p);
        },
        |k| {
            matches!(
                k,
                ErrorKind::DuplicateId {
                    what: "protocol",
                    ..
                }
            )
        },
    );
}

#[test]
fn duplicate_source() {
    rejects(
        |d| {
            let s = d.sources[0].clone();
            d.sources.push(s);
        },
        |k| matches!(k, ErrorKind::DuplicateId { what: "source", .. }),
    );
}

#[test]
fn duplicate_fact() {
    rejects(
        |d| {
            let f = d.facts[0].clone();
            d.facts.push(f);
        },
        |k| matches!(k, ErrorKind::DuplicateId { what: "fact", .. }),
    );
}

// --- facts ------------------------------------------------------------------

fn fact_mut<'a>(d: &'a mut PackData, key: &str) -> &'a mut FactData {
    d.facts.iter_mut().find(|f| f.key == key).unwrap()
}

#[test]
fn enum_fact_needs_values() {
    rejects(
        |d| fact_mut(d, "fx.color").values.clear(),
        |k| *k == ErrorKind::MissingField("values"),
    );
}

#[test]
fn enum_value_charset_and_unsure_reserved() {
    rejects(
        |d| fact_mut(d, "fx.color").values.push("unsure".into()),
        |k| matches!(k, ErrorKind::BadEnumValue(v) if v == "unsure"),
    );
    rejects(
        |d| fact_mut(d, "fx.color").values.push("Dark Red".into()),
        |k| matches!(k, ErrorKind::BadEnumValue(_)),
    );
}

#[test]
fn duplicate_enum_value() {
    rejects(
        |d| fact_mut(d, "fx.color").values.push("red".into()),
        |k| {
            matches!(
                k,
                ErrorKind::DuplicateId {
                    what: "enum value",
                    ..
                }
            )
        },
    );
}

#[test]
fn number_fact_needs_unit() {
    rejects(
        |d| fact_mut(d, "fx.rate").unit = None,
        |k| *k == ErrorKind::MissingField("unit"),
    );
}

#[test]
fn bool_fact_rejects_values_and_unit() {
    rejects(
        |d| fact_mut(d, "fx.a").values = vec!["x".into()],
        |k| *k == ErrorKind::UnexpectedField("values"),
    );
    rejects(
        |d| fact_mut(d, "fx.a").unit = Some("x".into()),
        |k| *k == ErrorKind::UnexpectedField("unit"),
    );
}

#[test]
fn empty_fact_text() {
    rejects(
        |d| fact_mut(d, "fx.a").text = " ".into(),
        |k| *k == ErrorKind::EmptyText("text"),
    );
}

// --- node basics ------------------------------------------------------------------

#[test]
fn every_node_needs_a_citation() {
    rejects(
        |d| node_mut(d, "ps_act").cite.clear(),
        |k| *k == ErrorKind::NoCitation,
    );
}

#[test]
fn citation_must_name_a_known_source() {
    rejects(
        |d| node_mut(d, "ps_act").cite[0].source = "nowhere".into(),
        |k| matches!(k, ErrorKind::UnknownSource(s) if s == "nowhere"),
    );
}

#[test]
fn citation_needs_a_locator() {
    rejects(
        |d| node_mut(d, "ps_act").cite[0].locator = "".into(),
        |k| *k == ErrorKind::EmptyText("locator"),
    );
}

#[test]
fn cite_only_sources_may_be_cited() {
    // ps_act already cites fixture-ref (cite_only); make it the only citation.
    let mut d = fixture_data();
    node_mut(&mut d, "ps_act").cite.remove(0);
    Pack::new(d).unwrap();
}

#[test]
fn level_and_review_required() {
    rejects(
        |d| node_mut(d, "ps_out").level = None,
        |k| *k == ErrorKind::MissingField("level"),
    );
    rejects(
        |d| node_mut(d, "ps_out").review = None,
        |k| *k == ErrorKind::MissingField("review"),
    );
}

#[test]
fn node_text_required() {
    rejects(
        |d| node_mut(d, "ps_out").text = "".into(),
        |k| *k == ErrorKind::EmptyText("text"),
    );
}

#[test]
fn source_title_required() {
    rejects(
        |d| d.sources[0].title = "".into(),
        |k| *k == ErrorKind::EmptyText("title"),
    );
}

#[test]
fn protocol_title_required() {
    rejects(
        |d| proto_mut(d, "tie_beta").title = "".into(),
        |k| *k == ErrorKind::EmptyText("title"),
    );
}

// --- kind-specific fields -----------------------------------------------------------

#[test]
fn action_needs_next_and_bucket() {
    rejects(
        |d| node_mut(d, "ps_act").next = None,
        |k| *k == ErrorKind::MissingField("next"),
    );
    rejects(
        |d| node_mut(d, "ps_act").bucket = None,
        |k| *k == ErrorKind::MissingField("bucket"),
    );
}

#[test]
fn outcome_needs_evacuate() {
    rejects(
        |d| node_mut(d, "ps_out").evacuate = None,
        |k| *k == ErrorKind::MissingField("evacuate"),
    );
}

#[test]
fn fields_from_another_kind_are_rejected() {
    rejects(
        |d| node_mut(d, "ps_out").next = Some("ps_a".into()),
        |k| *k == ErrorKind::UnexpectedField("next"),
    );
    rejects(
        |d| node_mut(d, "ps_act").evacuate = Some(Evacuate::Now),
        |k| *k == ErrorKind::UnexpectedField("evacuate"),
    );
    rejects(
        |d| node_mut(d, "ps_a").unit = Some("per_min".into()),
        |k| *k == ErrorKind::UnexpectedField("unit"),
    );
    rejects(
        |d| node_mut(d, "ps_rate").bucket = Some(Bucket::Assess),
        |k| *k == ErrorKind::UnexpectedField("bucket"),
    );
}

#[test]
fn question_needs_asks_and_answers() {
    rejects(
        |d| node_mut(d, "ps_a").asks = None,
        |k| *k == ErrorKind::MissingField("asks"),
    );
    rejects(
        |d| node_mut(d, "ps_a").answers.clear(),
        |k| *k == ErrorKind::MissingField("answer"),
    );
}

#[test]
fn question_must_ask_a_known_fact() {
    rejects(
        |d| node_mut(d, "ps_a").asks = Some("fx.nope".into()),
        |k| matches!(k, ErrorKind::UnknownFact(f) if f == "fx.nope"),
    );
}

#[test]
fn question_cannot_ask_a_number_fact() {
    rejects(
        |d| node_mut(d, "ps_a").asks = Some("fx.rate".into()),
        |k| {
            matches!(
                k,
                ErrorKind::FactKindMismatch {
                    node: NodeKind::Question,
                    ..
                }
            )
        },
    );
}

#[test]
fn measure_must_ask_a_number_fact() {
    rejects(
        |d| node_mut(d, "ps_rate").asks = Some("fx.a".into()),
        |k| {
            matches!(
                k,
                ErrorKind::FactKindMismatch {
                    node: NodeKind::Measure,
                    ..
                }
            )
        },
    );
}

#[test]
fn measure_unit_must_match_fact() {
    rejects(
        |d| node_mut(d, "ps_rate").unit = Some("per_hour".into()),
        |k| matches!(k, ErrorKind::UnitMismatch { .. }),
    );
    rejects(
        |d| node_mut(d, "ps_rate").unit = None,
        |k| *k == ErrorKind::MissingField("unit"),
    );
}

// --- answers and the unsure rule --------------------------------------------------

#[test]
fn bool_answers_must_be_yes_no_unsure() {
    rejects(
        |d| node_mut(d, "ps_a").answers[1].value = "maybe".into(),
        |k| {
            matches!(k, ErrorKind::AnswerValues { missing, unexpected }
            if missing == &vec!["no".to_string()] && unexpected == &vec!["maybe".to_string()])
        },
    );
}

#[test]
fn enum_answers_must_cover_fact_values() {
    rejects(
        |d| {
            let n = node_mut(d, "lp_color");
            n.answers.retain(|a| a.value != "blue");
        },
        |k| matches!(k, ErrorKind::AnswerValues { missing, .. } if missing == &vec!["blue".to_string()]),
    );
    rejects(
        |d| node_mut(d, "lp_color").answers[1].value = "purple".into(),
        |k| matches!(k, ErrorKind::AnswerValues { unexpected, .. } if unexpected == &vec!["purple".to_string()]),
    );
}

#[test]
fn duplicate_answer() {
    rejects(
        |d| {
            let n = node_mut(d, "ps_a");
            let a = n.answers[1].clone();
            n.answers.push(a);
        },
        |k| matches!(k, ErrorKind::DuplicateAnswer(v) if v == "no"),
    );
}

#[test]
fn answer_label_required() {
    rejects(
        |d| node_mut(d, "ps_a").answers[0].label = "".into(),
        |k| *k == ErrorKind::EmptyText("label"),
    );
}

#[test]
fn red_flag_must_not_be_empty() {
    rejects(
        |d| node_mut(d, "ps_a").answers[0].red_flag = Some(" ".into()),
        |k| *k == ErrorKind::EmptyText("red_flag"),
    );
}

#[test]
fn every_question_has_unsure() {
    rejects(
        |d| node_mut(d, "ps_a").answers.retain(|a| a.value != "unsure"),
        |k| *k == ErrorKind::MissingUnsure,
    );
}

#[test]
fn unsure_must_route_like_the_worst_answer() {
    rejects(
        |d| node_mut(d, "ps_a").answers[2].next = "ps_out".into(),
        |k| matches!(k, ErrorKind::UnsureRouting { expected, found } if expected == "ps_act" && found == "ps_out"),
    );
}

#[test]
fn unsure_must_not_lower_severity() {
    rejects(
        |d| node_mut(d, "ps_a").answers[2].severity = Some(Severity::Moderate),
        |k| matches!(k, ErrorKind::UnsureSeverity { .. }),
    );
}

#[test]
fn unsure_must_add_the_worst_answers_tags() {
    rejects(
        |d| node_mut(d, "ps_a").answers[2].add_tags.clear(),
        |k| matches!(k, ErrorKind::UnsureTags(t) if t == &vec!["fx:loop".to_string()]),
    );
}

#[test]
fn worst_answer_must_be_determinable() {
    // Two answers tie at the top severity with no `worst` marker.
    rejects(
        |d| node_mut(d, "lp_color").answers[2].severity = Some(Severity::Serious),
        |k| *k == ErrorKind::AmbiguousWorst,
    );
    // A question with no severities at all.
    rejects(
        |d| {
            for a in &mut node_mut(d, "it_b").answers {
                a.severity = None;
            }
        },
        |k| *k == ErrorKind::AmbiguousWorst,
    );
}

#[test]
fn worst_marker_resolves_a_tie() {
    let mut d = fixture_data();
    let n = node_mut(&mut d, "lp_color");
    n.answers[2].severity = Some(Severity::Serious);
    n.answers[0].worst = true;
    Pack::new(d).unwrap();
}

#[test]
fn only_one_worst_marker() {
    rejects(
        |d| {
            let n = node_mut(d, "lp_color");
            n.answers[0].worst = true;
            n.answers[2].worst = true;
        },
        |k| *k == ErrorKind::MultipleWorst,
    );
}

#[test]
fn unsure_cannot_be_marked_worst() {
    rejects(
        |d| node_mut(d, "ps_a").answers[2].worst = true,
        |k| *k == ErrorKind::UnsureMarkedWorst,
    );
}

#[test]
fn tags_have_a_charset() {
    rejects(
        |d| {
            node_mut(d, "ps_a").answers[0]
                .add_tags
                .push("Bad Tag".into())
        },
        |k| matches!(k, ErrorKind::BadTag(_)),
    );
    rejects(
        |d| proto_mut(d, "loop_check").triggers.push("UPPER".into()),
        |k| matches!(k, ErrorKind::BadTag(_)),
    );
}

// --- measure ranges -----------------------------------------------------------------

#[test]
fn measure_needs_ranges() {
    rejects(
        |d| node_mut(d, "ps_rate").ranges.clear(),
        |k| *k == ErrorKind::MissingField("range"),
    );
}

#[test]
fn range_min_not_above_max() {
    rejects(
        |d| {
            let r = &mut node_mut(d, "ps_rate").ranges[1];
            r.max_milli = Some(10_000);
        },
        |k| *k == ErrorKind::RangeOrder,
    );
}

#[test]
fn last_range_is_a_catch_all() {
    rejects(
        |d| node_mut(d, "ps_rate").ranges[2].min_milli = Some(0),
        |k| *k == ErrorKind::NoCatchAll,
    );
}

#[test]
fn catch_all_must_be_last() {
    rejects(
        |d| {
            let n = node_mut(d, "ps_rate");
            let r = n.ranges.remove(2);
            n.ranges.insert(0, r);
        },
        |k| *k == ErrorKind::UnreachableRange,
    );
}

#[test]
fn worst_range_must_be_determinable() {
    rejects(
        |d| node_mut(d, "ps_rate").ranges[0].worst = false,
        |k| *k == ErrorKind::AmbiguousWorst,
    );
}

// --- graph ------------------------------------------------------------------------

#[test]
fn next_must_resolve() {
    rejects(
        |d| node_mut(d, "ps_act").next = Some("nowhere".into()),
        |k| matches!(k, ErrorKind::UnresolvedNext(n) if n == "nowhere"),
    );
}

#[test]
fn entry_must_resolve() {
    rejects(
        |d| proto_mut(d, "tie_beta").entry = "nowhere".into(),
        |k| matches!(k, ErrorKind::UnresolvedNext(n) if n == "nowhere"),
    );
}

#[test]
fn next_must_stay_inside_the_protocol() {
    rejects(
        |d| node_mut(d, "ps_act").next = Some("lp_ok".into()),
        |k| matches!(k, ErrorKind::CrossProtocolNext(n) if n == "lp_ok"),
    );
}

#[test]
fn every_node_reachable_from_entry() {
    rejects(
        |d| {
            let mut extra = node_mut(d, "tb_out").clone();
            extra.id = "tb_orphan".into();
            proto_mut(d, "tie_beta").nodes.push(extra);
        },
        |k| matches!(k, ErrorKind::Unreachable(n) if n == "tb_orphan"),
    );
}

#[test]
fn loops_need_a_recheck_node() {
    rejects(
        |d| {
            let n = node_mut(d, "lp_recheck");
            n.recheck = false;
            n.max_visits = None;
            n.after_max = None;
        },
        |k| matches!(k, ErrorKind::Cycle(nodes) if nodes.contains(&"lp_act".to_string())),
    );
}

#[test]
fn after_max_must_leave_the_loop() {
    // after_max leads straight back into the loop, so the budget bounds nothing.
    rejects(
        |d| {
            let n = node_mut(d, "lp_recheck");
            n.after_max = Some("lp_act".into());
            n.answers[0].next = "lp_act".into();
        },
        |k| matches!(k, ErrorKind::Cycle(_)),
    );
}

#[test]
fn every_node_reaches_an_outcome() {
    rejects(
        |d| {
            let n = node_mut(d, "lp_recheck");
            n.after_max = Some("lp_act".into());
            n.answers[0].next = "lp_act".into();
        },
        |k| matches!(k, ErrorKind::CannotReachOutcome(n) if n == "lp_act"),
    );
}

#[test]
fn every_protocol_has_an_outcome() {
    rejects(
        |d| {
            let p = proto_mut(d, "tie_beta");
            let n = &mut p.nodes[0];
            n.kind = NodeKind::Action;
            n.evacuate = None;
            n.next = Some("tb_out".into());
            n.bucket = Some(Bucket::Next);
        },
        |k| *k == ErrorKind::NoOutcome,
    );
}

#[test]
fn recheck_needs_max_visits_and_after_max() {
    rejects(
        |d| node_mut(d, "lp_recheck").max_visits = None,
        |k| *k == ErrorKind::MissingField("max_visits"),
    );
    rejects(
        |d| node_mut(d, "lp_recheck").after_max = None,
        |k| *k == ErrorKind::MissingField("after_max"),
    );
    rejects(
        |d| node_mut(d, "lp_recheck").max_visits = Some(0),
        |k| matches!(k, ErrorKind::BadRecheck(_)),
    );
    rejects(
        |d| node_mut(d, "lp_recheck").max_visits = Some(51),
        |k| matches!(k, ErrorKind::BadRecheck(_)),
    );
}

#[test]
fn after_max_cannot_be_a_recheck_node() {
    rejects(
        |d| node_mut(d, "lp_recheck").after_max = Some("lp_recheck".into()),
        |k| matches!(k, ErrorKind::BadRecheck(_)),
    );
}

#[test]
fn outcome_cannot_be_recheck() {
    rejects(
        |d| {
            let n = node_mut(d, "lp_ok");
            n.recheck = true;
            n.max_visits = Some(2);
            n.after_max = Some("lp_evac".into());
        },
        |k| matches!(k, ErrorKind::BadRecheck(_)),
    );
}

#[test]
fn visit_fields_only_on_recheck_nodes() {
    rejects(
        |d| node_mut(d, "lp_act").max_visits = Some(2),
        |k| *k == ErrorKind::UnexpectedField("max_visits"),
    );
    rejects(
        |d| node_mut(d, "lp_act").after_max = Some("lp_ok".into()),
        |k| *k == ErrorKind::UnexpectedField("after_max"),
    );
}
