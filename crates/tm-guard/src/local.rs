//! The offline explainer: MedGemma behind a llama.cpp server on the field device.
//!
//! [`LocalExplainer`] builds the same prompt as the server's Sonnet path, posts it to a
//! llama.cpp server's OpenAI-compatible `/v1/chat/completions`, and runs the reply through
//! the same [`crate::check`]. Everything except the network call is pure; the call goes
//! through a [`ChatTransport`] the host supplies:
//!
//! - native (Pi, Linux): [`UreqTransport`], with the `http` feature;
//! - the PWA: a `fetch` wrapper on the JS side, then [`LocalExplainer::finish`] in WASM;
//! - tests: any closure-backed mock.
//!
//! See the crate README for running MedGemma on a Raspberry Pi 5.

use serde_json::{Value, json};
use tm_engine::{Pack, View};

use crate::{GuardContext, Verdict, check, prompt};

/// Why no verdict was reached. None of these carry model text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplainError {
    /// The question was empty or longer than [`prompt::MAX_QUESTION_CHARS`].
    BadQuestion,
    /// The model server could not be reached, timed out or answered an error status.
    Transport(String),
    /// The server answered, but not in the Chat Completions shape.
    BadResponse,
}

/// Posts a JSON body and returns the response body. Implementations must not follow
/// redirects to other hosts and must not log the body.
pub trait ChatTransport {
    fn post_json(&self, url: &str, body: &str) -> Result<String, ExplainError>;
}

impl<F> ChatTransport for F
where
    F: Fn(&str, &str) -> Result<String, ExplainError>,
{
    fn post_json(&self, url: &str, body: &str) -> Result<String, ExplainError> {
        self(url, body)
    }
}

/// Settings for the llama.cpp server.
#[derive(Debug, Clone)]
pub struct LocalConfig {
    /// e.g. `http://127.0.0.1:8080` (no trailing slash needed).
    pub base_url: String,
    /// Sent as `model`; llama.cpp serves whatever it loaded, but logs this name.
    pub model: String,
    /// Output cap. The answer is at most ~1.2k characters of explanation plus a little JSON.
    pub max_tokens: u32,
}

impl Default for LocalConfig {
    fn default() -> Self {
        LocalConfig {
            base_url: "http://127.0.0.1:8080".into(),
            model: "medgemma-4b-it".into(),
            max_tokens: 600,
        }
    }
}

pub struct LocalExplainer<T> {
    pub config: LocalConfig,
    pub transport: T,
}

impl<T: ChatTransport> LocalExplainer<T> {
    pub fn new(config: LocalConfig, transport: T) -> Self {
        LocalExplainer { config, transport }
    }

    /// The endpoint the request goes to.
    pub fn url(&self) -> String {
        format!(
            "{}/v1/chat/completions",
            self.config.base_url.trim_end_matches('/')
        )
    }

    /// The Chat Completions request body. Pure: same inputs, same bytes.
    pub fn request_body(
        &self,
        pack: &Pack,
        view: &View,
        question: &str,
    ) -> Result<String, ExplainError> {
        let q = prompt::clean_question(question).ok_or(ExplainError::BadQuestion)?;
        let body = json!({
            "model": self.config.model,
            "messages": [
                {"role": "system", "content": prompt::SYSTEM_PROMPT},
                {"role": "user", "content": prompt::user_message(pack, view, q)},
            ],
            "max_tokens": self.config.max_tokens,
            "temperature": 0,
            "seed": 0,
            "stream": false,
            // llama.cpp turns the schema into a grammar, so the model can only emit the
            // answer shape. The guard still checks everything.
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": "explanation", "strict": true, "schema": prompt::answer_schema()},
            },
        });
        serde_json::to_string(&body).map_err(|_| ExplainError::BadResponse)
    }

    /// Ask the local model and check its answer.
    pub fn explain(
        &self,
        pack: &Pack,
        view: &View,
        question: &str,
    ) -> Result<Verdict, ExplainError> {
        let body = self.request_body(pack, view, question)?;
        let raw = self.transport.post_json(&self.url(), &body)?;
        Self::finish(&raw, pack, view)
    }

    /// Take a Chat Completions response body and run the guard over the model's text.
    /// Hosts that make the HTTP call themselves (the PWA) call this directly.
    pub fn finish(response_body: &str, pack: &Pack, view: &View) -> Result<Verdict, ExplainError> {
        let v: Value =
            serde_json::from_str(response_body).map_err(|_| ExplainError::BadResponse)?;
        let content = v
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .ok_or(ExplainError::BadResponse)?;
        Ok(check(content, &GuardContext { pack, view }))
    }
}

/// Blocking HTTP transport for a llama.cpp server on the same device or local network.
/// Never uses a proxy (a proxy would send the person's question off the device), never
/// follows redirects, and gives up after `timeout`.
#[cfg(feature = "http")]
pub struct UreqTransport {
    agent: ureq::Agent,
}

#[cfg(feature = "http")]
impl UreqTransport {
    /// A Pi 5 running a 4B model at Q4 reads a ~1.5k-token prompt and writes ~300
    /// tokens in roughly a minute; 180 s leaves room for a cold start.
    pub const DEFAULT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

    pub fn new(timeout: std::time::Duration) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(timeout))
            .build()
            .into();
        UreqTransport { agent }
    }
}

#[cfg(feature = "http")]
impl Default for UreqTransport {
    fn default() -> Self {
        Self::new(Self::DEFAULT_TIMEOUT)
    }
}

#[cfg(feature = "http")]
impl ChatTransport for UreqTransport {
    fn post_json(&self, url: &str, body: &str) -> Result<String, ExplainError> {
        let mut resp = self
            .agent
            .post(url)
            .header("content-type", "application/json")
            .send(body)
            .map_err(|e| ExplainError::Transport(transport_kind(&e).into()))?;
        resp.body_mut()
            .with_config()
            .limit(256 * 1024)
            .read_to_string()
            .map_err(|_| ExplainError::BadResponse)
    }
}

/// A short category for a transport error (never the URL or body).
#[cfg(feature = "http")]
fn transport_kind(e: &ureq::Error) -> &'static str {
    match e {
        ureq::Error::StatusCode(_) => "status",
        ureq::Error::Timeout(_) => "timeout",
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed => "connect",
        _ => "other",
    }
}
