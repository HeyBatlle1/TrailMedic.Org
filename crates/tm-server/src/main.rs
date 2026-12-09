//! tm-server binary: read config from the environment, migrate, serve.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::ConnectOptions;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tm_server::config::Config;
use tm_server::replay::{EngineReplayer, Replayer, StubReplayer};
use tm_server::{AppState, HttpConfig, MIGRATOR, router};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_env("TM_LOG")
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=warn")),
        )
        .init();

    if let Err(e) = run().await {
        tracing::error!(error = %e, "tm-server failed to start");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let cfg = Config::from_env().map_err(|e| e.to_string())?;
    tracing::info!(config = ?cfg, "starting tm-server");

    let opts: PgConnectOptions = cfg
        .database_url
        .parse()
        .map_err(|_| "TM_DATABASE_URL is not a valid Postgres URL")?;
    // Never log SQL text at info; bound values are never logged by sqlx.
    let opts = opts.log_statements(log::LevelFilter::Debug);
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(opts)
        .await
        .map_err(|e| format!("cannot connect to Postgres: {e}"))?;
    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| format!("migration failed: {e}"))?;

    let replayer: Arc<dyn Replayer> = match cfg.pack_public_key {
        Some(key) => Arc::new(EngineReplayer::new(key)),
        None => {
            tracing::warn!("TM_PACK_PUBKEY not set: sessions are stored but not replayed");
            Arc::new(StubReplayer)
        }
    };
    let explainer = tm_server::explain::from_key(cfg.anthropic_api_key.as_ref())?;
    if explainer.is_none() {
        tracing::warn!("ANTHROPIC_API_KEY not set: POST /v1/explain answers 503");
    }
    let state = AppState::new(&cfg, pool, replayer)?.with_explainer(explainer);
    let app = router(
        state,
        &HttpConfig::new(cfg.cors_origins.clone(), cfg.trusted_proxy_hops),
    );

    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .map_err(|e| format!("cannot bind {}: {e}", cfg.bind))?;
    tracing::info!(addr = %cfg.bind, "listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await
    .map_err(|e| e.to_string())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}
