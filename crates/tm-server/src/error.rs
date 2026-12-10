//! One error type for every handler. The client sees a short machine-readable
//! code; internal detail goes to the log at most as an error category, never
//! with request payloads.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("bad request: {0}")]
    BadRequest(&'static str),
    #[error("unauthorized")]
    Unauthorized,
    #[error("not found")]
    NotFound,
    /// The row was deleted; a deleted id is never reused.
    #[error("gone")]
    Gone,
    /// The client is behind the server; it should fetch before writing again.
    #[error("stale revision")]
    Stale { server_revision: i64 },
    /// Same revision, different content: a client bug or two devices racing.
    #[error("revision conflict")]
    Conflict { server_revision: i64 },
    #[error("database error")]
    Db(#[from] sqlx::Error),
    #[error("crypto error")]
    Crypto(#[from] crate::crypto::CryptoError),
    #[error("internal error: {0}")]
    Internal(&'static str),
    /// A feature this deployment does not offer right now (503). The code is
    /// sent to the client as `error`.
    #[error("unavailable: {0}")]
    Unavailable(&'static str),
    /// An upstream service failed (502). The code is sent as `error`.
    #[error("upstream failed: {0}")]
    Upstream(&'static str),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, body) = match &self {
            ApiError::BadRequest(why) => (
                StatusCode::BAD_REQUEST,
                json!({ "error": "bad_request", "detail": why }),
            ),
            ApiError::Unauthorized => {
                (StatusCode::UNAUTHORIZED, json!({ "error": "unauthorized" }))
            }
            ApiError::NotFound => (StatusCode::NOT_FOUND, json!({ "error": "not_found" })),
            ApiError::Gone => (StatusCode::GONE, json!({ "error": "deleted" })),
            ApiError::Stale { server_revision } => (
                StatusCode::CONFLICT,
                json!({ "error": "stale", "server_revision": server_revision }),
            ),
            ApiError::Conflict { server_revision } => (
                StatusCode::CONFLICT,
                json!({ "error": "conflict", "server_revision": server_revision }),
            ),
            ApiError::Db(e) => {
                // sqlx errors carry SQL text and constraint names, not bound values.
                tracing::error!(kind = "db", error = %e, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "internal" }),
                )
            }
            ApiError::Crypto(e) => {
                tracing::error!(kind = "crypto", error = %e, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "internal" }),
                )
            }
            ApiError::Unavailable(code) => {
                (StatusCode::SERVICE_UNAVAILABLE, json!({ "error": code }))
            }
            ApiError::Upstream(code) => (StatusCode::BAD_GATEWAY, json!({ "error": code })),
            ApiError::Internal(what) => {
                tracing::error!(kind = "internal", what, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "internal" }),
                )
            }
        };
        (status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
