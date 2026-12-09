//! Sync for engine sessions and emergency contacts.
//!
//! The phone is the source of truth and works with no signal; the server is a
//! backup and a way to move data between the person's own devices.
//!
//! Rules (same for sessions and contacts):
//! - The client makes the UUID and sends a revision number that goes up by at
//!   least one every time it changes the record.
//! - `PUT` with a higher revision than the server has: stored.
//! - `PUT` with the same revision and the same body: nothing happens, 200
//!   (a retry after a dropped connection is safe).
//! - `PUT` with the same revision and a different body: 409 `conflict`.
//! - `PUT` with a lower revision: 409 `stale`; the client should pull first.
//! - `DELETE` leaves a tombstone (no data, just "this id was deleted") so other
//!   devices learn about it. A deleted id answers 410 forever.
//! - `GET ?since=<cursor>` returns everything that changed after the cursor,
//!   oldest change first, and the cursor to use next time.
//!
//! Every query filters on the caller's account id, and the primary key is
//! (account_id, id), so one account can neither read nor overwrite nor even
//! detect another account's records, including when both use the same UUID.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::auth::{AuthAccount, lock_data_key, read_data_key};
use crate::crypto::{DataKey, FieldRef};
use crate::error::{ApiError, ApiResult};
use crate::packs::is_hex64;
use crate::replay::{ReplayError, ReplayStatus, differing_keys};

const DEFAULT_PAGE: i64 = 100;
const MAX_PAGE: i64 = 500;

// ---------------------------------------------------------------------------
// The revision rule, kept pure so it is easy to test and read.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    pub revision: i64,
    pub body_mac: Option<Vec<u8>>,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteDecision {
    Write,
    Unchanged,
    Stale { server_revision: i64 },
    Conflict { server_revision: i64 },
    Gone,
}

pub fn decide(
    existing: Option<&Existing>,
    incoming_revision: i64,
    incoming_mac: &[u8],
) -> WriteDecision {
    match existing {
        None => WriteDecision::Write,
        Some(e) if e.deleted => WriteDecision::Gone,
        Some(e) if incoming_revision > e.revision => WriteDecision::Write,
        Some(e) if incoming_revision < e.revision => WriteDecision::Stale {
            server_revision: e.revision,
        },
        Some(e) if e.body_mac.as_deref() == Some(incoming_mac) => WriteDecision::Unchanged,
        Some(e) => WriteDecision::Conflict {
            server_revision: e.revision,
        },
    }
}

// ---------------------------------------------------------------------------
// Shared helpers

#[derive(Deserialize)]
pub struct SinceQuery {
    pub since: Option<String>,
    pub limit: Option<i64>,
}

fn parse_since(q: &SinceQuery) -> ApiResult<(i64, i64)> {
    let since = match q.since.as_deref() {
        None | Some("") => 0,
        Some(s) => s
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 0)
            .ok_or(ApiError::BadRequest("since must be a cursor"))?,
    };
    let limit = q.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
    Ok((since, limit))
}

fn rfc3339(t: time::OffsetDateTime) -> Option<String> {
    t.format(&time::format_description::well_known::Rfc3339)
        .ok()
}

fn seal_json(dk: &DataKey, at: FieldRef<'_>, v: &Value) -> ApiResult<Vec<u8>> {
    Ok(dk.seal(
        at,
        &serde_json::to_vec(v).map_err(|_| ApiError::Internal("serialize"))?,
    )?)
}

fn open_json(dk: &DataKey, at: FieldRef<'_>, sealed: Option<&[u8]>) -> ApiResult<Value> {
    match sealed {
        None => Ok(Value::Null),
        Some(ct) => {
            let pt = dk.open(at, ct)?;
            serde_json::from_slice(&pt).map_err(|_| ApiError::Internal("stored json"))
        }
    }
}

async fn existing_row(
    tx: &mut Transaction<'_, Postgres>,
    table: &'static str,
    account: Uuid,
    id: Uuid,
) -> ApiResult<Option<Existing>> {
    // `table` is one of two compile-time constants, never user input.
    let sql = format!(
        "SELECT revision, body_mac, deleted_at IS NOT NULL FROM {table} WHERE account_id = $1 AND id = $2 FOR UPDATE"
    );
    let row: Option<(i64, Option<Vec<u8>>, bool)> = sqlx::query_as(&sql)
        .bind(account)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.map(|(revision, body_mac, deleted)| Existing {
        revision,
        body_mac,
        deleted,
    }))
}

fn reject(decision: WriteDecision) -> ApiError {
    match decision {
        WriteDecision::Stale { server_revision } => ApiError::Stale { server_revision },
        WriteDecision::Conflict { server_revision } => ApiError::Conflict { server_revision },
        _ => ApiError::Gone,
    }
}

async fn tombstone(
    st: &AppState,
    table: &'static str,
    account: Uuid,
    id: Uuid,
) -> ApiResult<StatusCode> {
    let mut tx = st.pool.begin().await?;
    lock_data_key(&mut tx, &st.keys, account).await?;
    let wipe = match table {
        "sync_sessions" => {
            "event_log_ct = NULL, client_view_ct = NULL, server_view_ct = NULL, location_ct = NULL,
             pack_hash = NULL, engine_version = NULL, replay_status = 'deleted',"
        }
        _ => "contact_ct = NULL,",
    };
    let extra_cols = if table == "sync_sessions" {
        ", replay_status"
    } else {
        ""
    };
    let extra_vals = if table == "sync_sessions" {
        ", 'deleted'"
    } else {
        ""
    };
    let sql = format!(
        "INSERT INTO {table} (account_id, id, revision, change_seq, deleted_at{extra_cols})
         VALUES ($1, $2, 0, nextval('sync_change_seq'), now(){extra_vals})
         ON CONFLICT (account_id, id) DO UPDATE SET {wipe} body_mac = NULL,
             deleted_at = now(), updated_at = now(), change_seq = nextval('sync_change_seq')
         WHERE {table}.deleted_at IS NULL"
    );
    sqlx::query(&sql)
        .bind(account)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Engine sessions

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutSession {
    pub revision: i64,
    /// The engine's Session: `{ pack_hash, engine_version, events: [...] }`.
    pub session: Value,
    /// The View (or a summary of it) the phone rendered after the last event.
    pub view: Value,
    /// Optional GPS fix attached to the session.
    #[serde(default)]
    pub location: Option<Value>,
}

struct SessionMeta {
    pack_hash: String,
    engine_version: Option<String>,
}

fn validate_session(body: &PutSession) -> ApiResult<SessionMeta> {
    if body.revision < 1 {
        return Err(ApiError::BadRequest("revision must be >= 1"));
    }
    let s = body
        .session
        .as_object()
        .ok_or(ApiError::BadRequest("session must be an object"))?;
    if !s.get("events").is_some_and(Value::is_array) {
        return Err(ApiError::BadRequest("session.events must be an array"));
    }
    let pack_hash = s
        .get("pack_hash")
        .and_then(Value::as_str)
        .filter(|h| is_hex64(h))
        .ok_or(ApiError::BadRequest(
            "session.pack_hash must be 64 lowercase hex",
        ))?
        .to_owned();
    let engine_version = match s.get("engine_version") {
        None | Some(Value::Null) => None,
        Some(Value::String(v)) if v.len() <= 64 => Some(v.clone()),
        _ => {
            return Err(ApiError::BadRequest(
                "session.engine_version must be a short string",
            ));
        }
    };
    if !body.view.is_object() {
        return Err(ApiError::BadRequest("view must be an object"));
    }
    if body
        .location
        .as_ref()
        .is_some_and(|l| !l.is_object() && !l.is_null())
    {
        return Err(ApiError::BadRequest("location must be an object"));
    }
    Ok(SessionMeta {
        pack_hash,
        engine_version,
    })
}

struct ReplayOutcome {
    status: ReplayStatus,
    server_view: Option<Value>,
    differing: Vec<String>,
}

async fn replay_session(
    st: &AppState,
    pack_hash: &str,
    session: &Value,
    client_view: &Value,
) -> ReplayOutcome {
    let pack = match st.packs.get(pack_hash).await {
        Ok(p) => p,
        Err(_) => {
            return ReplayOutcome {
                status: ReplayStatus::PackUnavailable,
                server_view: None,
                differing: vec![],
            };
        }
    };
    let replayer = st.replayer.clone();
    let session = session.clone();
    // The engine is pure CPU work; keep it off the async worker threads.
    let result = tokio::task::spawn_blocking(move || replayer.replay(&pack.json, &session)).await;
    match result {
        Ok(Ok(server_view)) => {
            let differing = differing_keys(client_view, &server_view);
            let status = if differing.is_empty() {
                ReplayStatus::Match
            } else {
                ReplayStatus::Diverged
            };
            ReplayOutcome {
                status,
                server_view: Some(server_view),
                differing,
            }
        }
        Ok(Err(ReplayError::Unavailable)) => ReplayOutcome {
            status: ReplayStatus::EngineUnavailable,
            server_view: None,
            differing: vec![],
        },
        // Engine refused what the phone accepted: also a divergence. The
        // message is dropped on purpose (it may quote answers).
        Ok(Err(ReplayError::Engine(_))) | Err(_) => ReplayOutcome {
            status: ReplayStatus::EngineError,
            server_view: None,
            differing: vec!["<engine_error>".into()],
        },
    }
}

/// `PUT /v1/sessions/{id}`
pub async fn put_session(
    State(st): State<AppState>,
    who: AuthAccount,
    Path(id): Path<Uuid>,
    Json(body): Json<PutSession>,
) -> ApiResult<Json<Value>> {
    let meta = validate_session(&body)?;
    let canonical = crate::canonical::to_vec(
        &json!({ "session": body.session, "view": body.view, "location": body.location }),
    );

    let mut tx = st.pool.begin().await?;
    let dk = lock_data_key(&mut tx, &st.keys, who.account_id).await?;
    let mac = dk.body_mac("sync_sessions", id, &canonical);
    let existing = existing_row(&mut tx, "sync_sessions", who.account_id, id).await?;
    match decide(existing.as_ref(), body.revision, &mac) {
        WriteDecision::Write => {}
        WriteDecision::Unchanged => {
            let (seq, status): (i64, String) = sqlx::query_as(
                "SELECT change_seq, replay_status FROM sync_sessions WHERE account_id = $1 AND id = $2",
            )
            .bind(who.account_id)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            return Ok(Json(json!({
                "id": id, "revision": body.revision, "status": "unchanged",
                "cursor": seq.to_string(), "replay": { "status": status },
            })));
        }
        other => return Err(reject(other)),
    }
    // Release the account lock while the engine runs; re-check afterwards.
    tx.rollback().await?;

    let outcome = replay_session(&st, &meta.pack_hash, &body.session, &body.view).await;

    let mut tx = st.pool.begin().await?;
    let dk = lock_data_key(&mut tx, &st.keys, who.account_id).await?;
    let existing = existing_row(&mut tx, "sync_sessions", who.account_id, id).await?;
    match decide(existing.as_ref(), body.revision, &mac) {
        WriteDecision::Write => {}
        // Another request with this exact body won the race: same result.
        WriteDecision::Unchanged => {
            return Ok(Json(
                json!({ "id": id, "revision": body.revision, "status": "unchanged" }),
            ));
        }
        other => return Err(reject(other)),
    }

    let at = |field| FieldRef {
        table: "sync_sessions",
        row: id,
        field,
    };
    let event_log_ct = seal_json(&dk, at("event_log"), &body.session)?;
    let client_view_ct = seal_json(&dk, at("client_view"), &body.view)?;
    let server_view_ct = outcome
        .server_view
        .as_ref()
        .map(|v| seal_json(&dk, at("server_view"), v))
        .transpose()?;
    let location_ct = match &body.location {
        Some(l) if !l.is_null() => Some(seal_json(&dk, at("location"), l)?),
        _ => None,
    };

    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO sync_sessions (account_id, id, revision, change_seq, pack_hash, engine_version, body_mac,
                                    event_log_ct, client_view_ct, server_view_ct, location_ct, replay_status)
         VALUES ($1, $2, $3, nextval('sync_change_seq'), $4, $5, $6, $7, $8, $9, $10, $11)
         ON CONFLICT (account_id, id) DO UPDATE SET
             revision = EXCLUDED.revision, change_seq = EXCLUDED.change_seq, pack_hash = EXCLUDED.pack_hash,
             engine_version = EXCLUDED.engine_version, body_mac = EXCLUDED.body_mac,
             event_log_ct = EXCLUDED.event_log_ct, client_view_ct = EXCLUDED.client_view_ct,
             server_view_ct = EXCLUDED.server_view_ct, location_ct = EXCLUDED.location_ct,
             replay_status = EXCLUDED.replay_status, updated_at = now()
         RETURNING change_seq",
    )
    .bind(who.account_id)
    .bind(id)
    .bind(body.revision)
    .bind(&meta.pack_hash)
    .bind(&meta.engine_version)
    .bind(&mac)
    .bind(event_log_ct)
    .bind(client_view_ct)
    .bind(server_view_ct)
    .bind(location_ct)
    .bind(outcome.status.as_str())
    .fetch_one(&mut *tx)
    .await?;

    if !outcome.differing.is_empty() {
        sqlx::query(
            "INSERT INTO engine_divergences (account_id, session_id, revision, pack_hash, client_engine_version,
                                             server_engine_version, differing_keys)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(who.account_id)
        .bind(id)
        .bind(body.revision)
        .bind(&meta.pack_hash)
        .bind(&meta.engine_version)
        .bind(st.replayer.engine_version())
        .bind(&outcome.differing)
        .execute(&mut *tx)
        .await?;
        tracing::warn!(
            event = "engine_divergence",
            pack_hash = %meta.pack_hash,
            fields = ?outcome.differing,
            "server replay differs from the phone's view"
        );
    }
    tx.commit().await?;

    Ok(Json(json!({
        "id": id,
        "revision": body.revision,
        "status": "stored",
        "cursor": seq.to_string(),
        "replay": { "status": outcome.status.as_str(), "differing_keys": outcome.differing },
        "server_view": outcome.server_view,
    })))
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    revision: i64,
    change_seq: i64,
    event_log_ct: Option<Vec<u8>>,
    client_view_ct: Option<Vec<u8>>,
    server_view_ct: Option<Vec<u8>>,
    location_ct: Option<Vec<u8>>,
    replay_status: String,
    updated_at: time::OffsetDateTime,
    deleted: bool,
}

/// `GET /v1/sessions?since=<cursor>&limit=<n>`
pub async fn list_sessions(
    State(st): State<AppState>,
    who: AuthAccount,
    Query(q): Query<SinceQuery>,
) -> ApiResult<Json<Value>> {
    let (since, limit) = parse_since(&q)?;
    let rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT id, revision, change_seq, event_log_ct, client_view_ct, server_view_ct, location_ct,
                replay_status, updated_at, deleted_at IS NOT NULL AS deleted
         FROM sync_sessions WHERE account_id = $1 AND change_seq > $2
         ORDER BY change_seq LIMIT $3",
    )
    .bind(who.account_id)
    .bind(since)
    .bind(limit + 1)
    .fetch_all(&st.pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let rows = &rows[..rows.len().min(limit as usize)];
    let dk = if rows.is_empty() {
        None
    } else {
        Some(read_data_key(&st.pool, &st.keys, who.account_id).await?)
    };
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        if r.deleted {
            items.push(json!({ "id": r.id, "revision": r.revision, "deleted": true, "updated_at": rfc3339(r.updated_at) }));
            continue;
        }
        let dk = dk.as_ref().expect("data key loaded when rows exist");
        let at = |field| FieldRef {
            table: "sync_sessions",
            row: r.id,
            field,
        };
        items.push(json!({
            "id": r.id,
            "revision": r.revision,
            "deleted": false,
            "updated_at": rfc3339(r.updated_at),
            "session": open_json(dk, at("event_log"), r.event_log_ct.as_deref())?,
            "view": open_json(dk, at("client_view"), r.client_view_ct.as_deref())?,
            "server_view": open_json(dk, at("server_view"), r.server_view_ct.as_deref())?,
            "location": open_json(dk, at("location"), r.location_ct.as_deref())?,
            "replay_status": r.replay_status,
        }));
    }
    let cursor = rows.last().map(|r| r.change_seq).unwrap_or(since);
    Ok(Json(
        json!({ "items": items, "cursor": cursor.to_string(), "has_more": has_more }),
    ))
}

/// `DELETE /v1/sessions/{id}`: wipe the data, keep a tombstone. Idempotent.
pub async fn delete_session(
    State(st): State<AppState>,
    who: AuthAccount,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    tombstone(&st, "sync_sessions", who.account_id, id).await
}

// ---------------------------------------------------------------------------
// Emergency contacts

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutContact {
    pub revision: i64,
    pub name: String,
    pub phone: String,
    #[serde(default)]
    pub relationship: Option<String>,
}

fn validate_contact(c: &PutContact) -> ApiResult<()> {
    if c.revision < 1 {
        return Err(ApiError::BadRequest("revision must be >= 1"));
    }
    let ok = |s: &str, max: usize| {
        !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
    };
    if !ok(&c.name, 200) {
        return Err(ApiError::BadRequest("name must be 1-200 characters"));
    }
    if !ok(&c.phone, 40) {
        return Err(ApiError::BadRequest("phone must be 1-40 characters"));
    }
    if c.relationship
        .as_deref()
        .is_some_and(|r| !r.is_empty() && !ok(r, 100))
    {
        return Err(ApiError::BadRequest(
            "relationship must be at most 100 characters",
        ));
    }
    Ok(())
}

/// `PUT /v1/contacts/{id}`
pub async fn put_contact(
    State(st): State<AppState>,
    who: AuthAccount,
    Path(id): Path<Uuid>,
    Json(body): Json<PutContact>,
) -> ApiResult<Json<Value>> {
    validate_contact(&body)?;
    let contact =
        json!({ "name": body.name, "phone": body.phone, "relationship": body.relationship });
    let canonical = crate::canonical::to_vec(&contact);

    let mut tx = st.pool.begin().await?;
    let dk = lock_data_key(&mut tx, &st.keys, who.account_id).await?;
    let mac = dk.body_mac("emergency_contacts", id, &canonical);
    let existing = existing_row(&mut tx, "emergency_contacts", who.account_id, id).await?;
    match decide(existing.as_ref(), body.revision, &mac) {
        WriteDecision::Write => {}
        WriteDecision::Unchanged => {
            return Ok(Json(
                json!({ "id": id, "revision": body.revision, "status": "unchanged" }),
            ));
        }
        other => return Err(reject(other)),
    }
    let ct = seal_json(
        &dk,
        FieldRef {
            table: "emergency_contacts",
            row: id,
            field: "contact",
        },
        &contact,
    )?;
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO emergency_contacts (account_id, id, revision, change_seq, body_mac, contact_ct)
         VALUES ($1, $2, $3, nextval('sync_change_seq'), $4, $5)
         ON CONFLICT (account_id, id) DO UPDATE SET revision = EXCLUDED.revision, change_seq = EXCLUDED.change_seq,
             body_mac = EXCLUDED.body_mac, contact_ct = EXCLUDED.contact_ct, updated_at = now()
         RETURNING change_seq",
    )
    .bind(who.account_id)
    .bind(id)
    .bind(body.revision)
    .bind(&mac)
    .bind(ct)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({ "id": id, "revision": body.revision, "status": "stored", "cursor": seq.to_string() }),
    ))
}

/// `GET /v1/contacts?since=<cursor>&limit=<n>`
pub async fn list_contacts(
    State(st): State<AppState>,
    who: AuthAccount,
    Query(q): Query<SinceQuery>,
) -> ApiResult<Json<Value>> {
    let (since, limit) = parse_since(&q)?;
    let rows: Vec<ContactRow> = sqlx::query_as(
        "SELECT id, revision, change_seq, contact_ct, updated_at, deleted_at IS NOT NULL AS deleted
         FROM emergency_contacts WHERE account_id = $1 AND change_seq > $2
         ORDER BY change_seq LIMIT $3",
    )
    .bind(who.account_id)
    .bind(since)
    .bind(limit + 1)
    .fetch_all(&st.pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let rows = &rows[..rows.len().min(limit as usize)];
    let dk = if rows.is_empty() {
        None
    } else {
        Some(read_data_key(&st.pool, &st.keys, who.account_id).await?)
    };
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        if r.deleted {
            items.push(json!({ "id": r.id, "revision": r.revision, "deleted": true, "updated_at": rfc3339(r.updated_at) }));
            continue;
        }
        let dk = dk.as_ref().expect("data key loaded when rows exist");
        let at = FieldRef {
            table: "emergency_contacts",
            row: r.id,
            field: "contact",
        };
        let c = open_json(dk, at, r.contact_ct.as_deref())?;
        items.push(json!({
            "id": r.id, "revision": r.revision, "deleted": false, "updated_at": rfc3339(r.updated_at),
            "name": c["name"], "phone": c["phone"], "relationship": c["relationship"],
        }));
    }
    let cursor = rows.last().map(|r| r.change_seq).unwrap_or(since);
    Ok(Json(
        json!({ "items": items, "cursor": cursor.to_string(), "has_more": has_more }),
    ))
}

#[derive(sqlx::FromRow)]
struct ContactRow {
    id: Uuid,
    revision: i64,
    change_seq: i64,
    contact_ct: Option<Vec<u8>>,
    updated_at: time::OffsetDateTime,
    deleted: bool,
}

/// `DELETE /v1/contacts/{id}`
pub async fn delete_contact(
    State(st): State<AppState>,
    who: AuthAccount,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    tombstone(&st, "emergency_contacts", who.account_id, id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(revision: i64, mac: &[u8], deleted: bool) -> Existing {
        Existing {
            revision,
            body_mac: Some(mac.to_vec()),
            deleted,
        }
    }

    #[test]
    fn revision_rule() {
        assert_eq!(decide(None, 1, b"a"), WriteDecision::Write);
        assert_eq!(
            decide(Some(&ex(1, b"a", false)), 2, b"b"),
            WriteDecision::Write
        );
        assert_eq!(
            decide(Some(&ex(2, b"a", false)), 2, b"a"),
            WriteDecision::Unchanged
        );
        assert_eq!(
            decide(Some(&ex(2, b"a", false)), 2, b"b"),
            WriteDecision::Conflict { server_revision: 2 }
        );
        assert_eq!(
            decide(Some(&ex(5, b"a", false)), 3, b"a"),
            WriteDecision::Stale { server_revision: 5 }
        );
        assert_eq!(
            decide(Some(&ex(5, b"a", true)), 9, b"z"),
            WriteDecision::Gone
        );
    }

    #[test]
    fn session_validation() {
        let ok = PutSession {
            revision: 1,
            session: json!({"pack_hash": "a".repeat(64), "engine_version": "0.1.0", "events": []}),
            view: json!({}),
            location: None,
        };
        assert!(validate_session(&ok).is_ok());
        let bad_hash = PutSession {
            session: json!({"pack_hash": "../x", "events": []}),
            ..ok
        };
        assert!(validate_session(&bad_hash).is_err());
    }

    #[test]
    fn contact_validation() {
        let c = |name: &str, phone: &str| PutContact {
            revision: 1,
            name: name.into(),
            phone: phone.into(),
            relationship: None,
        };
        assert!(validate_contact(&c("Sam", "+1 555 0100")).is_ok());
        assert!(validate_contact(&c("", "1")).is_err());
        assert!(validate_contact(&c("Sam", &"1".repeat(41))).is_err());
    }
}
