//! HTTP-level tests. The first group runs everywhere (no database). The rest
//! need Postgres via TM_TEST_DATABASE_URL and print SKIPPED without it.

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use common::*;
use serde_json::{Value, json};
use tm_server::HttpConfig;
use tm_server::replay::StubReplayer;
use uuid::Uuid;

macro_rules! db_app {
    ($name:expr) => {
        db_app!($name, Arc::new(StubReplayer), lenient_http())
    };
    ($name:expr, $replayer:expr) => {
        db_app!($name, $replayer, lenient_http())
    };
    ($name:expr, $replayer:expr, $http:expr) => {
        match TestApp::with_db($replayer, $http).await {
            Some(app) => app,
            None => {
                skip($name);
                return;
            }
        }
    };
}

// ---------------------------------------------------------------------------
// No database needed

#[tokio::test]
async fn packs_latest_and_by_hash() {
    let app = TestApp::without_db();
    let r = app.call(Method::GET, "/v1/packs/latest", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["hash"], app.pack_hash);
    assert_eq!(r.json["version"], "2026.12.0");
    assert_eq!(r.json["key_id"], "testkey");
    assert_eq!(r.json["url"], format!("/v1/packs/{}", app.pack_hash));

    let r = app
        .call(
            Method::GET,
            &format!("/v1/packs/{}", app.pack_hash),
            None,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(r.headers["etag"], format!("\"{}\"", app.pack_hash));
    let on_disk =
        std::fs::read(app.packs_dir.path().join(format!("{}.json", app.pack_hash))).unwrap();
    assert_eq!(r.bytes, on_disk, "served byte for byte");

    let etag = format!("\"{}\"", app.pack_hash);
    let r = app
        .call_with(
            Method::GET,
            &format!("/v1/packs/{}", app.pack_hash),
            None,
            None,
            &[("if-none-match", &etag)],
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn packs_refuse_tampered_missing_and_traversal() {
    let app = TestApp::without_db();
    let path = app.packs_dir.path().join(format!("{}.json", app.pack_hash));
    let tampered = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"protocols\"", "\"protocolz\"");
    std::fs::write(&path, tampered).unwrap();
    let r = app
        .call(
            Method::GET,
            &format!("/v1/packs/{}", app.pack_hash),
            None,
            None,
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "never serve a pack whose hash does not match"
    );

    let r = app
        .call(
            Method::GET,
            &format!("/v1/packs/{}", "0".repeat(64)),
            None,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = app
        .call(Method::GET, "/v1/packs/..%2F..%2Fetc%2Fpasswd", None, None)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn security_headers_and_cors() {
    let app = TestApp::without_db();
    let r = app
        .call_with(
            Method::GET,
            "/v1/packs/latest",
            None,
            None,
            &[("origin", ORIGIN)],
        )
        .await;
    assert_eq!(r.headers["access-control-allow-origin"], ORIGIN);
    assert_eq!(r.headers["x-content-type-options"], "nosniff");
    assert_eq!(r.headers["x-frame-options"], "DENY");
    assert!(
        r.headers["strict-transport-security"]
            .to_str()
            .unwrap()
            .contains("max-age=")
    );
    assert!(r.headers.contains_key("content-security-policy"));

    let r = app
        .call_with(
            Method::GET,
            "/v1/packs/latest",
            None,
            None,
            &[("origin", "https://evil.example")],
        )
        .await;
    assert!(!r.headers.contains_key("access-control-allow-origin"));

    let r = app
        .call_with(
            Method::OPTIONS,
            "/v1/sessions",
            None,
            None,
            &[
                ("origin", ORIGIN),
                ("access-control-request-method", "PUT"),
                ("access-control-request-headers", "authorization"),
            ],
        )
        .await;
    assert_eq!(r.headers["access-control-allow-origin"], ORIGIN);
    assert!(!r.headers.contains_key("access-control-allow-credentials"));
}

#[tokio::test]
async fn private_routes_need_a_valid_token() {
    let app = TestApp::without_db();
    for (m, uri) in [
        (Method::GET, "/v1/sessions"),
        (Method::GET, "/v1/contacts"),
        (Method::GET, "/v1/account"),
        (Method::DELETE, "/v1/account"),
        (Method::POST, "/v1/auth/logout"),
    ] {
        let r = app.call(m.clone(), uri, None, None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{m} {uri}");
        let r = app
            .call(m.clone(), uri, Some("v1.forged.token"), None)
            .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{m} {uri}");
    }
}

#[tokio::test]
async fn oversized_body_rejected_and_unknown_route_is_json_404() {
    let app = TestApp::without_db();
    let huge =
        json!({ "revision": 1, "session": { "events": ["x".repeat(600 * 1024)] }, "view": {} });
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{}", Uuid::new_v4()),
            Some("t"),
            Some(huge),
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    let r = app.call(Method::GET, "/nope", None, None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.json["error"], "not_found");
}

#[tokio::test]
async fn health_reports_degraded_without_db() {
    let app = TestApp::without_db();
    let r = app.call(Method::GET, "/health", None, None).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json["db"], "unreachable");
    assert_eq!(r.json["replay_engine"], Value::Null);
}

// ---------------------------------------------------------------------------
// Database tests

#[tokio::test]
async fn health_ok_with_db() {
    let app = db_app!("health_ok_with_db");
    let r = app.call(Method::GET, "/health", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["status"], "ok");
}

/// Full passkey lifecycle with a software authenticator doing real
/// signatures: register, sign in, refresh, refresh-token reuse, sign out.
#[tokio::test]
async fn passkey_register_login_refresh_logout() {
    use webauthn_authenticator_rs::WebauthnAuthenticator;
    use webauthn_authenticator_rs::prelude::Url;
    use webauthn_authenticator_rs::softpasskey::SoftPasskey;
    use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};

    let app = db_app!("passkey_register_login_refresh_logout");
    let origin = Url::parse(ORIGIN).unwrap();
    let mut authenticator = SoftPasskey::new(true);

    // Register.
    let start = app
        .call(
            Method::POST,
            "/v1/auth/register/start",
            None,
            Some(json!({"label": "Trail phone"})),
        )
        .await;
    assert_eq!(start.status, StatusCode::OK);
    let mut options = start.json["options"].clone();
    assert_eq!(
        options["publicKey"]["authenticatorSelection"]["residentKey"],
        "required"
    );
    assert_eq!(options["publicKey"]["user"]["name"], "Trail phone");
    // The software authenticator cannot store resident keys; a phone's passkey
    // manager can. Relax only what is sent to the test authenticator.
    options["publicKey"]["authenticatorSelection"]["residentKey"] = json!("discouraged");
    options["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(false);
    let ccr: CreationChallengeResponse = serde_json::from_value(options).unwrap();
    let cred = authenticator.do_registration(origin.clone(), ccr).unwrap();
    let cred_json = serde_json::to_value(&cred).unwrap();
    let fin = app
        .call(
            Method::POST,
            "/v1/auth/register/finish",
            None,
            Some(json!({ "ceremony_id": start.json["ceremony_id"], "credential": cred_json })),
        )
        .await;
    assert_eq!(fin.status, StatusCode::OK, "{:?}", fin.json);
    let account_id: Uuid = serde_json::from_value(fin.json["account_id"].clone()).unwrap();
    let access = fin.json["access_token"].as_str().unwrap().to_string();

    // Ceremonies are single use.
    let again = app
        .call(
            Method::POST,
            "/v1/auth/register/finish",
            None,
            Some(json!({ "ceremony_id": start.json["ceremony_id"], "credential": cred_json })),
        )
        .await;
    assert_eq!(again.status, StatusCode::UNAUTHORIZED);

    let info = app
        .call(Method::GET, "/v1/account", Some(&access), None)
        .await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!(info.json["passkeys"].as_array().unwrap().len(), 1);

    // Sign in (usernameless). A real passkey returns the user handle and picks
    // its own credential; the test adds both for the software authenticator.
    let start = app
        .call(Method::POST, "/v1/auth/login/start", None, None)
        .await;
    assert_eq!(start.status, StatusCode::OK);
    let mut options = start.json["options"].clone();
    assert!(options.get("mediation").is_none());
    options["publicKey"]["allowCredentials"] =
        json!([{ "type": "public-key", "id": cred_json["id"] }]);
    let rcr: RequestChallengeResponse = serde_json::from_value(options).unwrap();
    let assertion = authenticator
        .do_authentication(origin.clone(), rcr)
        .unwrap();
    let mut assertion_json = serde_json::to_value(&assertion).unwrap();
    assertion_json["response"]["userHandle"] = json!(B64.encode(account_id.as_bytes()));

    // Wrong user handle (someone else's account id): rejected.
    let mut wrong = assertion_json.clone();
    wrong["response"]["userHandle"] = json!(B64.encode(Uuid::new_v4().as_bytes()));
    let bad = app
        .call(
            Method::POST,
            "/v1/auth/login/finish",
            None,
            Some(json!({ "ceremony_id": start.json["ceremony_id"], "credential": wrong })),
        )
        .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    // ...and that burned the challenge, so the real answer to it fails too.
    let burned = app
        .call(
            Method::POST,
            "/v1/auth/login/finish",
            None,
            Some(json!({ "ceremony_id": start.json["ceremony_id"], "credential": assertion_json })),
        )
        .await;
    assert_eq!(burned.status, StatusCode::UNAUTHORIZED);

    // Fresh challenge, correct answer.
    let start = app
        .call(Method::POST, "/v1/auth/login/start", None, None)
        .await;
    let mut options = start.json["options"].clone();
    options["publicKey"]["allowCredentials"] =
        json!([{ "type": "public-key", "id": cred_json["id"] }]);
    let rcr: RequestChallengeResponse = serde_json::from_value(options).unwrap();
    let assertion = authenticator
        .do_authentication(origin.clone(), rcr)
        .unwrap();
    let mut assertion_json = serde_json::to_value(&assertion).unwrap();
    assertion_json["response"]["userHandle"] = json!(B64.encode(account_id.as_bytes()));
    let login = app
        .call(
            Method::POST,
            "/v1/auth/login/finish",
            None,
            Some(json!({ "ceremony_id": start.json["ceremony_id"], "credential": assertion_json })),
        )
        .await;
    assert_eq!(login.status, StatusCode::OK, "{:?}", login.json);
    assert_eq!(login.json["account_id"], json!(account_id));
    let access2 = login.json["access_token"].as_str().unwrap().to_string();
    let refresh2 = login.json["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(access, access2);

    // Refresh rotates.
    let r = app
        .call(
            Method::POST,
            "/v1/auth/refresh",
            None,
            Some(json!({ "refresh_token": refresh2 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let refresh3 = r.json["refresh_token"].as_str().unwrap().to_string();
    let access3 = r.json["access_token"].as_str().unwrap().to_string();
    assert_ne!(refresh2, refresh3);
    assert_eq!(
        app.call(Method::GET, "/v1/account", Some(&access3), None)
            .await
            .status,
        StatusCode::OK
    );

    // Replaying the old refresh token = theft signal: that device session dies.
    let r = app
        .call(
            Method::POST,
            "/v1/auth/refresh",
            None,
            Some(json!({ "refresh_token": refresh2 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = app
        .call(
            Method::POST,
            "/v1/auth/refresh",
            None,
            Some(json!({ "refresh_token": refresh3 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.call(Method::GET, "/v1/account", Some(&access3), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // The registration device is unaffected; signing it out kills its token at once.
    assert_eq!(
        app.call(Method::GET, "/v1/account", Some(&access), None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        app.call(Method::POST, "/v1/auth/logout", Some(&access), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::GET, "/v1/account", Some(&access), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn logout_all_revokes_every_device() {
    let app = db_app!("logout_all_revokes_every_device");
    let (id, t1) = app.account().await;
    let mut tx = app.pool.begin().await.unwrap();
    let t2 = tm_server::auth::start_auth_session(&mut tx, &app.state.keys, id)
        .await
        .unwrap()
        .access_token;
    tx.commit().await.unwrap();
    assert_eq!(
        app.call(Method::POST, "/v1/auth/logout-all", Some(&t1), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::GET, "/v1/sessions", Some(&t2), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn session_sync_revision_rules() {
    let app = db_app!("session_sync_revision_rules");
    let (_, tok) = app.account().await;
    let id = Uuid::new_v4();
    let uri = format!("/v1/sessions/{id}");
    let v1 = session_body(
        &app.pack_hash,
        1,
        "fell off ledge",
        json!({"severity_level": "critical"}),
    );

    let r = app
        .call(Method::PUT, &uri, Some(&tok), Some(v1.clone()))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json);
    assert_eq!(r.json["status"], "stored");
    assert_eq!(r.json["replay"]["status"], "engine_unavailable");

    // Retry of the same upload: harmless.
    let r = app
        .call(Method::PUT, &uri, Some(&tok), Some(v1.clone()))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["status"], "unchanged");

    // Same revision, different content: conflict.
    let mut clash = v1.clone();
    clash["view"] = json!({"severity_level": "minor"});
    let r = app.call(Method::PUT, &uri, Some(&tok), Some(clash)).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json["error"], "conflict");

    let v3 = session_body(
        &app.pack_hash,
        3,
        "fell off ledge",
        json!({"severity_level": "serious"}),
    );
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(v3))
            .await
            .status,
        StatusCode::OK
    );

    // Older revision: stale, server keeps rev 3.
    let v2 = session_body(&app.pack_hash, 2, "fell off ledge", json!({}));
    let r = app.call(Method::PUT, &uri, Some(&tok), Some(v2)).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json["error"], "stale");
    assert_eq!(r.json["server_revision"], 3);

    let list = app
        .call(Method::GET, "/v1/sessions", Some(&tok), None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    let items = list.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["revision"], 3);
    assert_eq!(items[0]["view"]["severity_level"], "serious");
    assert_eq!(
        items[0]["session"]["events"][0]["Start"]["mechanism"],
        "fell off ledge"
    );
    assert_eq!(items[0]["location"]["lat"], 39.9612);

    // Bad bodies.
    let mut bad = session_body(&app.pack_hash, 4, "x", json!({}));
    bad["session"]["pack_hash"] = json!("nothex");
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(bad))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let mut extra = session_body(&app.pack_hash, 4, "x", json!({}));
    extra["chat"] = json!("removed feature");
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(extra))
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn sync_cursor_pages_and_tombstones() {
    let app = db_app!("sync_cursor_pages_and_tombstones");
    let (_, tok) = app.account().await;
    let ids: Vec<Uuid> = (0..5).map(|_| Uuid::new_v4()).collect();
    for id in &ids {
        let r = app
            .call(
                Method::PUT,
                &format!("/v1/sessions/{id}"),
                Some(&tok),
                Some(session_body(&app.pack_hash, 1, "m", json!({}))),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK);
    }
    let p1 = app
        .call(Method::GET, "/v1/sessions?limit=2", Some(&tok), None)
        .await;
    assert_eq!(p1.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(p1.json["has_more"], true);
    let c1 = p1.json["cursor"].as_str().unwrap().to_string();
    let p2 = app
        .call(
            Method::GET,
            &format!("/v1/sessions?since={c1}&limit=10"),
            Some(&tok),
            None,
        )
        .await;
    assert_eq!(p2.json["items"].as_array().unwrap().len(), 3);
    assert_eq!(p2.json["has_more"], false);
    let c2 = p2.json["cursor"].as_str().unwrap().to_string();

    // Nothing new.
    let p3 = app
        .call(
            Method::GET,
            &format!("/v1/sessions?since={c2}"),
            Some(&tok),
            None,
        )
        .await;
    assert!(p3.json["items"].as_array().unwrap().is_empty());
    assert_eq!(p3.json["cursor"], c2);

    // Delete shows up as a tombstone after the cursor, with no data.
    let del = format!("/v1/sessions/{}", ids[0]);
    assert_eq!(
        app.call(Method::DELETE, &del, Some(&tok), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::DELETE, &del, Some(&tok), None)
            .await
            .status,
        StatusCode::NO_CONTENT,
        "idempotent"
    );
    let p4 = app
        .call(
            Method::GET,
            &format!("/v1/sessions?since={c2}"),
            Some(&tok),
            None,
        )
        .await;
    let items = p4.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["deleted"], true);
    assert!(items[0].get("session").is_none());
    let raw: (Option<Vec<u8>>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT event_log_ct, location_ct FROM sync_sessions WHERE id = $1")
            .bind(ids[0])
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(
        raw,
        (None, None),
        "delete wipes the data, not just hides it"
    );

    // A deleted id is never reused.
    let r = app
        .call(
            Method::PUT,
            &del,
            Some(&tok),
            Some(session_body(&app.pack_hash, 9, "m", json!({}))),
        )
        .await;
    assert_eq!(r.status, StatusCode::GONE);
    assert_eq!(
        app.call(Method::GET, "/v1/sessions?since=abc", Some(&tok), None)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn accounts_are_isolated() {
    let app = db_app!("accounts_are_isolated");
    let (_, alice) = app.account().await;
    let (_, bob) = app.account().await;
    let shared = Uuid::new_v4();
    let uri = format!("/v1/sessions/{shared}");

    let r = app
        .call(
            Method::PUT,
            &uri,
            Some(&alice),
            Some(session_body(&app.pack_hash, 5, "alice-secret", json!({}))),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let cid = Uuid::new_v4();
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/contacts/{cid}"),
            Some(&alice),
            Some(json!({"revision": 1, "name": "Alice Mom", "phone": "555-0100"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);

    // Bob sees nothing of Alice's.
    let r = app
        .call(Method::GET, "/v1/sessions", Some(&bob), None)
        .await;
    assert!(r.json["items"].as_array().unwrap().is_empty());
    let r = app
        .call(Method::GET, "/v1/contacts", Some(&bob), None)
        .await;
    assert!(r.json["items"].as_array().unwrap().is_empty());

    // Bob writing the same UUID creates his own record (rev 1 is not "stale"
    // against Alice's rev 5: he cannot even tell hers exists).
    let r = app
        .call(
            Method::PUT,
            &uri,
            Some(&bob),
            Some(session_body(&app.pack_hash, 1, "bob-data", json!({}))),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["status"], "stored");
    // Bob deleting that UUID or Alice's contact id touches only his rows.
    assert_eq!(
        app.call(Method::DELETE, &uri, Some(&bob), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(
            Method::DELETE,
            &format!("/v1/contacts/{cid}"),
            Some(&bob),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/contacts/{cid}"),
            Some(&bob),
            Some(json!({"revision": 9, "name": "x", "phone": "1"})),
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::GONE,
        "Bob's own tombstone, not Alice's contact"
    );

    // Alice's data is intact.
    let r = app
        .call(Method::GET, "/v1/sessions", Some(&alice), None)
        .await;
    let items = r.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["revision"], 5);
    assert_eq!(items[0]["deleted"], false);
    assert_eq!(
        items[0]["session"]["events"][0]["Start"]["mechanism"],
        "alice-secret"
    );
    let r = app
        .call(Method::GET, "/v1/contacts", Some(&alice), None)
        .await;
    assert_eq!(r.json["items"][0]["name"], "Alice Mom");
    assert_eq!(r.json["items"][0]["deleted"], false);

    // Bob's listing never contains Alice's marker.
    let r = app
        .call(Method::GET, "/v1/sessions", Some(&bob), None)
        .await;
    assert!(!String::from_utf8_lossy(&r.bytes).contains("alice-secret"));
}

#[tokio::test]
async fn data_is_encrypted_at_rest() {
    let app = db_app!("data_is_encrypted_at_rest");
    let (account, tok) = app.account().await;
    let id = Uuid::new_v4();
    let marker = "MARKER-compound-fracture-left-tibia";
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{id}"),
            Some(&tok),
            Some(session_body(
                &app.pack_hash,
                1,
                marker,
                json!({"note": marker}),
            )),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let cid = Uuid::new_v4();
    app.call(
        Method::PUT,
        &format!("/v1/contacts/{cid}"),
        Some(&tok),
        Some(json!({"revision": 1, "name": marker, "phone": "+15550100"})),
    )
    .await;

    // Dump every byte of every row the way a leaked backup would.
    let dump: Vec<String> = sqlx::query_scalar(
        "SELECT row_to_json(s)::text FROM sync_sessions s
         UNION ALL SELECT row_to_json(c)::text FROM emergency_contacts c
         UNION ALL SELECT row_to_json(a)::text FROM accounts a",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap();
    let all = dump.join("\n");
    assert!(
        !all.contains("MARKER"),
        "plaintext leaked into the database"
    );
    assert!(!all.contains("39.9612"), "location stored in plaintext");
    assert!(!all.contains("15550100"), "phone stored in plaintext");
    // Hex form of the marker, in case of bytea rendering.
    assert!(!all.contains(&hex::encode("MARKER")));

    // Ciphertext moved into another row does not decrypt (AAD binding).
    let other = Uuid::new_v4();
    app.call(
        Method::PUT,
        &format!("/v1/sessions/{other}"),
        Some(&tok),
        Some(session_body(&app.pack_hash, 1, "other", json!({}))),
    )
    .await;
    sqlx::query(
        "UPDATE sync_sessions SET event_log_ct = (SELECT event_log_ct FROM sync_sessions WHERE id = $1)
         WHERE id = $2 AND account_id = $3",
    )
    .bind(id)
    .bind(other)
    .bind(account)
    .execute(&app.pool)
    .await
    .unwrap();
    let r = app
        .call(Method::GET, "/v1/sessions", Some(&tok), None)
        .await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn contacts_crud() {
    let app = db_app!("contacts_crud");
    let (_, tok) = app.account().await;
    let id = Uuid::new_v4();
    let uri = format!("/v1/contacts/{id}");
    let c1 = json!({"revision": 1, "name": "Sam", "phone": "+1 317 555 0100", "relationship": "brother"});
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(c1.clone()))
            .await
            .json["status"],
        "stored"
    );
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(c1)).await.json["status"],
        "unchanged"
    );
    let c2 = json!({"revision": 2, "name": "Sam B", "phone": "+1 317 555 0100"});
    assert_eq!(
        app.call(Method::PUT, &uri, Some(&tok), Some(c2))
            .await
            .status,
        StatusCode::OK
    );
    let list = app
        .call(Method::GET, "/v1/contacts", Some(&tok), None)
        .await;
    let items = list.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "Sam B");
    assert_eq!(items[0]["relationship"], Value::Null);
    let r = app
        .call(
            Method::PUT,
            &uri,
            Some(&tok),
            Some(json!({"revision": 3, "name": "", "phone": "1"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        app.call(Method::DELETE, &uri, Some(&tok), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let list = app
        .call(Method::GET, "/v1/contacts", Some(&tok), None)
        .await;
    assert_eq!(list.json["items"][0]["deleted"], true);
}

#[tokio::test]
async fn replay_match_divergence_and_unknown_pack() {
    let server_view = json!({"severity_level": "critical", "red_flags": ["Life-threatening bleeding"], "evacuate": "now"});
    let app = db_app!(
        "replay_match_divergence_and_unknown_pack",
        Arc::new(FixedReplayer(server_view.clone()))
    );
    let (account, tok) = app.account().await;

    // Phone and server agree on every field the phone sent.
    let id = Uuid::new_v4();
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{id}"),
            Some(&tok),
            Some(session_body(
                &app.pack_hash,
                1,
                "m",
                json!({"severity_level": "critical"}),
            )),
        )
        .await;
    assert_eq!(r.json["replay"]["status"], "match");
    assert_eq!(r.json["server_view"], server_view);

    // They disagree: stored anyway, divergence recorded with field names only.
    let id2 = Uuid::new_v4();
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{id2}"),
            Some(&tok),
            Some(session_body(
                &app.pack_hash,
                1,
                "m",
                json!({"severity_level": "minor", "evacuate": "now"}),
            )),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["replay"]["status"], "diverged");
    assert_eq!(
        r.json["replay"]["differing_keys"],
        json!(["severity_level"])
    );
    type DivergenceRow = (Uuid, Uuid, Vec<String>, Option<String>, Option<String>);
    let rows: Vec<DivergenceRow> = sqlx::query_as(
        "SELECT account_id, session_id, differing_keys, client_engine_version, server_engine_version FROM engine_divergences",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![(
            account,
            id2,
            vec!["severity_level".to_string()],
            Some("0.1.0".into()),
            Some("test-engine-1".into())
        )]
    );

    // Engine refuses: recorded as a divergence, message not stored.
    let id3 = Uuid::new_v4();
    let mut body = session_body(&app.pack_hash, 1, "m", json!({}));
    body["session"]["force_engine_error"] = json!(true);
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{id3}"),
            Some(&tok),
            Some(body),
        )
        .await;
    assert_eq!(r.json["replay"]["status"], "engine_error");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_divergences")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(n, 2);
    let dump: Vec<String> =
        sqlx::query_scalar("SELECT row_to_json(d)::text FROM engine_divergences d")
            .fetch_all(&app.pool)
            .await
            .unwrap();
    assert!(!dump.join("").contains("patient said"));

    // Pack the server does not have: stored, not replayed, no divergence.
    let id4 = Uuid::new_v4();
    let r = app
        .call(
            Method::PUT,
            &format!("/v1/sessions/{id4}"),
            Some(&tok),
            Some(session_body(
                &"f".repeat(64),
                1,
                "m",
                json!({"severity_level": "minor"}),
            )),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["replay"]["status"], "pack_unavailable");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_divergences")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(n, 2);

    // The server view round-trips through sync.
    let list = app
        .call(Method::GET, "/v1/sessions", Some(&tok), None)
        .await;
    let first = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == json!(id))
        .unwrap()
        .clone();
    assert_eq!(first["server_view"], server_view);
    assert_eq!(first["replay_status"], "match");
}

#[tokio::test]
async fn delete_account_removes_everything() {
    let app = db_app!("delete_account_removes_everything");
    let (account, tok) = app.account().await;
    app.call(
        Method::PUT,
        &format!("/v1/sessions/{}", Uuid::new_v4()),
        Some(&tok),
        Some(session_body(&app.pack_hash, 1, "m", json!({}))),
    )
    .await;
    app.call(
        Method::PUT,
        &format!("/v1/contacts/{}", Uuid::new_v4()),
        Some(&tok),
        Some(json!({"revision": 1, "name": "a", "phone": "1"})),
    )
    .await;
    assert_eq!(
        app.call(Method::DELETE, "/v1/account", Some(&tok), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    for table in [
        "accounts",
        "auth_sessions",
        "sync_sessions",
        "emergency_contacts",
        "passkeys",
    ] {
        let col = if table == "accounts" {
            "id"
        } else {
            "account_id"
        };
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table} WHERE {col} = $1"))
            .bind(account)
            .fetch_one(&app.pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
    assert_eq!(
        app.call(Method::GET, "/v1/sessions", Some(&tok), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn auth_routes_are_rate_limited() {
    let mut http = HttpConfig::new(vec![ORIGIN.to_string()], 0);
    http.auth.burst = 3;
    http.auth.refill = Duration::from_secs(60);
    let app = db_app!("auth_routes_are_rate_limited", Arc::new(StubReplayer), http);
    for _ in 0..3 {
        assert_eq!(
            app.call(Method::POST, "/v1/auth/login/start", None, None)
                .await
                .status,
            StatusCode::OK
        );
    }
    let r = app
        .call_with(
            Method::POST,
            "/v1/auth/login/start",
            None,
            None,
            &[("origin", ORIGIN)],
        )
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        r.headers["access-control-allow-origin"], ORIGIN,
        "browser can read the 429"
    );
    // Non-auth routes keep working.
    assert_eq!(
        app.call(Method::GET, "/v1/packs/latest", None, None)
            .await
            .status,
        StatusCode::OK
    );
}
