//! Test harness: a fresh Postgres database per test (when
//! `TM_TEST_DATABASE_URL` is set), a temp packs dir, and a helper to call the
//! router in-process.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use base64::Engine as _;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, PgConnection, PgPool};
use tm_server::config::Config;
use tm_server::replay::{Replayer, StubReplayer};
use tm_server::{AppState, HttpConfig, MIGRATOR};
use tower::ServiceExt;
use uuid::Uuid;

pub const ORIGIN: &str = "https://trailmedic.example";
pub const RP_ID: &str = "trailmedic.example";

pub fn test_db_url() -> Option<String> {
    std::env::var("TM_TEST_DATABASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
}

/// Print why a DB test did nothing, so a green run without Postgres is honest.
pub fn skip(test: &str) {
    eprintln!(
        "SKIPPED {test}: TM_TEST_DATABASE_URL is not set (needs a Postgres role with CREATEDB)"
    );
}

pub fn random_master_key_b64() -> String {
    let mut k = [0u8; 32];
    getrandom::fill(&mut k).unwrap();
    base64::engine::general_purpose::STANDARD.encode(k)
}

/// A compiled pack with a correct hash (placeholder signature).
pub fn write_pack(dir: &std::path::Path, pack: Value, make_latest: bool) -> String {
    let hash = hex::encode(tm_server::crypto::sha256(&tm_server::canonical::to_vec(
        &pack,
    )));
    let doc = json!({ "pack": pack, "hash": hash, "sig": "00", "key_id": "testkey" });
    std::fs::write(
        dir.join(format!("{hash}.json")),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    if make_latest {
        std::fs::write(
            dir.join("latest.json"),
            json!({ "hash": hash, "version": "2026.12.0" }).to_string(),
        )
        .unwrap();
    }
    hash
}

pub fn config(db_url: &str, packs: &std::path::Path) -> Config {
    let master = random_master_key_b64();
    let db_url = db_url.to_string();
    let packs = packs.to_string_lossy().to_string();
    Config::from_lookup(move |k| match k {
        "TM_DATABASE_URL" => Some(db_url.clone()),
        "TM_MASTER_KEY" => Some(master.clone()),
        "TM_PACKS_DIR" => Some(packs.clone()),
        "TM_RP_ID" => Some(RP_ID.into()),
        "TM_RP_ORIGIN" => Some(ORIGIN.into()),
        _ => None,
    })
    .unwrap()
}

pub fn lenient_http() -> HttpConfig {
    let mut h = HttpConfig::new(vec![ORIGIN.to_string()], 0);
    h.general.burst = 10_000;
    h.auth.burst = 10_000;
    h.explain.burst = 10_000;
    h
}

pub struct TestApp {
    pub router: Router,
    pub state: AppState,
    pub pool: PgPool,
    pub pack_hash: String,
    pub packs_dir: tempfile::TempDir,
    db_name: Option<String>,
    admin_url: Option<String>,
}

impl TestApp {
    /// Router backed by a pool that never connects. For tests that must pass
    /// without Postgres (packs, CORS, headers, auth rejection).
    pub fn without_db() -> TestApp {
        let packs_dir = tempfile::tempdir().unwrap();
        let pack_hash = write_pack(
            packs_dir.path(),
            json!({"protocols": [], "version": 1}),
            true,
        );
        let cfg = config("postgres://nobody@127.0.0.1:1/none", packs_dir.path());
        let pool = PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(200))
            .connect_lazy(&cfg.database_url)
            .unwrap();
        let state = AppState::new(&cfg, pool.clone(), Arc::new(StubReplayer)).unwrap();
        let router = tm_server::router(state.clone(), &lenient_http());
        TestApp {
            router,
            state,
            pool,
            pack_hash,
            packs_dir,
            db_name: None,
            admin_url: None,
        }
    }

    /// Fresh database, migrated. `None` when TM_TEST_DATABASE_URL is unset.
    pub async fn with_db(replayer: Arc<dyn Replayer>, http: HttpConfig) -> Option<TestApp> {
        Self::with_db_and_explainer(replayer, http, None).await
    }

    /// As `with_db`, with a model client for `POST /v1/explain`.
    pub async fn with_db_and_explainer(
        replayer: Arc<dyn Replayer>,
        http: HttpConfig,
        explainer: Option<Arc<dyn tm_server::explain::ModelClient>>,
    ) -> Option<TestApp> {
        let admin_url = test_db_url()?;
        let db_name = format!("tm_t_{}", Uuid::new_v4().simple());
        let mut admin = PgConnection::connect(&admin_url)
            .await
            .expect("connect TM_TEST_DATABASE_URL");
        sqlx::query(&format!("CREATE DATABASE {db_name}"))
            .execute(&mut admin)
            .await
            .unwrap();
        admin.close().await.ok();

        let mut url = url::Url::parse(&admin_url).unwrap();
        url.set_path(&db_name);
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(url.as_str())
            .await
            .unwrap();
        MIGRATOR.run(&pool).await.unwrap();

        let packs_dir = tempfile::tempdir().unwrap();
        let pack_hash = write_pack(
            packs_dir.path(),
            json!({"protocols": [{"id": "hemorrhage"}], "version": 1}),
            true,
        );
        let cfg = config(url.as_str(), packs_dir.path());
        let state = AppState::new(&cfg, pool.clone(), replayer)
            .unwrap()
            .with_explainer(explainer);
        let router = tm_server::router(state.clone(), &http);
        Some(TestApp {
            router,
            state,
            pool,
            pack_hash,
            packs_dir,
            db_name: Some(db_name),
            admin_url: Some(admin_url),
        })
    }

    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Resp {
        self.call_with(method, uri, token, body, &[]).await
    }

    pub async fn call_with(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Resp {
        let mut b = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let body = match body {
            Some(v) => {
                let bytes = serde_json::to_vec(&v).unwrap();
                b = b
                    .header("content-type", "application/json")
                    .header("content-length", bytes.len());
                Body::from(bytes)
            }
            None => Body::empty(),
        };
        let mut req = b.body(body).unwrap();
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 7], 40000))));
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Resp {
            status,
            headers,
            json,
            bytes: bytes.to_vec(),
        }
    }

    /// Make an account and a signed-in device directly (skipping WebAuthn,
    /// which has its own end-to-end test).
    pub async fn account(&self) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await.unwrap();
        tm_server::auth::create_account(&mut tx, &self.state.keys, id)
            .await
            .unwrap();
        let t = tm_server::auth::start_auth_session(&mut tx, &self.state.keys, id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (id, t.access_token)
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let (Some(db), Some(admin)) = (self.db_name.take(), self.admin_url.take()) else {
            return;
        };
        // Async cleanup from Drop: run it on a throwaway runtime in its own thread.
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                if let Ok(mut c) = PgConnection::connect(&admin).await {
                    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {db} WITH (FORCE)"))
                        .execute(&mut c)
                        .await;
                }
            });
        })
        .join();
    }
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
    pub bytes: Vec<u8>,
}

/// A replayer that always produces the same View, for divergence tests.
pub struct FixedReplayer(pub Value);

impl Replayer for FixedReplayer {
    fn engine_version(&self) -> Option<&str> {
        Some("test-engine-1")
    }
    fn replay(
        &self,
        _pack: &Value,
        session: &Value,
    ) -> Result<Value, tm_server::replay::ReplayError> {
        if session.get("force_engine_error").is_some() {
            return Err(tm_server::replay::ReplayError::Engine(
                "patient said X".into(),
            ));
        }
        Ok(self.0.clone())
    }
}

pub fn session_body(pack_hash: &str, revision: i64, marker: &str, view: Value) -> Value {
    json!({
        "revision": revision,
        "session": {
            "pack_hash": pack_hash,
            "engine_version": "0.1.0",
            "events": [
                { "Start": { "tags": ["injury:bleeding"], "mechanism": marker } },
                { "Answer": { "node": "hem_check_spurting", "value": "yes" } }
            ]
        },
        "view": view,
        "location": { "lat": 39.9612, "lon": -86.2797, "accuracy_m": 12.0 }
    })
}
