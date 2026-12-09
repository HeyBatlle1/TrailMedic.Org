//! Optional accounts: passkeys in, short-lived access tokens out.
//!
//! - `passkey`: the WebAuthn register / sign-in ceremonies.
//! - `token`: the access-token format.
//! - this module: the per-device auth session (refresh-token rotation,
//!   sign-out), the `AuthAccount` extractor every private route uses, and
//!   account info / deletion.

pub mod passkey;
pub mod token;

use axum::Json;
use axum::extract::{FromRequestParts, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::crypto::{DataKey, Keys, random_bytes, sha256};
use crate::error::{ApiError, ApiResult};

/// How long a refresh token stays valid without use. Each use slides it.
pub const REFRESH_IDLE_DAYS: i32 = 30;

/// A request that carried a valid, unrevoked access token.
#[derive(Debug, Clone, Copy)]
pub struct AuthAccount {
    pub account_id: Uuid,
    pub auth_session: Uuid,
}

impl FromRequestParts<AppState> for AuthAccount {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .ok_or(ApiError::Unauthorized)?;
        let raw = header.to_str().map_err(|_| ApiError::Unauthorized)?;
        let tok = raw.strip_prefix("Bearer ").ok_or(ApiError::Unauthorized)?;
        let claims = token::verify(st.keys.token_key(), tok.trim(), token::now_unix())
            .ok_or(ApiError::Unauthorized)?;
        // Revocation check: sign-out takes effect immediately, not in 15 minutes.
        let live: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM auth_sessions WHERE id = $1 AND account_id = $2 AND revoked_at IS NULL AND expires_at > now()",
        )
        .bind(claims.sid)
        .bind(claims.sub)
        .fetch_optional(&st.pool)
        .await?;
        live.ok_or(ApiError::Unauthorized)?;
        Ok(AuthAccount {
            account_id: claims.sub,
            auth_session: claims.sid,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TokenResponse {
    pub account_id: Uuid,
    pub access_token: String,
    pub access_expires_in: i64,
    pub refresh_token: String,
    pub refresh_expires_in: i64,
}

fn new_refresh_token() -> ApiResult<(String, [u8; 32])> {
    let mut raw = [0u8; 32];
    random_bytes(&mut raw)?;
    let tok = B64.encode(raw);
    let hash = sha256(tok.as_bytes());
    Ok((tok, hash))
}

/// Start a new signed-in device for `account` inside `tx`.
pub async fn start_auth_session(
    tx: &mut Transaction<'_, Postgres>,
    keys: &Keys,
    account: Uuid,
) -> ApiResult<TokenResponse> {
    let sid = Uuid::new_v4();
    let (refresh, refresh_hash) = new_refresh_token()?;
    sqlx::query(
        "INSERT INTO auth_sessions (id, account_id, refresh_hash, expires_at)
         VALUES ($1, $2, $3, now() + make_interval(days => $4))",
    )
    .bind(sid)
    .bind(account)
    .bind(&refresh_hash[..])
    .bind(REFRESH_IDLE_DAYS)
    .execute(&mut **tx)
    .await?;
    let (access, ttl) = token::issue(keys.token_key(), account, sid, token::now_unix());
    Ok(TokenResponse {
        account_id: account,
        access_token: access,
        access_expires_in: ttl,
        refresh_token: refresh,
        refresh_expires_in: i64::from(REFRESH_IDLE_DAYS) * 86_400,
    })
}

/// Create an account row with a fresh wrapped data key.
pub async fn create_account(
    tx: &mut Transaction<'_, Postgres>,
    keys: &Keys,
    account: Uuid,
) -> ApiResult<()> {
    let (_dk, wrapped) = keys.new_data_key(account)?;
    sqlx::query("INSERT INTO accounts (id, wrapped_dek) VALUES ($1, $2)")
        .bind(account)
        .bind(wrapped)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Load the account's data key and take a row lock on the account. Every
/// write transaction calls this first, which serializes one account's writes
/// so sync cursors are handed out in commit order.
pub async fn lock_data_key(
    tx: &mut Transaction<'_, Postgres>,
    keys: &Keys,
    account: Uuid,
) -> ApiResult<DataKey> {
    let wrapped: Vec<u8> =
        sqlx::query_scalar("SELECT wrapped_dek FROM accounts WHERE id = $1 FOR UPDATE")
            .bind(account)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(ApiError::Unauthorized)?;
    Ok(keys.unwrap_data_key(account, &wrapped)?)
}

/// Load the account's data key for reading.
pub async fn read_data_key(pool: &sqlx::PgPool, keys: &Keys, account: Uuid) -> ApiResult<DataKey> {
    let wrapped: Vec<u8> = sqlx::query_scalar("SELECT wrapped_dek FROM accounts WHERE id = $1")
        .bind(account)
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(keys.unwrap_data_key(account, &wrapped)?)
}

#[derive(Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

/// `POST /v1/auth/refresh`: trade a refresh token for a new access token and a
/// new refresh token. The old refresh token stops working. Presenting an old
/// one again means it was copied, so the whole device session is revoked.
pub async fn refresh(
    State(st): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> ApiResult<Json<TokenResponse>> {
    if req.refresh_token.len() > 128 {
        return Err(ApiError::Unauthorized);
    }
    let presented = sha256(req.refresh_token.as_bytes());
    let mut tx = st.pool.begin().await?;
    let row: Option<(Uuid, Uuid, bool, bool, bool)> = sqlx::query_as(
        "SELECT id, account_id, refresh_hash = $1, revoked_at IS NOT NULL, expires_at <= now()
         FROM auth_sessions WHERE refresh_hash = $1 OR previous_refresh_hash = $1 FOR UPDATE",
    )
    .bind(&presented[..])
    .fetch_optional(&mut *tx)
    .await?;
    let Some((sid, account, is_current, revoked, expired)) = row else {
        return Err(ApiError::Unauthorized);
    };
    if !is_current {
        sqlx::query(
            "UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'refresh_reuse'
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(sid)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::warn!(
            event = "refresh_token_reuse",
            "revoked an auth session after refresh-token reuse"
        );
        return Err(ApiError::Unauthorized);
    }
    if revoked || expired {
        return Err(ApiError::Unauthorized);
    }
    let (new_refresh, new_hash) = new_refresh_token()?;
    sqlx::query(
        "UPDATE auth_sessions
         SET previous_refresh_hash = refresh_hash, refresh_hash = $2, last_used_at = now(),
             expires_at = now() + make_interval(days => $3)
         WHERE id = $1",
    )
    .bind(sid)
    .bind(&new_hash[..])
    .bind(REFRESH_IDLE_DAYS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let (access, ttl) = token::issue(st.keys.token_key(), account, sid, token::now_unix());
    Ok(Json(TokenResponse {
        account_id: account,
        access_token: access,
        access_expires_in: ttl,
        refresh_token: new_refresh,
        refresh_expires_in: i64::from(REFRESH_IDLE_DAYS) * 86_400,
    }))
}

/// `POST /v1/auth/logout`: sign this device out.
pub async fn logout(State(st): State<AppState>, who: AuthAccount) -> ApiResult<StatusCode> {
    sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'logout' WHERE id = $1 AND account_id = $2")
        .bind(who.auth_session)
        .bind(who.account_id)
        .execute(&st.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/auth/logout-all`: sign every device out (lost phone).
pub async fn logout_all(State(st): State<AppState>, who: AuthAccount) -> ApiResult<StatusCode> {
    sqlx::query(
        "UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'logout_all'
         WHERE account_id = $1 AND revoked_at IS NULL",
    )
    .bind(who.account_id)
    .execute(&st.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/account`: what the server holds about this account (no medical data).
pub async fn account_info(State(st): State<AppState>, who: AuthAccount) -> ApiResult<Json<Value>> {
    let created: time::OffsetDateTime =
        sqlx::query_scalar("SELECT created_at FROM accounts WHERE id = $1")
            .bind(who.account_id)
            .fetch_optional(&st.pool)
            .await?
            .ok_or(ApiError::Unauthorized)?;
    let passkeys: Vec<(Vec<u8>, time::OffsetDateTime, Option<time::OffsetDateTime>)> = sqlx::query_as(
        "SELECT cred_id, created_at, last_used_at FROM passkeys WHERE account_id = $1 ORDER BY created_at",
    )
    .bind(who.account_id)
    .fetch_all(&st.pool)
    .await?;
    let devices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions WHERE account_id = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(who.account_id)
    .fetch_one(&st.pool)
    .await?;
    let ts = |t: time::OffsetDateTime| {
        t.format(&time::format_description::well_known::Rfc3339)
            .ok()
    };
    Ok(Json(json!({
        "account_id": who.account_id,
        "created_at": ts(created),
        "signed_in_devices": devices,
        "passkeys": passkeys.into_iter().map(|(id, c, u)| json!({
            "credential_id": B64.encode(id),
            "created_at": ts(c),
            "last_used_at": u.and_then(ts),
        })).collect::<Vec<_>>(),
    })))
}

/// `DELETE /v1/account`: delete the account and everything stored under it.
/// The database cascades to passkeys, devices, sessions, contacts and
/// divergence records.
pub async fn delete_account(State(st): State<AppState>, who: AuthAccount) -> ApiResult<StatusCode> {
    let mut tx = st.pool.begin().await?;
    sqlx::query("DELETE FROM webauthn_ceremonies WHERE account_id = $1")
        .bind(who.account_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(who.account_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(event = "account_deleted", "account deleted on request");
    Ok(StatusCode::NO_CONTENT)
}
