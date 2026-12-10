//! Canonical JSON: object keys sorted by byte order, no insignificant
//! whitespace, scalars formatted by serde_json. This matches the plan's
//! definition of the pack hash input. It is written out by hand so it does not
//! depend on whether some dependency turned on serde_json's `preserve_order`.

use serde_json::Value;

pub fn to_vec(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    write(v, &mut out);
    out
}

fn write(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push(b'{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                serde_json::to_writer(&mut *out, k).expect("writing a string to a Vec cannot fail");
                out.push(b':');
                write(&map[k], out);
            }
            out.push(b'}');
        }
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write(item, out);
            }
            out.push(b']');
        }
        scalar => {
            serde_json::to_writer(&mut *out, scalar).expect("writing a scalar to a Vec cannot fail")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_keys_recursively_and_strips_whitespace() {
        let v: Value = serde_json::from_str(r#"{ "b": [ {"z":1, "a":2} ], "a": "x\"y" }"#).unwrap();
        assert_eq!(to_vec(&v), br#"{"a":"x\"y","b":[{"a":2,"z":1}]}"#.to_vec());
    }

    #[test]
    fn same_value_same_bytes_regardless_of_input_order() {
        assert_eq!(
            to_vec(&json!({"x": 1, "y": [true, null]})),
            to_vec(&json!({"y": [true, null], "x": 1}))
        );
    }
}
