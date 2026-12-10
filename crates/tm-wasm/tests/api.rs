//! The JSON API exercised natively (the wasm-bindgen layer is a thin wrapper over it).

use std::path::PathBuf;

use serde_json::{Value, json};
use tm_packs::SigningKey;
use tm_wasm::api;

fn compiled() -> (Vec<u8>, String) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tm-packs/tests/fixtures/pack");
    let pack = tm_packs::build_dir(&dir).unwrap();
    let key = SigningKey::from_bytes(&[3; 32]);
    let bytes = tm_packs::sign(&pack, &key).unwrap();
    (bytes, hex::encode(key.verifying_key().as_bytes()))
}

fn err(e: api::ApiError) -> Value {
    serde_json::from_str(&e.to_json()).unwrap()
}

#[test]
fn start_apply_replay_round_trip() {
    let (bytes, pubkey) = compiled();
    let pack = api::load_pack(&bytes, &pubkey).unwrap();

    let out: Value = serde_json::from_str(
        &api::start(&pack, r#"{"conscious":true,"tags":["fx:tie"]}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(out["view"]["current"]["node"], "ps_a");
    assert_eq!(
        out["view"]["pending_protocols"],
        json!(["tie_alpha", "tie_beta"])
    );

    let session = out["session"].to_string();
    let out: Value = serde_json::from_str(
        &api::apply(
            &pack,
            &session,
            r#"{"type":"answer","node":"ps_a","value":"yes"}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(out["view"]["severity_level"], "serious");
    assert_eq!(out["session"]["events"].as_array().unwrap().len(), 2);

    let view: Value =
        serde_json::from_str(&api::replay(&pack, &out["session"].to_string()).unwrap()).unwrap();
    assert_eq!(view, out["view"]);
}

#[test]
fn errors_are_json_with_codes() {
    let (bytes, pubkey) = compiled();
    let pack = api::load_pack(&bytes, &pubkey).unwrap();
    let out: Value = serde_json::from_str(&api::start(&pack, "{}").unwrap()).unwrap();
    let session = out["session"].to_string();

    let e = err(api::apply(
        &pack,
        &session,
        r#"{"type":"answer","node":"lp_color","value":"red"}"#,
    )
    .unwrap_err());
    assert_eq!(e["code"], "stale_node");
    let e = err(api::apply(
        &pack,
        &session,
        r#"{"type":"answer","node":"zzz","value":"x"}"#,
    )
    .unwrap_err());
    assert_eq!(e["code"], "unknown_node");
    let e = err(api::apply(&pack, &session, "not json").unwrap_err());
    assert_eq!(e["code"], "bad_json");
    let e = err(api::start(&pack, r#"{"concious":true}"#).unwrap_err());
    assert_eq!(e["code"], "bad_json");
    let e = err(api::replay(
        &pack,
        r#"{"pack_hash":"x","engine_version":"0","events":[]}"#,
    )
    .unwrap_err());
    assert_eq!(e["code"], "pack_mismatch");
}

#[test]
fn load_rejects_bad_packs_and_keys() {
    let (mut bytes, pubkey) = compiled();
    let other = hex::encode(SigningKey::from_bytes(&[4; 32]).verifying_key().as_bytes());
    assert_eq!(
        err(api::load_pack(&bytes, &other).unwrap_err())["code"],
        "pack_key_mismatch"
    );
    assert_eq!(
        err(api::load_pack(&bytes, "nothex").unwrap_err())["code"],
        "bad_key"
    );
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0x20;
    assert!(api::load_pack(&bytes, &pubkey).is_err());
    assert!(api::load_pack(b"", &pubkey).is_err());
}

#[test]
fn oversized_input_is_refused() {
    let (bytes, pubkey) = compiled();
    let pack = api::load_pack(&bytes, &pubkey).unwrap();
    let huge = " ".repeat(api::MAX_INPUT_BYTES + 1);
    assert_eq!(
        err(api::start(&pack, &huge).unwrap_err())["code"],
        "input_too_large"
    );
}
