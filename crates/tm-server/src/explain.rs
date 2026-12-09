//! `POST /v1/explain`: a plain-language answer to the person's question about
//! the step they are on.
//!
//! The model never decides anything. The server:
//! 1. replays the uploaded session with the engine to get the authoritative
//!    View (a View sent by the client is never read),
//! 2. builds the prompt from that View, the pack's own step text and the
//!    question (`tm_guard::prompt`),
//! 3. asks the model (Anthropic Messages API, behind [`ModelClient`]),
//! 4. runs the answer through `tm_guard::check` against the same View.
//!
//! The client gets `{accepted: true, answer}` or `{accepted: false}` and
//! nothing else: rejected text is never returned, stored or logged. Logs carry
//! only the prompt version, the outcome and reason codes.
//!
//! Without `ANTHROPIC_API_KEY` the route answers 503 `explain_unavailable`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::AppState;
use crate::auth::AuthAccount;
use crate::error::{ApiError, ApiResult};
use crate::packs::is_hex64;
use crate::replay::ReplayError;

/// Model id for online explanations.
pub const MODEL: &str = "claude-sonnet-5-5";
/// Messages API version header.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Beta header for server-side `fallbacks: "default"`: a request the model's
/// safety classifiers decline is re-run on Anthropic's recommended fallback
/// model instead of coming back as a refusal. The answer still goes through
/// tm-guard whichever model wrote it.
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
/// Output budget. The reply itself is a few hundred tokens; the rest is
/// headroom for the model's own reasoning.
pub const MAX_TOKENS: u32 = 4000;
/// How long to wait for the model. Shorter than the router's 15-second
/// request timeout so the client gets a clean 502 rather than a 408.
pub const MODEL_TIMEOUT: Duration = Duration::from_secs(12);
/// Largest model response body read.
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
/// Most events accepted in a session sent for explanation.
pub const MAX_EVENTS: usize = 2000;

/// What the server sends the model: one system prompt, one user message and
/// the JSON schema the reply must follow.
#[derive(Debug, Clone)]
pub struct ModelRequest {
    pub system: &'static str,
    pub user: String,
    pub schema: Value,
}

/// Why the model gave no usable text. Codes only; never model or user text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    /// Could not reach the API, or it timed out.
    Transport,
    /// The API answered with a non-2xx status.
    Status(u16),
    /// The API answered 2xx with a body we could not read.
    BadResponse,
    /// `stop_reason: "refusal"` (after any server-side fallback).
    Refused,
    /// `stop_reason: "max_tokens"`: the JSON would be cut off.
    Truncated,
}

impl ModelError {
    pub fn code(self) -> &'static str {
        match self {
            ModelError::Transport => "model_transport",
            ModelError::Status(_) => "model_status",
            ModelError::BadResponse => "model_bad_response",
            ModelError::Refused => "model_refusal",
            ModelError::Truncated => "model_max_tokens",
        }
    }
}

pub type ModelFuture<'a> = Pin<Box<dyn Future<Output = Result<String, ModelError>> + Send + 'a>>;

/// The model call, behind a trait so tests never reach a real API.
pub trait ModelClient: Send + Sync + 'static {
    /// Model id, for logs.
    fn model(&self) -> &str;
    /// Returns the model's reply text (expected to be the JSON object).
    fn complete<'a>(&'a self, req: &'a ModelRequest) -> ModelFuture<'a>;
}

/// Anthropic Messages API client (raw HTTP; there is no official Rust SDK).
pub struct AnthropicClient {
    http: reqwest::Client,
    url: String,
    key: Zeroizing<String>,
}

impl std::fmt::Debug for AnthropicClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnthropicClient")
            .field("url", &self.url)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl AnthropicClient {
    /// Client for the real API (HTTPS only, system proxy settings honoured).
    pub fn new(api_key: Zeroizing<String>) -> Result<Self, String> {
        let http = Self::builder()
            .https_only(true)
            .build()
            .map_err(|e| format!("cannot build HTTP client: {e}"))?;
        Ok(AnthropicClient {
            http,
            url: format!("{DEFAULT_BASE_URL}/v1/messages"),
            key: api_key,
        })
    }

    /// Client for a local stand-in server (tests). Plain HTTP, no proxy.
    pub fn with_base_url(api_key: Zeroizing<String>, base_url: &str) -> Result<Self, String> {
        let http = Self::builder()
            .no_proxy()
            .build()
            .map_err(|e| format!("cannot build HTTP client: {e}"))?;
        Ok(AnthropicClient {
            http,
            url: format!("{}/v1/messages", base_url.trim_end_matches('/')),
            key: api_key,
        })
    }

    fn builder() -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .timeout(MODEL_TIMEOUT)
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("tm-server/", env!("CARGO_PKG_VERSION")))
    }

    /// The JSON body sent to `/v1/messages`.
    pub fn request_body(req: &ModelRequest) -> Value {
        json!({
            "model": MODEL,
            "max_tokens": MAX_TOKENS,
            "system": req.system,
            "messages": [{ "role": "user", "content": req.user }],
            "output_config": {
                "effort": "low",
                "format": { "type": "json_schema", "schema": req.schema },
            },
            "fallbacks": "default",
        })
    }

    async fn send(&self, req: &ModelRequest) -> Result<String, ModelError> {
        let body =
            serde_json::to_vec(&Self::request_body(req)).map_err(|_| ModelError::Transport)?;
        let mut resp = self
            .http
            .post(&self.url)
            .header("x-api-key", self.key.as_str())
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("anthropic-beta", FALLBACK_BETA)
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| ModelError::Transport)?;
        let status = resp.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| ModelError::Transport)? {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(ModelError::BadResponse);
            }
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            return Err(ModelError::Status(status.as_u16()));
        }
        parse_response(&bytes)
    }
}

impl ModelClient for AnthropicClient {
    fn model(&self) -> &str {
        MODEL
    }
    fn complete<'a>(&'a self, req: &'a ModelRequest) -> ModelFuture<'a> {
        Box::pin(self.send(req))
    }
}

/// Reads the reply text out of a Messages API response body. Checks
/// `stop_reason` before touching `content`. When the server fell back to
/// another model, only the text after the last `fallback` block counts.
pub fn parse_response(body: &[u8]) -> Result<String, ModelError> {
    let v: Value = serde_json::from_slice(body).map_err(|_| ModelError::BadResponse)?;
    match v.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => return Err(ModelError::Refused),
        Some("max_tokens") => return Err(ModelError::Truncated),
        _ => {}
    }
    let blocks = v
        .get("content")
        .and_then(Value::as_array)
        .ok_or(ModelError::BadResponse)?;
    let start = blocks
        .iter()
        .rposition(|b| b.get("type").and_then(Value::as_str) == Some("fallback"))
        .map_or(0, |i| i + 1);
    let text: String = blocks
        .iter()
        .skip(start)
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    if text.trim().is_empty() {
        return Err(ModelError::BadResponse);
    }
    Ok(text)
}

// ---------------------------------------------------------------------------
// Route

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplainRequest {
    /// The engine Session: `{ pack_hash, engine_version, events: [...] }`.
    pub session: Value,
    /// The person's question, as typed.
    pub question: String,
}

fn validate(body: &ExplainRequest) -> ApiResult<String> {
    if tm_guard::prompt::clean_question(&body.question).is_none() {
        return Err(ApiError::BadRequest("question must be 1 to 500 characters"));
    }
    let s = body
        .session
        .as_object()
        .ok_or(ApiError::BadRequest("session must be an object"))?;
    match s.get("events").and_then(Value::as_array) {
        Some(ev) if ev.len() <= MAX_EVENTS => {}
        Some(_) => return Err(ApiError::BadRequest("session has too many events")),
        None => return Err(ApiError::BadRequest("session.events must be an array")),
    }
    s.get("pack_hash")
        .and_then(Value::as_str)
        .filter(|h| is_hex64(h))
        .map(str::to_owned)
        .ok_or(ApiError::BadRequest(
            "session.pack_hash must be 64 lowercase hex",
        ))
}

/// `POST /v1/explain`
pub async fn explain(
    State(st): State<AppState>,
    _who: AuthAccount,
    Json(body): Json<ExplainRequest>,
) -> ApiResult<Json<Value>> {
    let Some(model) = st.explainer.clone() else {
        return Err(ApiError::Unavailable("explain_unavailable"));
    };
    let pack_hash = validate(&body)?;
    let pack_doc = st
        .packs
        .get(&pack_hash)
        .await
        .map_err(|_| ApiError::BadRequest("session.pack_hash is not a pack this server has"))?;

    // Authoritative View: replay on the server, off the async workers.
    let replayer = st.replayer.clone();
    let session = body.session;
    let replayed =
        tokio::task::spawn_blocking(move || replayer.replay_typed(&pack_doc.json, &session))
            .await
            .map_err(|_| ApiError::Internal("replay task failed"))?;
    let (pack, view) = match replayed {
        Ok(pv) => pv,
        Err(ReplayError::Unavailable) => return Err(ApiError::Unavailable("explain_unavailable")),
        // The engine's message is dropped: it may quote answers.
        Err(ReplayError::Engine(_)) => {
            return Err(ApiError::BadRequest("session does not replay on this pack"));
        }
    };

    let question = tm_guard::prompt::clean_question(&body.question).unwrap_or_default();
    let req = ModelRequest {
        system: tm_guard::prompt::SYSTEM_PROMPT,
        user: tm_guard::prompt::user_message(&pack, &view, question),
        schema: tm_guard::prompt::answer_schema(),
    };
    let prompt = tm_guard::prompt::prompt_version();

    let raw = match tokio::time::timeout(MODEL_TIMEOUT, model.complete(&req)).await {
        Ok(Ok(raw)) => raw,
        Ok(Err(e @ (ModelError::Refused | ModelError::Truncated))) => {
            // No usable answer, but nothing failed: the app shows its own step.
            tracing::info!(
                prompt,
                model = model.model(),
                accepted = false,
                reasons = e.code(),
                "explain"
            );
            return Ok(Json(json!({ "accepted": false })));
        }
        Ok(Err(e)) => {
            let status = match e {
                ModelError::Status(s) => s,
                _ => 0,
            };
            tracing::warn!(
                prompt,
                model = model.model(),
                error = e.code(),
                status,
                "explain failed"
            );
            return Err(ApiError::Upstream("explain_failed"));
        }
        Err(_) => {
            tracing::warn!(
                prompt,
                model = model.model(),
                error = "model_timeout",
                "explain failed"
            );
            return Err(ApiError::Upstream("explain_failed"));
        }
    };

    let verdict = tm_guard::check(
        &raw,
        &tm_guard::GuardContext {
            pack: &pack,
            view: &view,
        },
    );
    let codes = verdict.codes().join(",");
    tracing::info!(
        prompt,
        model = model.model(),
        accepted = verdict.is_accept(),
        reasons = codes.as_str(),
        "explain"
    );
    Ok(Json(match verdict {
        tm_guard::Verdict::Accept(answer) => json!({ "accepted": true, "answer": answer }),
        tm_guard::Verdict::Reject(_) => json!({ "accepted": false }),
    }))
}

/// Build the explainer from config: `None` when no key is set.
pub fn from_key(key: Option<&Zeroizing<String>>) -> Result<Option<Arc<dyn ModelClient>>, String> {
    match key {
        None => Ok(None),
        Some(k) => Ok(Some(Arc::new(AnthropicClient::new(k.clone())?))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> ModelRequest {
        ModelRequest {
            system: tm_guard::prompt::SYSTEM_PROMPT,
            user: "Context ... question".into(),
            schema: tm_guard::prompt::answer_schema(),
        }
    }

    #[test]
    fn request_body_has_the_contract_fields() {
        let b = AnthropicClient::request_body(&req());
        assert_eq!(b["model"], MODEL);
        assert_eq!(b["max_tokens"], MAX_TOKENS);
        assert_eq!(b["system"], tm_guard::prompt::SYSTEM_PROMPT);
        assert_eq!(b["messages"][0]["role"], "user");
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(
            b["output_config"]["format"]["schema"],
            tm_guard::prompt::answer_schema()
        );
        assert_eq!(b["fallbacks"], "default");
        // Rejected on this model, and sampling knobs are not ours to set.
        for absent in ["thinking", "temperature", "top_p", "top_k"] {
            assert!(b.get(absent).is_none(), "{absent} must not be sent");
        }
        // No assistant prefill.
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn parses_text_and_skips_other_blocks() {
        let body = json!({
            "stop_reason": "end_turn",
            "content": [
                {"type": "thinking", "thinking": "..."},
                {"type": "text", "text": "{\"explanation\":"},
                {"type": "text", "text": "\"x\",\"refs\":[],\"suggested_facts\":[]}"}
            ]
        });
        let text = parse_response(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(
            text,
            r#"{"explanation":"x","refs":[],"suggested_facts":[]}"#
        );
    }

    #[test]
    fn after_a_fallback_only_the_fallback_models_text_counts() {
        let body = json!({
            "stop_reason": "end_turn",
            "content": [
                {"type": "text", "text": "partial from first model"},
                {"type": "fallback", "model": "other"},
                {"type": "text", "text": "{}"}
            ]
        });
        assert_eq!(
            parse_response(&serde_json::to_vec(&body).unwrap()).unwrap(),
            "{}"
        );
    }

    #[test]
    fn refusal_and_max_tokens_are_checked_before_content() {
        let refusal =
            json!({"stop_reason": "refusal", "content": [{"type": "text", "text": "{}"}]});
        assert_eq!(
            parse_response(&serde_json::to_vec(&refusal).unwrap()),
            Err(ModelError::Refused)
        );
        let cut =
            json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": "{\"expl"}]});
        assert_eq!(
            parse_response(&serde_json::to_vec(&cut).unwrap()),
            Err(ModelError::Truncated)
        );
        assert_eq!(
            parse_response(br#"{"stop_reason":"end_turn","content":[]}"#),
            Err(ModelError::BadResponse)
        );
        assert_eq!(parse_response(b"not json"), Err(ModelError::BadResponse));
    }

    #[test]
    fn debug_hides_the_key() {
        let c = AnthropicClient::new(Zeroizing::new("sk-test-not-real".into())).unwrap();
        let s = format!("{c:?}");
        assert!(!s.contains("sk-test-not-real"));
        assert!(s.contains("<redacted>"));
    }

    /// A local stand-in for the Messages API: records what it received and
    /// answers with a fixed body. No request leaves the machine.
    async fn stand_in(
        status: u16,
        reply: Value,
    ) -> (
        String,
        Arc<std::sync::Mutex<Option<(axum::http::HeaderMap, Value)>>>,
    ) {
        use axum::routing::post;
        let seen = Arc::new(std::sync::Mutex::new(None));
        let seen2 = seen.clone();
        let app = axum::Router::new().route(
            "/v1/messages",
            post(
                move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                    let seen = seen2.clone();
                    let reply = reply.clone();
                    async move {
                        *seen.lock().unwrap() = Some((headers, body));
                        (
                            axum::http::StatusCode::from_u16(status).unwrap(),
                            Json(reply),
                        )
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}"), seen)
    }

    #[tokio::test]
    async fn client_sends_headers_and_reads_the_reply() {
        let (base, seen) = stand_in(
            200,
            json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "{\"ok\":1}"}]}),
        )
        .await;
        let c = AnthropicClient::with_base_url(Zeroizing::new("sk-test-not-real".into()), &base)
            .unwrap();
        assert_eq!(c.complete(&req()).await.unwrap(), "{\"ok\":1}");
        let (headers, body) = seen.lock().unwrap().clone().unwrap();
        assert_eq!(headers["x-api-key"], "sk-test-not-real");
        assert_eq!(headers["anthropic-version"], ANTHROPIC_VERSION);
        assert_eq!(headers["anthropic-beta"], FALLBACK_BETA);
        assert_eq!(body, AnthropicClient::request_body(&req()));
    }

    #[tokio::test]
    async fn client_maps_error_statuses_and_dead_hosts() {
        let (base, _) = stand_in(529, json!({"type": "error"})).await;
        let c = AnthropicClient::with_base_url(Zeroizing::new("k".into()), &base).unwrap();
        assert_eq!(c.complete(&req()).await, Err(ModelError::Status(529)));

        // Nothing listens on a port we just released.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead = format!("http://{}", l.local_addr().unwrap());
        drop(l);
        let c = AnthropicClient::with_base_url(Zeroizing::new("k".into()), &dead).unwrap();
        assert_eq!(c.complete(&req()).await, Err(ModelError::Transport));
    }
}
