//! Canonical JSON: one byte sequence per value, so a hash over it means something.
//!
//! Rules:
//! - object keys sorted by their UTF-8 bytes, at every depth;
//! - no whitespace between tokens;
//! - strings escaped exactly as serde_json escapes them (deterministic);
//! - integers only. A float anywhere is an error, because two programs can print the
//!   same float differently and the hash would stop meaning "same content".
//!
//! The writer sorts keys itself instead of relying on serde_json's `Map` being a
//! BTreeMap: if any crate in a build turns on serde_json's `preserve_order` feature,
//! `Map` silently becomes insertion-ordered and every hash would change.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CanonicalError {
    #[error("canonical JSON allows integers only; found a non-integer number at {0}")]
    Float(String),
    #[error("value could not be serialized: {0}")]
    Serialize(String),
}

/// Serialize any value to canonical JSON bytes.
pub fn to_canonical_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, CanonicalError> {
    let v = serde_json::to_value(value).map_err(|e| CanonicalError::Serialize(e.to_string()))?;
    value_to_canonical_bytes(&v)
}

/// Canonical bytes of an already parsed JSON value.
pub fn value_to_canonical_bytes(value: &Value) -> Result<Vec<u8>, CanonicalError> {
    let mut out = Vec::new();
    write_value(value, &mut out, "$")?;
    Ok(out)
}

fn write_string(s: &str, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    let quoted = serde_json::to_string(s).map_err(|e| CanonicalError::Serialize(e.to_string()))?;
    out.extend_from_slice(quoted.as_bytes());
    Ok(())
}

fn write_value(value: &Value, out: &mut Vec<u8>, path: &str) -> Result<(), CanonicalError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.extend_from_slice(i.to_string().as_bytes());
            } else if let Some(u) = n.as_u64() {
                out.extend_from_slice(u.to_string().as_bytes());
            } else {
                return Err(CanonicalError::Float(path.to_string()));
            }
        }
        Value::String(s) => write_string(s, out)?,
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_value(item, out, &format!("{path}[{i}]"))?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push(b'{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, out)?;
                out.push(b':');
                if let Some(v) = map.get(*key) {
                    write_value(v, out, &format!("{path}.{key}"))?;
                }
            }
            out.push(b'}');
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_keys_and_strips_whitespace() {
        let v = json!({"b": 1, "a": {"d": [1, 2], "c": "x"}});
        let bytes = value_to_canonical_bytes(&v).unwrap();
        assert_eq!(bytes, br#"{"a":{"c":"x","d":[1,2]},"b":1}"#);
    }

    #[test]
    fn rejects_floats() {
        let v = json!({"a": 1.5});
        assert!(matches!(
            value_to_canonical_bytes(&v),
            Err(CanonicalError::Float(p)) if p == "$.a"
        ));
    }

    #[test]
    fn escapes_strings_deterministically() {
        let v = json!({"k": "line\n\"quote\" \u{e9}"});
        let bytes = value_to_canonical_bytes(&v).unwrap();
        assert_eq!(bytes, "{\"k\":\"line\\n\\\"quote\\\" \u{e9}\"}".as_bytes());
    }
}
