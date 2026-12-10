//! Compiled packs: hashing, signing, verification, tamper detection.

mod common;

use common::*;
use tm_packs::{LoadError, key_id, load, public_key_from_hex, sign, signing_key_from_hex};

fn compiled() -> Vec<u8> {
    sign(&fixture_pack(), &test_key(7)).unwrap()
}

#[test]
fn round_trip() {
    let key = test_key(7);
    let bytes = compiled();
    let pack = load(&bytes, &key.verifying_key()).unwrap();
    assert_eq!(pack.hash(), fixture_pack().hash());
    assert_eq!(pack.data(), fixture_pack().data());
}

#[test]
fn compiled_file_is_canonical_and_deterministic() {
    let a = compiled();
    let b = compiled();
    assert_eq!(a, b, "same source + same key must give identical bytes");
    let text = String::from_utf8(a.clone()).unwrap();
    assert!(text.starts_with("{\"hash\":\""), "{}", &text[..40]);
    assert!(!text.contains('\n'));
    let v: serde_json::Value = serde_json::from_slice(&a).unwrap();
    assert_eq!(
        tm_engine::canonical::value_to_canonical_bytes(&v).unwrap(),
        a
    );
}

#[test]
fn hash_is_sha256_of_canonical_pack() {
    use sha2::{Digest, Sha256};
    let pack = fixture_pack();
    assert_eq!(
        pack.hash(),
        hex::encode(Sha256::digest(pack.canonical_bytes()))
    );
}

#[test]
fn flipping_any_single_byte_is_rejected() {
    let key = test_key(7).verifying_key();
    let bytes = compiled();
    // Every byte position, flipped one bit. Nothing may load, nothing may panic.
    for i in 0..bytes.len() {
        let mut t = bytes.clone();
        t[i] ^= 0x01;
        assert!(
            load(&t, &key).is_err(),
            "byte {i} flipped but pack still loaded"
        );
    }
}

#[test]
fn edited_content_fails_the_hash() {
    let key = test_key(7).verifying_key();
    let text = String::from_utf8(compiled()).unwrap();
    let edited = text.replace("Fixture action one", "Fixture action uno");
    assert!(matches!(
        load(edited.as_bytes(), &key),
        Err(LoadError::HashMismatch)
    ));
}

#[test]
fn edited_content_with_recomputed_hash_fails_the_signature() {
    use sha2::{Digest, Sha256};
    let key = test_key(7).verifying_key();
    let mut v: serde_json::Value = serde_json::from_slice(&compiled()).unwrap();
    let text = v["pack"]
        .to_string()
        .replace("Fixture action one", "Fixture action uno");
    v["pack"] = serde_json::from_str(&text).unwrap();
    let canon = tm_engine::canonical::value_to_canonical_bytes(&v["pack"]).unwrap();
    v["hash"] = serde_json::Value::String(hex::encode(Sha256::digest(&canon)));
    let bytes = tm_engine::canonical::value_to_canonical_bytes(&v).unwrap();
    assert!(matches!(load(&bytes, &key), Err(LoadError::BadSignature)));
}

#[test]
fn wrong_key_is_rejected_by_key_id() {
    let other = test_key(8).verifying_key();
    match load(&compiled(), &other) {
        Err(LoadError::KeyMismatch { signed_by, trusted }) => {
            assert_eq!(signed_by, key_id(&test_key(7).verifying_key()));
            assert_eq!(trusted, key_id(&other));
        }
        other => panic!("expected KeyMismatch, got {other:?}"),
    }
}

#[test]
fn forged_key_id_still_fails_signature() {
    // An attacker signs with their own key but writes the trusted key's id.
    let trusted = test_key(7).verifying_key();
    let forged = sign(&fixture_pack(), &test_key(9)).unwrap();
    let text = String::from_utf8(forged)
        .unwrap()
        .replace(&key_id(&test_key(9).verifying_key()), &key_id(&trusted));
    assert!(matches!(
        load(text.as_bytes(), &trusted),
        Err(LoadError::BadSignature)
    ));
}

#[test]
fn unsigned_envelope_is_rejected() {
    let key = test_key(7).verifying_key();
    let mut v: serde_json::Value = serde_json::from_slice(&compiled()).unwrap();
    v["sig"] = serde_json::Value::String(String::new());
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(matches!(load(&bytes, &key), Err(LoadError::BadSignature)));
}

#[test]
fn non_canonical_content_is_rejected_even_if_signed() {
    // A signer that hashes a non-canonical encoding (explicit empty list) is refused:
    // one pack must have exactly one encoding.
    use ed25519_dalek::Signer;
    use sha2::{Digest, Sha256};
    let key = test_key(7);
    let mut v: serde_json::Value = serde_json::from_slice(&compiled()).unwrap();
    v["pack"]["protocol"][0]["triggers"] = serde_json::json!([]);
    let canon = tm_engine::canonical::value_to_canonical_bytes(&v["pack"]).unwrap();
    let hash = Sha256::digest(&canon);
    let mut msg = tm_packs::SIGNING_CONTEXT.to_vec();
    msg.extend_from_slice(&hash);
    v["hash"] = serde_json::Value::String(hex::encode(hash));
    v["sig"] = serde_json::Value::String(hex::encode(key.sign(&msg).to_bytes()));
    let bytes = tm_engine::canonical::value_to_canonical_bytes(&v).unwrap();
    assert!(matches!(
        load(&bytes, &key.verifying_key()),
        Err(LoadError::NotCanonical(_))
    ));
}

#[test]
fn signed_but_invalid_pack_is_rejected() {
    // Signature checks out, but the content breaks a rule: the engine still refuses.
    use ed25519_dalek::Signer;
    use sha2::{Digest, Sha256};
    let key = test_key(7);
    let mut v: serde_json::Value = serde_json::from_slice(&compiled()).unwrap();
    let nodes = v["pack"]["protocol"][0]["node"].as_array_mut().unwrap();
    nodes[0].as_object_mut().unwrap().remove("cite");
    let canon = tm_engine::canonical::value_to_canonical_bytes(&v["pack"]).unwrap();
    let hash = Sha256::digest(&canon);
    let mut msg = tm_packs::SIGNING_CONTEXT.to_vec();
    msg.extend_from_slice(&hash);
    v["hash"] = serde_json::Value::String(hex::encode(hash));
    v["sig"] = serde_json::Value::String(hex::encode(key.sign(&msg).to_bytes()));
    let bytes = tm_engine::canonical::value_to_canonical_bytes(&v).unwrap();
    assert!(matches!(
        load(&bytes, &key.verifying_key()),
        Err(LoadError::Invalid(_))
    ));
}

#[test]
fn malformed_inputs_are_clean_errors() {
    let key = test_key(7).verifying_key();
    for junk in [
        &b""[..],
        b"null",
        b"[]",
        b"{}",
        b"{\"hash\":1}",
        b"\xff\xfe",
        b"{\"pack\":{},\"hash\":\"00\",\"sig\":\"\",\"key_id\":\"\"}",
    ] {
        assert!(load(junk, &key).is_err());
    }
    let mut v: serde_json::Value = serde_json::from_slice(&compiled()).unwrap();
    v["extra"] = serde_json::Value::Bool(true);
    assert!(matches!(
        load(&serde_json::to_vec(&v).unwrap(), &key),
        Err(LoadError::Malformed(_))
    ));
}

#[test]
fn oversized_input_is_rejected_before_parsing() {
    let key = test_key(7).verifying_key();
    let big = vec![b' '; tm_packs::MAX_PACK_BYTES + 1];
    assert!(matches!(load(&big, &key), Err(LoadError::TooLarge)));
}

#[test]
fn key_hex_parsing() {
    let key = test_key(7);
    let pub_hex = hex::encode(key.verifying_key().as_bytes());
    assert_eq!(public_key_from_hex(&pub_hex).unwrap(), key.verifying_key());
    assert_eq!(
        public_key_from_hex(&format!("{pub_hex}\n")).unwrap(),
        key.verifying_key()
    );
    assert!(public_key_from_hex("abcd").is_err());
    assert!(public_key_from_hex(&"zz".repeat(32)).is_err());
    let sk = signing_key_from_hex(&hex::encode(key.to_bytes())).unwrap();
    assert_eq!(sk.verifying_key(), key.verifying_key());
    assert_eq!(key_id(&key.verifying_key()).len(), 16);
}

#[cfg(not(feature = "dev-unsigned"))]
#[test]
fn unsigned_loading_is_not_compiled_in_by_default() {
    // Nothing to call: `load_unsigned` does not exist without the feature. This test
    // documents that `cargo test` (no features) exercises the strict path only.
}

#[cfg(feature = "dev-unsigned")]
#[test]
fn dev_unsigned_loads_but_still_checks_the_hash() {
    let pack = fixture_pack();
    let bytes = tm_packs::compile_unsigned(&pack).unwrap();
    assert_eq!(tm_packs::load_unsigned(&bytes).unwrap().hash(), pack.hash());
    let text = String::from_utf8(bytes)
        .unwrap()
        .replace("Fixture action one", "Fixture action uno");
    assert!(matches!(
        tm_packs::load_unsigned(text.as_bytes()),
        Err(LoadError::HashMismatch)
    ));
    // The strict loader still refuses it.
    assert!(
        load(
            &tm_packs::compile_unsigned(&pack).unwrap(),
            &test_key(7).verifying_key()
        )
        .is_err()
    );
}
