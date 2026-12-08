//! The playbook HTTP surface — the screen's API, the API key's surface and the third-party webhook.
//!
//! Every route takes its tenant from the credential (a session or a personal API key, both of
//! which `require_auth` resolves into an [`AuthUser`]), so there is no workspace argument for a
//! caller to spoof. The ONE public route is the ingest door: its path carries a signed token that
//! names exactly one workspace, which is what lets Mintbird / PopLinks / PageSprout post a checkout
//! event without an account here.
//!
//! The ingest door writes ONE row and answers 202. It does not enrol, send or call anything —
//! the runner does that in the background, so a slow mail provider can never slow the page whose
//! checkout just fired the event.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::playbooks::{self, inbox, store};
use crate::state::AppState;

fn tenant_of(auth: &AuthUser) -> AppResult<Uuid> {
    Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Forbidden("This credential has no workspace.".into()))
}

/// Which id the body/document is in: a raw document, or `{ "doc": {...}, "note": "..." }`.
fn document_from(body: &Value) -> Value {
    match body.get("doc") {
        Some(d) if d.is_object() => d.clone(),
        _ => body.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------------------------

/// `GET /api/v1/playbooks` — the one screen's list: each playbook with on/off, its ONE goal, its
/// last-30-days result and its version, plus the ten newest inbox events so the screen can show
/// that the pipe is alive.
///
/// A workspace with no playbooks yet is given the three starter records (switched OFF) — an empty
/// library teaches nothing, and the seeds are the three strategies the fleet already runs.
pub async fn list_playbooks(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let _ = playbooks::seeds::ensure(&state.pool, tenant).await;
    let items = store::list(&state.pool, tenant).await?;
    let events = inbox::recent(&state.pool, tenant, 10).await?;
    Ok(Json(json!({
        "count": items.len(),
        "items": items,
        "inbox": events,
        "ingest_url": ingest_url(&state, tenant),
        "channels": {
            "email": "this app's own sender",
            "sms": "MissedCall — needs a send endpoint in this workspace's settings",
        },
    })))
}

/// `GET /api/v1/playbooks/:id` — one playbook (by id or slug) with its result and version history.
pub async fn get_playbook(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    match store::one(&state.pool, tenant, &id).await? {
        Some(v) => Ok(Json(v)),
        None => Err(AppError::NotFound(
            "That playbook is not in this workspace.".into(),
        )),
    }
}

/// `GET /api/v1/playbooks/:id/runs` — who is in it right now, and what happened to each step. The
/// screen's "last-30-days result" is the summary; this is the evidence behind it.
pub async fn list_runs(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let Some(pb) = store::one(&state.pool, tenant, &id).await? else {
        return Err(AppError::NotFound(
            "That playbook is not in this workspace.".into(),
        ));
    };
    let playbook_id = Uuid::parse_str(pb["id"].as_str().unwrap_or(""))
        .map_err(|_| AppError::Internal("the playbook id is not a uuid".into()))?;
    let rows = sqlx::query(
        "SELECT r.id, r.subject_key, r.status, r.stop_reason, r.started_at, r.stopped_at,
                r.variant, r.playbook_version,
                (SELECT count(*) FROM playbook_steps s WHERE s.run_id = r.id)::bigint AS steps,
                (SELECT count(*) FROM playbook_steps s WHERE s.run_id = r.id AND s.status = 'sent')::bigint AS sent
           FROM playbook_runs r
          WHERE r.playbook_id = $1 AND r.tenant_id = $2
          ORDER BY r.started_at DESC LIMIT 50",
    )
    .bind(playbook_id)
    .bind(tenant)
    .fetch_all(&state.pool)
    .await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            use sqlx::Row;
            json!({
                "id": r.get::<Uuid, _>("id"),
                "subject_key": r.get::<String, _>("subject_key"),
                "status": r.get::<String, _>("status"),
                "stop_reason": r.get::<Option<String>, _>("stop_reason"),
                "variant": r.get::<Option<String>, _>("variant"),
                "playbook_version": r.get::<i32, _>("playbook_version"),
                "steps": r.get::<i64, _>("steps"),
                "sent": r.get::<i64, _>("sent"),
                "started_at": r.get::<DateTime<Utc>, _>("started_at"),
                "stopped_at": r.get::<Option<DateTime<Utc>>, _>("stopped_at"),
            })
        })
        .collect();
    Ok(Json(json!({ "count": items.len(), "items": items })))
}

/// `GET /api/v1/playbook-events` — the inbox, newest first. `status` says what happened to each
/// event and `note` says which playbook took it.
pub async fn list_events(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let items = inbox::recent(&state.pool, tenant, 100).await?;
    Ok(Json(json!({ "count": items.len(), "items": items })))
}

// ---------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------

/// `GET /api/v1/playbooks/ingest-url` — the address to hand to whoever owns the checkout, plus the
/// document shape to post to it. Regenerated from the install's own secret on every read, so it is
/// never stored and never copied into a backup.
pub async fn ingest_url_read(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    Ok(Json(json!({
        "url": ingest_url(&state, tenant),
        "contract": ingest_contract(),
        "note": "POST one JSON event to this address. It is signed for this workspace only. The \
                 event id your side sends is reused on every retry, so a provider retry is \
                 recognised as the same event and never sends a second message.",
    })))
}

/// `POST /api/v1/playbooks` — create one, snapshotting version 1.
pub async fn create_playbook(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant = tenant_of(&auth)?;
    let document = document_from(&body);
    let row = store::create(
        &state.pool,
        tenant,
        &document,
        &playbooks::actor_label(&auth),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /api/v1/playbooks/:id` — save a NEW version. Editing a playbook never needs a deploy, and
/// the version history keeps the old record.
pub async fn update_playbook(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let playbook_id = Uuid::parse_str(&id)
        .map_err(|_| AppError::NotFound("That playbook is not in this workspace.".into()))?;
    let document = document_from(&body);
    let note = body.get("note").and_then(Value::as_str);
    let row = store::update(
        &state.pool,
        tenant,
        playbook_id,
        &document,
        &playbooks::actor_label(&auth),
        note,
    )
    .await?;
    Ok(Json(row))
}

/// `POST /api/v1/playbooks/:id/enabled` — `{ "enabled": true|false }`.
///
/// Off stops NEW enrolments; a person already mid-sequence keeps the rest of what was promised.
pub async fn set_enabled(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let playbook_id = Uuid::parse_str(&id)
        .map_err(|_| AppError::NotFound("That playbook is not in this workspace.".into()))?;
    let enabled = body
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| {
            AppError::UnprocessableEntity("Send { \"enabled\": true } or false.".into())
        })?;
    let row = store::set_enabled(
        &state.pool,
        tenant,
        playbook_id,
        enabled,
        &playbooks::actor_label(&auth),
    )
    .await?;
    Ok(Json(row))
}

/// `POST /api/v1/playbook-events` — the AUTHENTICATED ingest door. Anything in this workspace that
/// can hold a credential (a form handler, an automation, a phone app) posts here.
pub async fn post_event(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant = tenant_of(&auth)?;
    let inc = incoming_from(&body, Some(&auth))?;
    let out = match inbox::ingest(&state.pool, tenant, &inc).await? {
        inbox::Ingested::Recorded { id } => json!({
            "status": "recorded", "id": id, "event_id": inc.event_id,
            "note": "queued — a background worker applies it and sends, never this request",
        }),
        inbox::Ingested::Duplicate => json!({
            "status": "duplicate", "event_id": inc.event_id,
            "note": "this event id was already received from this source, so nothing was queued twice",
        }),
    };
    Ok((StatusCode::ACCEPTED, Json(out)))
}

/// `POST /api/public/playbook-events/:token` — the PUBLIC ingest door for the page/checkout owner.
/// The token names exactly one workspace and is checked before the body is read as anything.
pub async fn public_event(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant = verify_ingest_token(&state, &token).ok_or_else(|| {
        AppError::NotFound("That ingest address is not valid for any workspace.".into())
    })?;
    let inc = incoming_from(&body, None)?;
    let out = match inbox::ingest(&state.pool, tenant, &inc).await? {
        inbox::Ingested::Recorded { id } => json!({
            "status": "recorded", "id": id, "event_id": inc.event_id,
        }),
        inbox::Ingested::Duplicate => json!({
            "status": "duplicate", "event_id": inc.event_id,
        }),
    };
    Ok((StatusCode::ACCEPTED, Json(out)))
}

/// `POST /api/v1/playbooks/seed` — put the three starter playbooks back if the library is empty.
pub async fn seed_playbooks(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant = tenant_of(&auth)?;
    let created = playbooks::seeds::ensure(&state.pool, tenant).await?;
    Ok(Json(json!({
        "created": created,
        "note": if created == 0 {
            "This workspace already has playbooks, so nothing was added."
        } else {
            "The three starter playbooks were added, switched off."
        }
    })))
}

// ---------------------------------------------------------------------------------------------
// The ingest token
// ---------------------------------------------------------------------------------------------

fn sign_ingest(secret: &str, tenant: Uuid) -> String {
    let mut mac = match <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()) {
        Ok(m) => m,
        Err(_) => return String::new(),
    };
    mac.update(b"playbook-ingest:");
    mac.update(tenant.to_string().as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The token a workspace hands to whoever owns its checkout. It names the workspace and is signed
/// with a value only this install holds, so it cannot be guessed and cannot address another
/// workspace.
fn ingest_token(state: &AppState, tenant: Uuid) -> String {
    format!("{tenant}.{}", sign_ingest(&state.internal_sync_key, tenant))
}

fn verify_ingest_token(state: &AppState, token: &str) -> Option<Uuid> {
    let (tenant_part, sig) = token.split_once('.')?;
    let tenant = Uuid::parse_str(tenant_part).ok()?;
    let want = sign_ingest(&state.internal_sync_key, tenant);
    if want.is_empty() || want.len() != sig.len() {
        return None;
    }
    // Constant-time-ish comparison without pulling another dependency: compare every byte.
    let mut diff = 0u8;
    for (a, b) in want.as_bytes().iter().zip(sig.as_bytes()) {
        diff |= a ^ b;
    }
    if diff == 0 {
        Some(tenant)
    } else {
        None
    }
}

fn ingest_url(state: &AppState, tenant: Uuid) -> String {
    format!(
        "{}/api/public/playbook-events/{}",
        crate::email::APP_URL,
        ingest_token(state, tenant)
    )
}

/// Read the posted envelope. `event_id` may be omitted by a caller that has no id of its own (a
/// form handler) — one is minted so the delivery is still exactly-once — but a provider that DOES
/// send an id gets idempotency on it.
fn incoming_from(body: &Value, auth: Option<&AuthUser>) -> AppResult<inbox::Incoming> {
    let event_type = body
        .get("event")
        .or_else(|| body.get("event_type"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::UnprocessableEntity(
                "An event needs an \"event\" — the type, for example checkout.abandoned.".into(),
            )
        })?
        .to_string();

    let event_id = body
        .get("event_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let source = body
        .get("source")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            if auth.map(|a| a.via_api_key).unwrap_or(false) {
                "api-key".to_string()
            } else {
                "funnelswift".to_string()
            }
        });

    let occurred_at = body
        .get("occurred_at")
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc));

    // The subject may be spelled `subject` (the contract) or `contact` (older senders).
    let subject = body
        .get("subject")
        .or_else(|| body.get("contact"))
        .cloned()
        .unwrap_or(Value::Null);

    let payload = body
        .get("payload")
        .or_else(|| body.get("data"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    Ok(inbox::Incoming {
        event_id,
        event_type,
        source,
        occurred_at,
        subject,
        payload,
    })
}

/// What the console shows next to the ingest URL: the document shape to post, so the page owner
/// does not have to guess.
pub fn ingest_contract() -> Value {
    json!({
        "event": "checkout.abandoned",
        "event_id": "<the provider's own id — reused verbatim on every retry>",
        "source": "poplinks",
        "occurred_at": "2026-12-08T18:04:00Z",
        "subject": {"email": "buyer@example.com", "name": "Sam", "phone": "+13055550100"},
        "payload": {"order_value_cents": 12500, "product": "Blue widget", "cart_url": "https://…"},
        "note": "stop events use the same envelope with event purchase.completed",
        "stop_example": {"event": "purchase.completed", "event_id": "ord_1042",
                         "source": "poplinks", "subject": {"email": "buyer@example.com"},
                         "payload": {"amount_cents": 12500}}
    })
}
