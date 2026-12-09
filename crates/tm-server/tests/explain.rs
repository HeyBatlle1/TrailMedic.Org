//! `POST /v1/explain` end to end, with the real engine and packs and a
//! scripted model. No request leaves the machine.

mod common;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};
use tm_server::explain::{ModelClient, ModelError, ModelFuture, ModelRequest};
use tm_server::replay::{EngineReplayer, Replayer, StubReplayer};

/// Answers from a script, and remembers what it was asked.
#[derive(Default)]
struct ScriptedModel {
    replies: Mutex<VecDeque<Result<String, ModelError>>>,
    seen: Mutex<Vec<ModelRequest>>,
}

impl ScriptedModel {
    fn push(&self, r: Result<&str, ModelError>) {
        self.replies.lock().unwrap().push_back(r.map(str::to_owned));
    }
    fn last_user_message(&self) -> String {
        self.seen.lock().unwrap().last().unwrap().user.clone()
    }
    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl ModelClient for ScriptedModel {
    fn model(&self) -> &str {
        "scripted"
    }
    fn complete<'a>(&'a self, req: &'a ModelRequest) -> ModelFuture<'a> {
        self.seen.lock().unwrap().push(req.clone());
        let next = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(ModelError::Transport));
        Box::pin(async move { next })
    }
}

/// The real packs, signed with a fixed test key, filed in the app's packs dir.
fn install_real_pack(app: &TestApp) -> (tm_engine::Pack, String) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
    let pack = tm_packs::build_dir(&dir).expect("real packs build");
    let key = tm_packs::SigningKey::from_bytes(&[7u8; 32]);
    let bytes = tm_packs::sign(&pack, &key).expect("sign");
    let hash = pack.hash().to_string();
    std::fs::write(app.packs_dir.path().join(format!("{hash}.json")), bytes).unwrap();
    (pack, hash)
}

fn engine() -> Arc<dyn Replayer> {
    let key = tm_packs::SigningKey::from_bytes(&[7u8; 32]);
    Arc::new(EngineReplayer::new(key.verifying_key()))
}

/// A bleeding patient, scene answered safe: the engine moves on to bleeding.
fn bleeding_session(pack: &tm_engine::Pack) -> (Value, tm_engine::View) {
    let intake = tm_engine::Intake {
        conscious: Some(true),
        breathing: Some(true),
        obvious_bleeding: Some(true),
        tags: vec!["injury:bleeding".into()],
        mechanism: Some(MECHANISM.into()),
        ..Default::default()
    };
    let (session, _) = tm_engine::start(pack, intake).expect("start");
    let (session, view) = tm_engine::apply(
        pack,
        session,
        tm_engine::Event::Answer {
            node: "ps_scene".into(),
            value: "yes".into(),
        },
    )
    .expect("answer");
    (serde_json::to_value(&session).unwrap(), view)
}

/// Free text typed at intake: stays in the session, never goes to the model.
const MECHANISM: &str = "slipped on wet granite near the north fork";

const GOOD: &str = r#"{"explanation":"Press firmly on the wound with a cloth and keep pressing.","refs":[],"suggested_facts":[]}"#;
const DOSE: &str =
    r#"{"explanation":"Give 400 mg of ibuprofen for the pain.","refs":[],"suggested_facts":[]}"#;

#[tokio::test]
async fn explain_needs_a_token() {
    let app = TestApp::without_db();
    let r = app
        .call(
            Method::POST,
            "/v1/explain",
            None,
            Some(json!({"session": {}, "question": "why?"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn explain_without_a_key_is_unavailable() {
    let Some(app) = TestApp::with_db(engine(), lenient_http()).await else {
        skip("explain_without_a_key_is_unavailable");
        return;
    };
    let (pack, hash) = install_real_pack(&app);
    let (session, _) = bleeding_session(&pack);
    assert_eq!(session["pack_hash"], hash);
    let (_, tok) = app.account().await;
    let r = app
        .call(
            Method::POST,
            "/v1/explain",
            Some(&tok),
            Some(json!({"session": session, "question": "Why press so hard?"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "explain_unavailable"}));
}

#[tokio::test]
async fn explain_without_an_engine_is_unavailable() {
    let model = Arc::new(ScriptedModel::default());
    let Some(app) =
        TestApp::with_db_and_explainer(Arc::new(StubReplayer), lenient_http(), Some(model.clone()))
            .await
    else {
        skip("explain_without_an_engine_is_unavailable");
        return;
    };
    let (pack, _) = install_real_pack(&app);
    let (session, _) = bleeding_session(&pack);
    let (_, tok) = app.account().await;
    let r = app
        .call(
            Method::POST,
            "/v1/explain",
            Some(&tok),
            Some(json!({"session": session, "question": "Why?"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn explain_accepts_checks_and_rejects() {
    let model = Arc::new(ScriptedModel::default());
    let Some(app) =
        TestApp::with_db_and_explainer(engine(), lenient_http(), Some(model.clone())).await
    else {
        skip("explain_accepts_checks_and_rejects");
        return;
    };
    let (pack, _) = install_real_pack(&app);
    let (session, view) = bleeding_session(&pack);
    let (account, tok) = app.account().await;
    let ask = |q: &str| json!({"session": session, "question": q});

    // Accepted: the answer comes back as the guard parsed it.
    model.push(Ok(GOOD));
    let r = app
        .call(
            Method::POST,
            "/v1/explain",
            Some(&tok),
            Some(ask("  Why do I press so hard?  ")),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.json);
    assert_eq!(r.json["accepted"], true);
    assert_eq!(
        r.json["answer"],
        serde_json::from_str::<Value>(GOOD).unwrap()
    );
    // The prompt was built from the server's replay, not from anything else.
    let sent = model.last_user_message();
    assert!(sent.contains("Why do I press so hard?"));
    let current = view.current.as_ref().expect("a current step").node.clone();
    assert!(sent.contains(&current), "prompt names the current step");
    assert!(!sent.contains(&account.to_string()), "no account data");
    assert!(!sent.contains(MECHANISM), "no intake free text");
    assert!(
        model.seen.lock().unwrap()[0]
            .system
            .starts_with(tm_guard::prompt::prompt_version())
    );

    // Rejected: only `accepted: false`; the model's text never comes back.
    model.push(Ok(DOSE));
    let r = app
        .call(Method::POST, "/v1/explain", Some(&tok), Some(ask("Pain?")))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json, json!({"accepted": false}));
    assert!(!String::from_utf8_lossy(&r.bytes).contains("ibuprofen"));

    // Not JSON at all: rejected the same way.
    model.push(Ok("Sure! Here is my answer."));
    let r = app
        .call(Method::POST, "/v1/explain", Some(&tok), Some(ask("Why?")))
        .await;
    assert_eq!(r.json, json!({"accepted": false}));

    // A model refusal is no answer, not a failure.
    model.push(Err(ModelError::Refused));
    let r = app
        .call(Method::POST, "/v1/explain", Some(&tok), Some(ask("Why?")))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json, json!({"accepted": false}));

    // The API failing is a 502 with a code only.
    model.push(Err(ModelError::Status(529)));
    let r = app
        .call(Method::POST, "/v1/explain", Some(&tok), Some(ask("Why?")))
        .await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert_eq!(r.json, json!({"error": "explain_failed"}));

    let calls = model.calls();

    // Bad requests never reach the model.
    let long = "a".repeat(tm_guard::prompt::MAX_QUESTION_CHARS + 1);
    for body in [
        ask(&long),
        ask("   "),
        json!({"session": {"pack_hash": "nope", "events": []}, "question": "Why?"}),
        json!({"session": {"pack_hash": "0".repeat(64), "events": []}, "question": "Why?"}),
        json!({"session": {"pack_hash": session["pack_hash"], "events": [
            {"Answer": {"node": "no_such_node", "value": "yes"}}
        ]}, "question": "Why?"}),
    ] {
        let r = app
            .call(Method::POST, "/v1/explain", Some(&tok), Some(body))
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.json);
    }
    // The client cannot hand the server a View to trust.
    let r = app
        .call(
            Method::POST,
            "/v1/explain",
            Some(&tok),
            Some(json!({"session": session, "question": "Why?", "view": {"severity_level": "minor"}})),
        )
        .await;
    assert!(r.status.is_client_error());
    assert_eq!(model.calls(), calls);
}

#[tokio::test]
async fn explain_is_rate_limited() {
    let model = Arc::new(ScriptedModel::default());
    let mut http = lenient_http();
    http.explain.burst = 2;
    http.explain.refill = std::time::Duration::from_secs(3600);
    let Some(app) = TestApp::with_db_and_explainer(engine(), http, Some(model.clone())).await
    else {
        skip("explain_is_rate_limited");
        return;
    };
    let (pack, _) = install_real_pack(&app);
    let (session, _) = bleeding_session(&pack);
    let (_, tok) = app.account().await;
    let mut statuses = vec![];
    for _ in 0..3 {
        model.push(Ok(GOOD));
        let r = app
            .call(
                Method::POST,
                "/v1/explain",
                Some(&tok),
                Some(json!({"session": session, "question": "Why?"})),
            )
            .await;
        statuses.push(r.status);
    }
    assert_eq!(
        statuses,
        vec![
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::TOO_MANY_REQUESTS
        ]
    );
}
