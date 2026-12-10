//! WebAuthn passkey ceremonies (webauthn-rs).
//!
//! Every ceremony is two calls. `start` makes a random challenge, stores the
//! ceremony state server-side for five minutes, and returns options for the
//! browser's `navigator.credentials.create()` / `.get()`. `finish` takes the
//! browser's answer, consumes the stored state (single use), and lets
//! webauthn-rs check the signature, origin, relying-party id and user
//! verification. No password or email exists anywhere.
//!
//! Sign-in is "discoverable": the phone's passkey says which account it
//! belongs to, so the user never types a name.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Url, Webauthn, WebauthnBuilder,
};

use super::{AuthAccount, TokenResponse, create_account, start_auth_session};
use crate::AppState;
use crate::error::{ApiError, ApiResult};

const CEREMONY_TTL_SECS: i32 = 300;
const MAX_PASSKEYS_PER_ACCOUNT: i64 = 20;

pub fn build_webauthn(
    rp_id: &str,
    rp_origin: &Url,
) -> Result<Webauthn, webauthn_rs::prelude::WebauthnError> {
    WebauthnBuilder::new(rp_id, rp_origin)?
        .rp_name("TrailMedic")
        .build()
}

#[derive(Serialize, Deserialize)]
pub struct StartResponse {
    pub ceremony_id: Uuid,
    /// Pass to `navigator.credentials.create()` / `.get()` (after base64url decoding
    /// the binary fields, or with `PublicKeyCredential.parseCreationOptionsFromJSON`).
    pub options: Value,
}

#[derive(Deserialize, Default)]
pub struct RegisterStartRequest {
    /// Optional name the person sees in their passkey manager ("Trail phone").
    /// Sent to their authenticator only; the server does not store it.
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Deserialize)]
pub struct RegisterFinishRequest {
    pub ceremony_id: Uuid,
    pub credential: RegisterPublicKeyCredential,
}

#[derive(Deserialize)]
pub struct LoginFinishRequest {
    pub ceremony_id: Uuid,
    pub credential: PublicKeyCredential,
}

fn webauthn_failed(e: webauthn_rs::prelude::WebauthnError) -> ApiError {
    tracing::info!(event = "passkey_rejected", error = %e, "passkey ceremony rejected");
    ApiError::Unauthorized
}

async fn store_ceremony(
    st: &AppState,
    kind: &str,
    account: Option<Uuid>,
    state: Value,
) -> ApiResult<Uuid> {
    // Opportunistic cleanup keeps the table small without a cron job.
    sqlx::query("DELETE FROM webauthn_ceremonies WHERE expires_at < now()")
        .execute(&st.pool)
        .await?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO webauthn_ceremonies (id, kind, account_id, state, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5))",
    )
    .bind(id)
    .bind(kind)
    .bind(account)
    .bind(state)
    .bind(f64::from(CEREMONY_TTL_SECS))
    .execute(&st.pool)
    .await?;
    Ok(id)
}

/// Delete-and-return: a ceremony can be finished at most once.
async fn take_ceremony<'c, E>(db: E, id: Uuid, kind: &str) -> ApiResult<(Option<Uuid>, Value)>
where
    E: sqlx::PgExecutor<'c>,
{
    sqlx::query_as(
        "DELETE FROM webauthn_ceremonies WHERE id = $1 AND kind = $2 AND expires_at > now()
         RETURNING account_id, state",
    )
    .bind(id)
    .bind(kind)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::Unauthorized)
}

/// Ask for a discoverable credential (a real passkey), because sign-in has no
/// username to look one up by. webauthn-rs leaves this to the caller.
fn require_resident_key(options: &mut Value) {
    if let Some(sel) = options
        .pointer_mut("/publicKey/authenticatorSelection")
        .and_then(Value::as_object_mut)
    {
        sel.insert("residentKey".into(), Value::from("required"));
        sel.insert("requireResidentKey".into(), Value::from(true));
    }
}

fn user_label(label: Option<&str>, account: Uuid) -> String {
    let fallback = format!("TrailMedic {}", &account.simple().to_string()[..8]);
    match label.map(str::trim) {
        Some(l) if !l.is_empty() && l.chars().count() <= 64 && !l.chars().any(char::is_control) => {
            l.to_string()
        }
        _ => fallback,
    }
}

/// `POST /v1/auth/register/start`: begin creating a new account.
/// Nothing is stored about the account until `finish` succeeds.
pub async fn register_start(
    State(st): State<AppState>,
    body: Option<Json<RegisterStartRequest>>,
) -> ApiResult<Json<StartResponse>> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let account = Uuid::new_v4();
    let name = user_label(req.label.as_deref(), account);
    let (ccr, reg) = st
        .webauthn
        .start_passkey_registration(account, &name, &name, None)
        .map_err(webauthn_failed)?;
    let state = serde_json::to_value(&reg).map_err(|_| ApiError::Internal("serialize ceremony"))?;
    let ceremony_id = store_ceremony(&st, "register", Some(account), state).await?;
    let mut options =
        serde_json::to_value(&ccr).map_err(|_| ApiError::Internal("serialize options"))?;
    require_resident_key(&mut options);
    Ok(Json(StartResponse {
        ceremony_id,
        options,
    }))
}

/// `POST /v1/auth/register/finish`: verify the new passkey, create the account
/// and sign this device in.
pub async fn register_finish(
    State(st): State<AppState>,
    Json(req): Json<RegisterFinishRequest>,
) -> ApiResult<Json<TokenResponse>> {
    // Consumed outside the transaction: a failed attempt still burns the challenge.
    let (account, state) = take_ceremony(&st.pool, req.ceremony_id, "register").await?;
    let account = account.ok_or(ApiError::Unauthorized)?;
    let reg: PasskeyRegistration =
        serde_json::from_value(state).map_err(|_| ApiError::Internal("ceremony state"))?;
    let passkey = st
        .webauthn
        .finish_passkey_registration(&req.credential, &reg)
        .map_err(webauthn_failed)?;
    let mut tx = st.pool.begin().await?;
    create_account(&mut tx, &st.keys, account).await?;
    insert_passkey(&mut tx, account, &passkey).await?;
    let tokens = start_auth_session(&mut tx, &st.keys, account).await?;
    tx.commit().await?;
    tracing::info!(event = "account_created", "new passkey account");
    Ok(Json(tokens))
}

async fn insert_passkey(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    account: Uuid,
    passkey: &Passkey,
) -> ApiResult<()> {
    let json =
        serde_json::to_value(passkey).map_err(|_| ApiError::Internal("serialize passkey"))?;
    let inserted = sqlx::query(
        "INSERT INTO passkeys (cred_id, account_id, passkey) VALUES ($1, $2, $3) ON CONFLICT (cred_id) DO NOTHING",
    )
    .bind(AsRef::<[u8]>::as_ref(passkey.cred_id()))
    .bind(account)
    .bind(json)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        // WebAuthn requires that one credential belongs to one account only.
        return Err(ApiError::BadRequest("credential already registered"));
    }
    Ok(())
}

/// `POST /v1/auth/login/start`: begin a usernameless passkey sign-in.
pub async fn login_start(State(st): State<AppState>) -> ApiResult<Json<StartResponse>> {
    let (mut rcr, auth) = st
        .webauthn
        .start_discoverable_authentication()
        .map_err(webauthn_failed)?;
    // webauthn-rs defaults to "conditional" (autofill) mediation. TrailMedic has
    // no username field to autofill, so the app shows a normal passkey prompt.
    rcr.mediation = None;
    let state =
        serde_json::to_value(&auth).map_err(|_| ApiError::Internal("serialize ceremony"))?;
    let ceremony_id = store_ceremony(&st, "authenticate", None, state).await?;
    let options =
        serde_json::to_value(&rcr).map_err(|_| ApiError::Internal("serialize options"))?;
    Ok(Json(StartResponse {
        ceremony_id,
        options,
    }))
}

/// `POST /v1/auth/login/finish`: verify the passkey assertion and sign this
/// device in.
pub async fn login_finish(
    State(st): State<AppState>,
    Json(req): Json<LoginFinishRequest>,
) -> ApiResult<Json<TokenResponse>> {
    let (_, state) = take_ceremony(&st.pool, req.ceremony_id, "authenticate").await?;
    let auth: DiscoverableAuthentication =
        serde_json::from_value(state).map_err(|_| ApiError::Internal("ceremony state"))?;
    let (account, cred_id) = st
        .webauthn
        .identify_discoverable_authentication(&req.credential)
        .map_err(webauthn_failed)?;
    let mut tx = st.pool.begin().await?;
    let stored: Option<Value> = sqlx::query_scalar(
        "SELECT passkey FROM passkeys WHERE cred_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(cred_id)
    .bind(account)
    .fetch_optional(&mut *tx)
    .await?;
    let mut passkey: Passkey = serde_json::from_value(stored.ok_or(ApiError::Unauthorized)?)
        .map_err(|_| ApiError::Internal("passkey"))?;
    let result = st
        .webauthn
        .finish_discoverable_authentication_v2(&req.credential, auth, &passkey)
        .map_err(webauthn_failed)?;
    // Persist the signature counter / backup flags if they moved.
    let changed = passkey.update_credential(&result).unwrap_or(false);
    let json = changed
        .then(|| serde_json::to_value(&passkey))
        .transpose()
        .map_err(|_| ApiError::Internal("passkey"))?;
    sqlx::query("UPDATE passkeys SET last_used_at = now(), passkey = COALESCE($2, passkey) WHERE cred_id = $1")
        .bind(AsRef::<[u8]>::as_ref(passkey.cred_id()))
        .bind(json)
        .execute(&mut *tx)
        .await?;
    let tokens = start_auth_session(&mut tx, &st.keys, account).await?;
    tx.commit().await?;
    Ok(Json(tokens))
}

/// `POST /v1/account/passkeys/start` (signed in): add another passkey, e.g.
/// a second phone or a hardware key, so losing one device does not lose the
/// account.
pub async fn add_start(
    State(st): State<AppState>,
    who: AuthAccount,
    body: Option<Json<RegisterStartRequest>>,
) -> ApiResult<Json<StartResponse>> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let existing: Vec<Value> =
        sqlx::query_scalar("SELECT passkey FROM passkeys WHERE account_id = $1")
            .bind(who.account_id)
            .fetch_all(&st.pool)
            .await?;
    if existing.len() as i64 >= MAX_PASSKEYS_PER_ACCOUNT {
        return Err(ApiError::BadRequest("too many passkeys"));
    }
    let exclude = existing
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Passkey>(v).ok())
        .map(|p| p.cred_id().clone())
        .collect::<Vec<_>>();
    let name = user_label(req.label.as_deref(), who.account_id);
    let (ccr, reg) = st
        .webauthn
        .start_passkey_registration(who.account_id, &name, &name, Some(exclude))
        .map_err(webauthn_failed)?;
    let state = serde_json::to_value(&reg).map_err(|_| ApiError::Internal("serialize ceremony"))?;
    let ceremony_id = store_ceremony(&st, "add_passkey", Some(who.account_id), state).await?;
    let mut options =
        serde_json::to_value(&ccr).map_err(|_| ApiError::Internal("serialize options"))?;
    require_resident_key(&mut options);
    Ok(Json(StartResponse {
        ceremony_id,
        options,
    }))
}

/// `POST /v1/account/passkeys/finish` (signed in).
pub async fn add_finish(
    State(st): State<AppState>,
    who: AuthAccount,
    Json(req): Json<RegisterFinishRequest>,
) -> ApiResult<StatusCode> {
    let (account, state) = take_ceremony(&st.pool, req.ceremony_id, "add_passkey").await?;
    if account != Some(who.account_id) {
        return Err(ApiError::Unauthorized);
    }
    let reg: PasskeyRegistration =
        serde_json::from_value(state).map_err(|_| ApiError::Internal("ceremony state"))?;
    let passkey = st
        .webauthn
        .finish_passkey_registration(&req.credential, &reg)
        .map_err(webauthn_failed)?;
    let mut tx = st.pool.begin().await?;
    insert_passkey(&mut tx, who.account_id, &passkey).await?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn labels_are_sanitized() {
        let a = Uuid::new_v4();
        assert_eq!(user_label(Some("Trail phone"), a), "Trail phone");
        assert!(user_label(Some(""), a).starts_with("TrailMedic "));
        assert!(user_label(Some("bad\nlabel"), a).starts_with("TrailMedic "));
        assert!(user_label(Some(&"x".repeat(65)), a).starts_with("TrailMedic "));
    }

    #[test]
    fn resident_key_is_required_in_options() {
        let mut o = json!({"publicKey": {"authenticatorSelection": {"requireResidentKey": false}}});
        require_resident_key(&mut o);
        assert_eq!(
            o["publicKey"]["authenticatorSelection"]["residentKey"],
            "required"
        );
        assert_eq!(
            o["publicKey"]["authenticatorSelection"]["requireResidentKey"],
            true
        );
    }

    #[test]
    fn webauthn_builds_from_config_values() {
        let url = Url::parse("https://trailmedic.org").unwrap();
        assert!(build_webauthn("trailmedic.org", &url).is_ok());
        assert!(build_webauthn("evil.example", &url).is_err());
    }
}
