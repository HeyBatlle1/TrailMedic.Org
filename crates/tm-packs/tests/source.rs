//! Reading pack source TOML: shape errors, number conversion, file layout.

mod common;

use std::fs;

use common::*;
use tm_packs::{PackError, load_dir, parse_facts, parse_protocol, parse_sources};

const MIN_PROTOCOL: &str = r#"
[protocol]
id = "p"
title = "P"
version = 1
entry = "n"
priority = 1

[[node]]
id = "n"
kind = "outcome"
level = "lay"
review = "unreviewed"
text = "Fixture"
cite = [{ source = "s", locator = "x" }]
evacuate = "none"
"#;

#[test]
fn parses_minimal_protocol() {
    let p = parse_protocol(MIN_PROTOCOL).unwrap();
    assert_eq!(p.id, "p");
    assert_eq!(p.nodes.len(), 1);
}

#[test]
fn unknown_field_is_an_error_with_its_path() {
    let text = MIN_PROTOCOL.replace("evacuate = \"none\"", "evacuate = \"none\"\nnxt = \"oops\"");
    let err = parse_protocol(&text).unwrap_err().to_string();
    assert!(err.contains("node[0]") && err.contains("nxt"), "{err}");
}

#[test]
fn toml_syntax_error() {
    assert!(matches!(
        parse_protocol("[protocol\nid="),
        Err(PackError::Toml { .. })
    ));
}

#[test]
fn missing_protocol_table() {
    let err = parse_protocol("[[node]]\nid = \"n\"")
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing `[protocol]`"), "{err}");
}

#[test]
fn unknown_top_level_key() {
    let text = format!("{MIN_PROTOCOL}\n[extra]\nx = 1\n");
    let err = parse_protocol(&text).unwrap_err().to_string();
    assert!(err.contains("unknown top-level key `extra`"), "{err}");
}

#[test]
fn dates_are_rejected() {
    let err = parse_sources(
        "[[source]]\nid = \"a\"\ntitle = \"A\"\nedition = 2017-04-26\nuse = \"ingest\"\n",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("dates are not allowed"), "{err}");
}

#[test]
fn source_use_must_be_known() {
    let err = parse_sources("[[source]]\nid = \"a\"\ntitle = \"A\"\nuse = \"steal\"\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("use"), "{err}");
}

#[test]
fn fact_kind_must_be_known() {
    assert!(parse_facts("[[fact]]\nkey = \"a\"\nkind = \"color\"\ntext = \"A\"\n").is_err());
}

fn measure_with(bounds: &str) -> String {
    format!(
        r#"
[protocol]
id = "p"
title = "P"
version = 1
entry = "m"
priority = 1

[[node]]
id = "m"
kind = "measure"
level = "lay"
review = "unreviewed"
text = "Fixture"
asks = "fx.rate"
unit = "per_min"
cite = [{{ source = "s", locator = "x" }}]
  [[node.range]]
  {bounds}
  next = "o"
  severity = "critical"
  [[node.range]]
  next = "o"
"#
    )
}

#[test]
fn range_bounds_become_integer_thousandths() {
    let p = parse_protocol(&measure_with("min = 35.5\n  max = 40")).unwrap();
    let r = &p.nodes[0].ranges[0];
    assert_eq!(r.min_milli, Some(35_500));
    assert_eq!(r.max_milli, Some(40_000));
    let p = parse_protocol(&measure_with("min = -0.125")).unwrap();
    assert_eq!(p.nodes[0].ranges[0].min_milli, Some(-125));
}

#[test]
fn range_bounds_reject_too_many_decimals() {
    let err = parse_protocol(&measure_with("min = 35.0001"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("at most 3 decimal places"), "{err}");
}

#[test]
fn range_bounds_reject_huge_values() {
    assert!(parse_protocol(&measure_with("max = 9223372036854775807")).is_err());
}

#[test]
fn milli_fields_cannot_be_written_directly() {
    let err = parse_protocol(&measure_with("min_milli = 5"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("write `min`"), "{err}");
}

fn copy_fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let src = fixture_dir();
    fs::create_dir(dir.path().join("protocols")).unwrap();
    for f in ["sources.toml", "facts.toml"] {
        fs::copy(src.join(f), dir.path().join(f)).unwrap();
    }
    for e in fs::read_dir(src.join("protocols")).unwrap() {
        let p = e.unwrap().path();
        fs::copy(
            &p,
            dir.path().join("protocols").join(p.file_name().unwrap()),
        )
        .unwrap();
    }
    dir
}

#[test]
fn file_name_must_match_protocol_id() {
    let dir = copy_fixture();
    fs::rename(
        dir.path().join("protocols/tie_beta.toml"),
        dir.path().join("protocols/beta.toml"),
    )
    .unwrap();
    assert!(
        matches!(load_dir(dir.path()), Err(PackError::FileName { id, .. }) if id == "tie_beta")
    );
}

#[test]
fn non_toml_files_are_ignored() {
    let dir = copy_fixture();
    fs::write(dir.path().join("protocols/README.md"), "notes").unwrap();
    assert_eq!(load_dir(dir.path()).unwrap(), fixture_data());
}

#[test]
fn missing_files_are_io_errors() {
    let dir = copy_fixture();
    fs::remove_file(dir.path().join("facts.toml")).unwrap();
    assert!(matches!(load_dir(dir.path()), Err(PackError::Io { .. })));
}

#[test]
fn errors_name_the_file() {
    let dir = copy_fixture();
    fs::write(
        dir.path().join("protocols/tie_beta.toml"),
        "[protocol]\nid = 3\n",
    )
    .unwrap();
    let err = load_dir(dir.path()).unwrap_err().to_string();
    assert!(err.starts_with("protocols/tie_beta.toml"), "{err}");
}

#[test]
fn compiled_order_does_not_depend_on_source_order() {
    // Reordering the sources and facts files changes nothing in the compiled pack.
    let dir = copy_fixture();
    let facts = fs::read_to_string(dir.path().join("facts.toml")).unwrap();
    let mut blocks: Vec<&str> = facts.split("[[fact]]").skip(1).collect();
    blocks.reverse();
    let reversed: String = blocks.iter().map(|b| format!("[[fact]]{b}")).collect();
    fs::write(dir.path().join("facts.toml"), reversed).unwrap();
    let a = tm_engine::Pack::new(load_dir(dir.path()).unwrap()).unwrap();
    assert_eq!(a.hash(), fixture_pack().hash());
}
