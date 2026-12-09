//! Reading pack source: `sources.toml`, `facts.toml`, `protocols/*.toml` -> [`PackData`].
//!
//! The TOML is converted to a JSON tree first and then deserialized into the engine's
//! wire structs with unknown fields rejected, so a typo like `nxt = "..."` is a build
//! error with its path (`node[3].answer[1]`), not a silently ignored key.
//!
//! The one transformation: measure range bounds. Authors write `min = 35.5`; the
//! compiled pack stores `min_milli = 35500` (thousandths, integer), because the
//! canonical JSON that gets hashed allows integers only. More than three decimal
//! places is an error rather than a silent rounding.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value};
use tm_engine::{FactData, PACK_FORMAT, Pack, PackData, ProtocolData, SourceData};

use crate::PackError;

/// Read and validate a pack source directory.
pub fn build_dir(dir: &Path) -> Result<Pack, PackError> {
    let data = load_dir(dir)?;
    Pack::new(data).map_err(PackError::Invalid)
}

/// Read a pack source directory into wire data (not yet validated).
pub fn load_dir(dir: &Path) -> Result<PackData, PackError> {
    let sources =
        parse_sources(&read(&dir.join("sources.toml"))?).map_err(|e| e.in_file("sources.toml"))?;
    let facts =
        parse_facts(&read(&dir.join("facts.toml"))?).map_err(|e| e.in_file("facts.toml"))?;

    let proto_dir = dir.join("protocols");
    let entries = fs::read_dir(&proto_dir).map_err(|e| io_err(&proto_dir, e))?;
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| io_err(&proto_dir, e))?.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            files.push(path);
        }
    }
    files.sort();

    let mut protocols = Vec::new();
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        let shown = format!("protocols/{name}");
        let p = parse_protocol(&read(&path)?).map_err(|e| e.in_file(&shown))?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if stem != p.id {
            return Err(PackError::FileName {
                file: shown,
                id: p.id,
            });
        }
        protocols.push(p);
    }
    Ok(assemble(sources, facts, protocols))
}

/// Put the parts together in canonical order: sources by id, facts by key,
/// protocols by id. (Order inside a protocol is the author's and is kept.)
pub fn assemble(
    mut sources: Vec<SourceData>,
    mut facts: Vec<FactData>,
    mut protocols: Vec<ProtocolData>,
) -> PackData {
    sources.sort_by(|a, b| a.id.cmp(&b.id));
    facts.sort_by(|a, b| a.key.cmp(&b.key));
    protocols.sort_by(|a, b| a.id.cmp(&b.id));
    PackData {
        format: PACK_FORMAT,
        sources,
        facts,
        protocols,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourcesFile {
    #[serde(default)]
    source: Vec<SourceData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FactsFile {
    #[serde(default)]
    fact: Vec<FactData>,
}

/// Parse the text of `sources.toml`.
pub fn parse_sources(text: &str) -> Result<Vec<SourceData>, PackError> {
    let v = toml_text_to_json(text)?;
    Ok(from_json::<SourcesFile>(v)?.source)
}

/// Parse the text of `facts.toml`.
pub fn parse_facts(text: &str) -> Result<Vec<FactData>, PackError> {
    let v = toml_text_to_json(text)?;
    Ok(from_json::<FactsFile>(v)?.fact)
}

/// Parse the text of one `protocols/<id>.toml`: a `[protocol]` table plus `[[node]]`s.
pub fn parse_protocol(text: &str) -> Result<ProtocolData, PackError> {
    let v = toml_text_to_json(text)?;
    let Value::Object(mut top) = v else {
        return Err(shape("file is not a table"));
    };
    let mut protocol = match top.remove("protocol") {
        Some(Value::Object(p)) => p,
        Some(_) => return Err(shape("`protocol` must be a table")),
        None => return Err(shape("missing `[protocol]` table")),
    };
    let nodes = top.remove("node").unwrap_or(Value::Array(Vec::new()));
    if let Some(k) = top.keys().next() {
        return Err(shape(&format!(
            "unknown top-level key `{k}` (expected `[protocol]` and `[[node]]`)"
        )));
    }
    if protocol.contains_key("node") {
        return Err(shape(
            "put nodes in `[[node]]` tables, not inside `[protocol]`",
        ));
    }
    let Value::Array(mut nodes) = nodes else {
        return Err(shape("`node` must be an array of tables (`[[node]]`)"));
    };
    for (i, node) in nodes.iter_mut().enumerate() {
        if let Value::Object(n) = node {
            if let Some(Value::Array(ranges)) = n.get_mut("range") {
                for (j, r) in ranges.iter_mut().enumerate() {
                    if let Value::Object(r) = r {
                        convert_bounds(r)
                            .map_err(|m| shape(&format!("node[{i}].range[{j}]: {m}")))?;
                    }
                }
            }
        }
    }
    protocol.insert("node".into(), Value::Array(nodes));
    from_json::<ProtocolData>(Value::Object(protocol))
}

/// `min`/`max` (author units) -> `min_milli`/`max_milli` (integer thousandths).
fn convert_bounds(r: &mut Map<String, Value>) -> Result<(), String> {
    for (from, to) in [("min", "min_milli"), ("max", "max_milli")] {
        if r.contains_key(to) {
            return Err(format!("write `{from}` in source files, not `{to}`"));
        }
        if let Some(v) = r.remove(from) {
            let milli = number_to_milli(&v).ok_or_else(|| {
                format!("`{from}` must be a number with at most 3 decimal places and magnitude up to 10^12")
            })?;
            r.insert(to.into(), Value::Number(Number::from(milli)));
        }
    }
    Ok(())
}

fn number_to_milli(v: &Value) -> Option<i64> {
    let Value::Number(n) = v else { return None };
    if let Some(i) = n.as_i64() {
        if i.unsigned_abs() > 1_000_000_000_000 {
            return None;
        }
        return i.checked_mul(1000);
    }
    let f = n.as_f64()?;
    let scaled = f * 1000.0;
    let rounded = tm_engine::to_milli(f)?;
    if (scaled - rounded as f64).abs() > 1e-6 {
        return None;
    }
    Some(rounded)
}

fn toml_text_to_json(text: &str) -> Result<Value, PackError> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| PackError::Toml {
        file: String::new(),
        message: e.to_string(),
    })?;
    toml_to_json(&toml::Value::Table(table), "").map_err(|m| shape(&m))
}

fn toml_to_json(v: &toml::Value, path: &str) -> Result<Value, String> {
    Ok(match v {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => Value::Number(Number::from(*i)),
        toml::Value::Float(f) => Value::Number(
            Number::from_f64(*f).ok_or_else(|| format!("{path}: number must be finite"))?,
        ),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(_) => {
            return Err(format!(
                "{path}: dates are not allowed; write them as strings"
            ));
        }
        toml::Value::Array(items) => Value::Array(
            items
                .iter()
                .enumerate()
                .map(|(i, x)| toml_to_json(x, &format!("{path}[{i}]")))
                .collect::<Result<_, _>>()?,
        ),
        toml::Value::Table(t) => {
            let mut m = Map::new();
            for (k, x) in t {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                m.insert(k.clone(), toml_to_json(x, &p)?);
            }
            Value::Object(m)
        }
    })
}

fn from_json<T: DeserializeOwned>(v: Value) -> Result<T, PackError> {
    serde_path_to_error::deserialize(v).map_err(|e| {
        let path = e.path().to_string();
        let msg = e.into_inner().to_string();
        if path == "." {
            shape(&msg)
        } else {
            shape(&format!("{path}: {msg}"))
        }
    })
}

fn shape(message: &str) -> PackError {
    PackError::Shape {
        file: String::new(),
        message: message.to_string(),
    }
}

fn read(path: &Path) -> Result<String, PackError> {
    fs::read_to_string(path).map_err(|e| io_err(path, e))
}

fn io_err(path: &Path, e: std::io::Error) -> PackError {
    PackError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    }
}
