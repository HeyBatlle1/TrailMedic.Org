//! Routes and the middleware stack around them.
//!
//! From the outside in, every request passes through:
//! 1. tracing (method, route template, status, latency; never bodies, query
//!    strings, headers or path ids),
//! 2. CORS (only the configured app origins),
//! 3. security headers,
//! 4. a 15-second timeout,
//! 5. a body size limit,
//! 6. a per-IP rate limit (tighter on sign-in routes and on `/v1/explain`,
//!    which calls a paid model),
//! 7. the handler.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, MatchedPath, State};
use axum::http::{HeaderName, HeaderValue, Method, Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use governor::middleware::NoOpMiddleware;
use serde_json::json;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::KeyExtractor;
use tower_governor::{GovernorError, GovernorLayer};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::{AppState, auth, explain, packs, sync};

/// Largest accepted request body. A long field session is a few hundred events.
pub const MAX_BODY_BYTES: usize = 512 * 1024;

/// Per-IP token bucket: one request refilled every `refill`, up to `burst`.
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    pub refill: Duration,
    pub burst: u32,
}

#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub cors_origins: Vec<String>,
    pub trusted_proxy_hops: usize,
    /// Every route.
    pub general: RateLimit,
    /// Passkey and token routes (account creation, sign-in, refresh).
    pub auth: RateLimit,
    /// `POST /v1/explain`, on top of `general`: each call costs a model request.
    pub explain: RateLimit,
}

impl HttpConfig {
    pub fn new(cors_origins: Vec<String>, trusted_proxy_hops: usize) -> Self {
        HttpConfig {
            cors_origins,
            trusted_proxy_hops,
            // 20 requests/second sustained, bursts of 120: a phone coming back
            // into signal can push its whole backlog at once.
            general: RateLimit {
                refill: Duration::from_millis(50),
                burst: 120,
            },
            // One every 2 seconds, bursts of 10.
            auth: RateLimit {
                refill: Duration::from_secs(2),
                burst: 10,
            },
            // One every 3 seconds, bursts of 10: a person asks a few questions
            // in a row, then reads.
            explain: RateLimit {
                refill: Duration::from_secs(3),
                burst: 10,
            },
        }
    }
}

/// Rate-limit key: the client's IP. Behind `n` trusted proxies, the client is
/// the n-th address from the right of `X-Forwarded-For` (the left part is
/// whatever the client claimed, so it is never trusted). IPv6 addresses are
/// grouped by /64, since one device usually controls a whole /64.
#[derive(Debug, Clone, Copy)]
pub struct ClientIp {
    pub trusted_proxy_hops: usize,
}

impl ClientIp {
    pub fn resolve<T>(&self, req: &Request<T>) -> Option<IpAddr> {
        let forwarded = (self.trusted_proxy_hops > 0)
            .then(|| {
                let all: Vec<IpAddr> = req
                    .headers()
                    .get_all("x-forwarded-for")
                    .iter()
                    .filter_map(|v| v.to_str().ok())
                    .flat_map(|v| v.split(','))
                    .filter_map(|s| s.trim().parse().ok())
                    .collect();
                all.len()
                    .checked_sub(self.trusted_proxy_hops)
                    .and_then(|i| all.get(i).copied())
            })
            .flatten();
        let peer = || {
            req.extensions()
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .map(|c| c.0.ip())
        };
        forwarded.or_else(peer).map(normalize_ip)
    }
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let s = v6.segments();
                IpAddr::V6(std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
            }
        },
        v4 => v4,
    }
}

impl KeyExtractor for ClientIp {
    type Key = IpAddr;
    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        self.resolve(req).ok_or(GovernorError::UnableToExtractKey)
    }
}

fn rate_limit(
    limit: RateLimit,
    hops: usize,
) -> GovernorLayer<ClientIp, NoOpMiddleware, axum::body::Body> {
    let conf = GovernorConfigBuilder::default()
        .period(limit.refill)
        .burst_size(limit.burst)
        .key_extractor(ClientIp {
            trusted_proxy_hops: hops,
        })
        .finish()
        .expect("rate limit values are non-zero");
    let conf = Arc::new(conf);
    // Forget idle clients now and then so the table cannot grow without bound.
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        let limiter = conf.limiter().clone();
        rt.spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tick.tick().await;
                limiter.retain_recent();
            }
        });
    }
    GovernorLayer::new(conf)
}

async fn health(State(st): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&st.pool)
        .await
        .is_ok();
    let body = json!({
        "status": if db_ok { "ok" } else { "degraded" },
        "db": if db_ok { "ok" } else { "unreachable" },
        "version": env!("CARGO_PKG_VERSION"),
        "replay_engine": st.replayer.engine_version(),
    });
    let code = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(body))
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" })))
}

pub fn router(state: AppState, cfg: &HttpConfig) -> Router {
    let hops = cfg.trusted_proxy_hops;

    let auth_routes = Router::new()
        .route(
            "/v1/auth/register/start",
            post(auth::passkey::register_start),
        )
        .route(
            "/v1/auth/register/finish",
            post(auth::passkey::register_finish),
        )
        .route("/v1/auth/login/start", post(auth::passkey::login_start))
        .route("/v1/auth/login/finish", post(auth::passkey::login_finish))
        .route("/v1/auth/refresh", post(auth::refresh))
        .route("/v1/account/passkeys/start", post(auth::passkey::add_start))
        .route(
            "/v1/account/passkeys/finish",
            post(auth::passkey::add_finish),
        )
        .layer(rate_limit(cfg.auth, hops));

    let explain_routes = Router::new()
        .route("/v1/explain", post(explain::explain))
        .layer(rate_limit(cfg.explain, hops));

    let app_routes = Router::new()
        .route("/health", get(health))
        .route("/v1/packs/latest", get(packs::latest))
        .route("/v1/packs/{hash}", get(packs::by_hash))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/auth/logout-all", post(auth::logout_all))
        .route(
            "/v1/account",
            get(auth::account_info).delete(auth::delete_account),
        )
        .route("/v1/sessions", get(sync::list_sessions))
        .route(
            "/v1/sessions/{id}",
            put(sync::put_session).delete(sync::delete_session),
        )
        .route("/v1/contacts", get(sync::list_contacts))
        .route(
            "/v1/contacts/{id}",
            put(sync::put_contact).delete(sync::delete_contact),
        );

    let origins: Vec<HeaderValue> = cfg
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::IF_NONE_MATCH,
        ])
        .expose_headers([header::ETAG])
        .max_age(Duration::from_secs(3600));

    let trace = TraceLayer::new_for_http()
        .make_span_with(|req: &Request<axum::body::Body>| {
            // Route template ("/v1/sessions/{id}"), never the concrete path.
            let route = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned());
            tracing::info_span!("http", method = %req.method(), route = route.as_deref().unwrap_or("<unmatched>"))
        })
        .on_request(())
        .on_response(|res: &axum::http::Response<axum::body::Body>, latency: Duration, _span: &tracing::Span| {
            tracing::info!(status = res.status().as_u16(), latency_ms = latency.as_millis() as u64, "response");
        })
        .on_body_chunk(())
        .on_eos(());

    let set = |name: &'static str, value: &'static str| {
        SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        )
    };

    auth_routes
        .merge(explain_routes)
        .merge(app_routes)
        .fallback(not_found)
        .with_state(state)
        .layer(rate_limit(cfg.general, hops))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(MAX_BODY_BYTES))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(15),
        ))
        .layer(set("cache-control", "no-store"))
        .layer(set("x-content-type-options", "nosniff"))
        .layer(set("x-frame-options", "DENY"))
        .layer(set("referrer-policy", "no-referrer"))
        .layer(set(
            "content-security-policy",
            "default-src 'none'; frame-ancestors 'none'",
        ))
        .layer(set(
            "strict-transport-security",
            "max-age=63072000; includeSubDomains",
        ))
        .layer(set("cross-origin-opener-policy", "same-origin"))
        .layer(set(
            "permissions-policy",
            "geolocation=(), camera=(), microphone=()",
        ))
        .layer(cors)
        .layer(trace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    fn req(xff: &[&str], peer: &str) -> Request<()> {
        let mut b = Request::builder();
        for v in xff {
            b = b.header("x-forwarded-for", *v);
        }
        let mut r = b.body(()).unwrap();
        r.extensions_mut().insert(axum::extract::ConnectInfo(
            peer.parse::<SocketAddr>().unwrap(),
        ));
        r
    }

    #[test]
    fn ignores_forwarded_for_unless_trusted() {
        let r = req(&["6.6.6.6"], "10.0.0.1:5000");
        assert_eq!(
            ClientIp {
                trusted_proxy_hops: 0
            }
            .resolve(&r),
            Some("10.0.0.1".parse().unwrap())
        );
    }

    #[test]
    fn takes_rightmost_untrusted_hop() {
        // Client forged 6.6.6.6; the one trusted proxy appended the real 1.2.3.4.
        let r = req(&["6.6.6.6, 1.2.3.4"], "10.0.0.1:5000");
        assert_eq!(
            ClientIp {
                trusted_proxy_hops: 1
            }
            .resolve(&r),
            Some("1.2.3.4".parse().unwrap())
        );
        let r = req(&["6.6.6.6", "1.2.3.4, 10.9.9.9"], "10.0.0.1:5000");
        assert_eq!(
            ClientIp {
                trusted_proxy_hops: 2
            }
            .resolve(&r),
            Some("1.2.3.4".parse().unwrap())
        );
    }

    #[test]
    fn ipv6_grouped_by_64() {
        let a = normalize_ip("2001:db8:1:2:aaaa::1".parse().unwrap());
        let b = normalize_ip("2001:db8:1:2:bbbb::9".parse().unwrap());
        assert_eq!(a, b);
        assert_eq!(
            normalize_ip("::ffff:1.2.3.4".parse().unwrap()),
            "1.2.3.4".parse::<IpAddr>().unwrap()
        );
    }
}
