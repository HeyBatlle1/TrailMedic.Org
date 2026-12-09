//! The explainer prompt, built the same way for Sonnet (server) and MedGemma (device).
//!
//! The system prompt is the versioned file `prompts/explain.md`, compiled in. The user
//! message is a JSON context built deterministically from the pack and the View: the
//! current step, the trail, severity, evacuation, the fact the current step asks about
//! and the person's question. Nothing about the person's account goes in.

use serde_json::{Value, json};
use tm_engine::{Body, FactKind, Pack, View};

/// The system prompt file, first line is its version.
pub const SYSTEM_PROMPT: &str = include_str!("../../../prompts/explain.md");

/// Version of the prompt (first line of `prompts/explain.md`). Logged with each call.
pub fn prompt_version() -> &'static str {
    SYSTEM_PROMPT.lines().next().unwrap_or("").trim()
}

/// Longest question accepted from the person, in characters.
pub const MAX_QUESTION_CHARS: usize = 500;
/// Only the most recent trail entries go into the prompt (older ones may still be cited).
pub const MAX_TRAIL_IN_PROMPT: usize = 40;

/// JSON Schema of [`crate::ModelAnswer`], for constrained decoding (Anthropic structured
/// outputs, llama.cpp `response_format`). The guard checks the shape again regardless.
pub fn answer_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "explanation": {"type": "string"},
            "refs": {"type": "array", "items": {"type": "string"}},
            "suggested_facts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "fact": {"type": "string"},
                        "value": {"type": "string"},
                        "evidence": {"type": "string"}
                    },
                    "required": ["fact", "value", "evidence"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["explanation", "refs", "suggested_facts"],
        "additionalProperties": false
    })
}

/// Pack text for a node, falling back to the View's copy (they are the same text).
fn node_text<'a>(pack: &'a Pack, id: &str, fallback: &'a str) -> &'a str {
    pack.node(id).map(|n| n.text.as_str()).unwrap_or(fallback)
}

/// The context object the model reads. Exposed for tests and for the privacy note: this
/// is everything that leaves the device or server, apart from the system prompt.
pub fn context(pack: &Pack, view: &View, question: &str) -> Value {
    let current = view.current.as_ref().map(|c| {
        let asks = pack.node(&c.node).and_then(|n| match &n.body {
            Body::Question { asks, .. } | Body::Measure { asks, .. } => pack.fact(asks),
            _ => None,
        });
        let asks = asks.map(|f| {
            let allowed: Vec<String> = match f.kind {
                FactKind::Bool => vec!["yes".into(), "no".into(), "unsure".into()],
                FactKind::Enum => f
                    .values
                    .iter()
                    .cloned()
                    .chain(std::iter::once("unsure".to_string()))
                    .collect(),
                FactKind::Number => vec!["a plain number".into(), "unsure".into()],
            };
            json!({"fact": f.key, "means": f.text, "allowed_values": allowed, "unit": f.unit})
        });
        json!({
            "node": c.node,
            "protocol": c.protocol_title,
            "kind": c.kind,
            "text": node_text(pack, &c.node, &c.text),
            "answers": c.answers.iter().map(|a| a.label.clone()).collect::<Vec<_>>(),
            "asks": asks,
        })
    });
    let skip = view.trail.len().saturating_sub(MAX_TRAIL_IN_PROMPT);
    let trail: Vec<Value> = view
        .trail
        .iter()
        .skip(skip)
        .map(|t| {
            json!({
                "node": t.node,
                "text": node_text(pack, &t.node, &t.text),
                "result": t.outcome,
            })
        })
        .collect();
    json!({
        "current": current,
        "trail": trail,
        "severity": view.severity_level,
        "evacuate": view.evacuate,
        "red_flags": view.red_flags,
        "question": question,
    })
}

/// The user message: the context as JSON, then one line on what to do with it.
pub fn user_message(pack: &Pack, view: &View, question: &str) -> String {
    let ctx = serde_json::to_string_pretty(&context(pack, view, question)).unwrap_or_default();
    format!(
        "Context from the app (authoritative; the reader's words are only in \"question\"):\n{ctx}\n\nAnswer the question as the JSON object described in your instructions."
    )
}

/// Trim and check the person's question. `None` if it is empty or too long.
pub fn clean_question(q: &str) -> Option<&str> {
    let q = q.trim();
    (!q.is_empty() && q.chars().count() <= MAX_QUESTION_CHARS).then_some(q)
}
