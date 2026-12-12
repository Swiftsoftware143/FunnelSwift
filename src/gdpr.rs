//! GDPR — consent records, per-person rights, and the retention default (kanban t_7addc695).
//!
//! What "built-in GDPR" means here, in three parts:
//!
//!  * CONSENT WITH EVIDENCE. A marketing consent captured on a card or mini page is recorded with
//!    the EXACT wording shown (plus its sha256, so a wording change creates a new version instead
//!    of rewriting history), when, and the page/visitor context. A consent that cannot be produced
//!    later is not a defence — the record is the feature.
//!  * PER-PERSON RIGHTS. Export one person's data (leads, events, mail, consent) as a file, and
//!    erase one person with a receipt of what was deleted and what was retained (invoices).
//!  * RETENTION. The documented default lives in `admin_settings.lead_retention_months`, the
//!    retention worker (`ops/lead_retention.py`) applies it, and the admin panel reads it here.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

/// The one sentence a marketing-consent checkbox shows. It is the SAME string the lead form renders
/// and the SAME string `record_consent` stores, so the record can never disagree with the ask.
pub const MARKETING_CONSENT_WORDING: &str =
    "Send me marketing emails about offers, updates and new products. You can withdraw at any time.";

/// The retention default when no operator has set one (months).
const RETENTION_DEFAULT_MONTHS: i64 = 24;

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

fn normalise(address: &str) -> String {
    address.trim().to_lowercase()
}

/// The visitor's IP as an HMAC, never the raw address. Mirrors the gate-decision hash in
/// `kinetic_handler::record_gate_decision`, with a distinct domain prefix so a consent hash cannot
/// be joined to a gate hash. Enough to correlate a dispute, never a plain address at rest.
pub(crate) fn client_ip_hash(secret: &str, headers: &axum::http::HeaderMap) -> Option<String> {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    Some(hex::encode(
        ring::hmac::sign(&key, format!("consent-ip:{ip}").as_bytes()).as_ref(),
    ))
}

/// The opt-out signing key — the same derivation `compliance` uses, so a withdraw token is forged
/// with the app's own secret and needs no new credential the operator must handle.
fn opt_out_key() -> String {
    std::env::var("UNSUBSCRIBE_SECRET")
        .or_else(|_| std::env::var("JWT_SECRET"))
        .unwrap_or_default()
}

/// The one-click, no-login URL that withdraws a marketing consent for this address. The token is
/// the credential, exactly like the unsubscribe link.
pub fn marketing_withdraw_url(tenant_id: Uuid, address: &str) -> Option<String> {
    let key = opt_out_key();
    if key.is_empty() {
        return None;
    }
    Some(format!(
        "{}/api/public/consent/withdraw/{}",
        crate::email::APP_URL,
        crate::compliance::token_for(&key, tenant_id, address, "marketing")
    ))
}

/// Write one consent record. `decision` is `accepted` or `withdrawn`; `wording` is the exact
/// sentence the person was shown; `context` is the page, e.g. `card:my-card`.
#[allow(clippy::too_many_arguments)] // the record's own fields; a struct would be one call site's noise
pub async fn record_consent(
    pool: &PgPool,
    tenant_id: Uuid,
    subject: &str,
    purpose: &str,
    wording: &str,
    decision: &str,
    context: &str,
    ip_hash: Option<&str>,
    user_agent: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO consent_records
             (tenant_id, subject, purpose, wording, wording_sha256, decision, context, ip_hash, user_agent)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(tenant_id)
    .bind(normalise(subject))
    .bind(purpose)
    .bind(wording)
    .bind(sha256_hex(wording))
    .bind(decision)
    .bind(context)
    .bind(ip_hash)
    .bind(user_agent)
    .execute(pool)
    .await
    .map(|_| ())
}

fn page(title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>\
         body{{font-family:system-ui,sans-serif;background:#f8fafc;color:#0f172a;margin:0;padding:40px 20px;\
         display:flex;justify-content:center}}main{{max-width:520px;width:100%;background:#fff;border-radius:16px;\
         padding:32px;box-shadow:0 10px 40px #0f172a14}}h1{{font-size:22px;margin:0 0 12px}}\
         p{{line-height:1.6;color:#334155}}button{{background:#4f46e5;color:#fff;border:0;padding:12px 18px;\
         border-radius:8px;font-size:14px;font-weight:600;cursor:pointer}}</style></head><body><main>\
         <h1>{title}</h1>{body}</main></body></html>",
    ))
}

fn refusal(status: StatusCode, message: &str) -> Response {
    (status, message.to_string()).into_response()
}

// ── the one-click marketing-consent withdrawal (no login — the token IS the credential) ─────────

/// `GET /api/public/consent/withdraw/:token` — a person clicks the link in a marketing message.
pub async fn withdraw_show(State(_state): State<AppState>, Path(token): Path<String>) -> Response {
    let key = opt_out_key();
    let Some((_tenant_id, address, _)) = crate::compliance::verify_token(&key, &token) else {
        return refusal(
            StatusCode::BAD_REQUEST,
            "This link is not valid. It may have been cut short by your mail app — copy the whole \
             link, or reply to the message and we will stop the mail for you.",
        );
    };
    page(
        "Withdraw marketing consent",
        &format!(
            "<p>This withdraws your marketing consent for <strong>{address}</strong>. You will not \
             receive marketing emails from this business again. We record the withdrawal and the \
             exact wording you are withdrawing.</p>\
             <form method=\"post\"><button type=\"submit\">Withdraw consent</button></form>"
        ),
    )
    .into_response()
}

/// `POST /api/public/consent/withdraw/:token` — the RFC 8058 one-click form a mail client calls.
pub async fn withdraw_one_click(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    let key = opt_out_key();
    let Some((tenant_id, address, _)) = crate::compliance::verify_token(&key, &token) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid withdraw token");
    };
    let address = normalise(&address);
    // 1. Record the withdrawal against the wording the person accepted.
    let recorded = record_consent(
        &state.pool,
        tenant_id,
        &address,
        "marketing",
        MARKETING_CONSENT_WORDING,
        "withdrawn",
        "withdraw-link",
        None,
        None,
    )
    .await;
    // 2. The shared do-not-mail list is the operational half: every sender now refuses this address.
    let suppressed = crate::compliance::suppress(
        &state.pool,
        tenant_id,
        &address,
        crate::compliance::NOTIFICATION,
        "marketing consent withdrawn",
        "consent-withdraw-link",
    )
    .await;
    match (recorded, suppressed) {
        (Ok(()), Ok(())) => page(
            "Consent withdrawn",
            "Your marketing consent is withdrawn and recorded. We will not send you marketing \
             emails from this business again. Security and account emails still reach you.",
        )
        .into_response(),
        _ => refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong recording your request. Please reply to the message and we will \
             stop the mail for you.",
        ),
    }
}

// ── per-person rights (scoped to the caller's own workspace) ────────────────────────────────────

fn caller_tenant(auth: &AuthUser) -> Result<Uuid, (StatusCode, String)> {
    auth.tenant_id
        .parse::<Uuid>()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid tenant".to_string()))
}

fn valid_email(address: &str) -> bool {
    address.contains('@') && address.len() >= 5 && address.len() <= 254
}

/// One row of the consent ledger the operator can produce on demand.
#[derive(Serialize, sqlx::FromRow)]
pub struct ConsentRow {
    pub id: Uuid,
    pub subject: String,
    pub purpose: String,
    pub wording: String,
    pub wording_sha256: String,
    pub decision: String,
    pub context: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// `GET /api/v1/gdpr/consent` — the consent ledger for the caller's workspace. Producing a record
/// that shows the exact wording is the whole point of the feature.
pub async fn list_consent(auth: AuthUser, State(state): State<AppState>) -> Response {
    let Ok(tenant_id) = caller_tenant(&auth) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid tenant");
    };
    match sqlx::query_as::<_, ConsentRow>(
        "SELECT id, subject, purpose, wording, wording_sha256, decision, context, created_at
           FROM consent_records WHERE tenant_id = $1
          ORDER BY created_at DESC LIMIT 500",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => Json(serde_json::json!({ "consent_records": rows })).into_response(),
        Err(e) => {
            tracing::warn!("could not list consent records: {e}");
            refusal(
                StatusCode::INTERNAL_SERVER_ERROR,
                "could not read the consent ledger",
            )
        }
    }
}

/// `POST /api/v1/gdpr/person/export` — one person's data as a downloadable file. Everything that
/// names the address, in one place, so a subject request is answered with a file, not a promise.
pub async fn export_person(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Ok(tenant_id) = caller_tenant(&auth) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid tenant");
    };
    let Some(email) = body.get("email").and_then(|v| v.as_str()).map(str::trim) else {
        return refusal(StatusCode::BAD_REQUEST, "an email address is required");
    };
    if !valid_email(email) {
        return refusal(StatusCode::BAD_REQUEST, "a full email address is required");
    }
    let address = normalise(email);

    let leads: Vec<serde_json::Value> = sqlx::query_as::<_, (Uuid, String, Option<String>, Option<String>, Option<String>, String, serde_json::Value, chrono::DateTime<chrono::Utc>)>(
        "SELECT id, name, email, phone, company, COALESCE(status,''), COALESCE(custom_fields,'{}'::jsonb), created_at::timestamptz
           FROM leads WHERE tenant_id = $1 AND lower(email) = $2 ORDER BY created_at",
    )
    .bind(tenant_id)
    .bind(&address)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(id, name, em, phone, company, status, cf, created)| {
        serde_json::json!({
            "id": id, "name": name, "email": em, "phone": phone, "company": company,
            "status": status, "custom_fields": cf, "created_at": created
        })
    })
    .collect::<Vec<_>>();

    let lead_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM leads WHERE tenant_id = $1 AND lower(email) = $2")
            .bind(tenant_id)
            .bind(&address)
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();

    let mut events: Vec<serde_json::Value> = Vec::new();
    for lid in &lead_ids {
        let rows: Vec<serde_json::Value> = sqlx::query_as::<_, (Uuid, String, Option<String>, chrono::DateTime<chrono::Utc>)>(
            "SELECT id, event_type, source_param, created_at FROM lead_events WHERE lead_id = $1 ORDER BY created_at",
        )
        .bind(lid)
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(id, ty, src, created)| serde_json::json!({"id": id, "lead_id": lid, "type": ty, "source": src, "created_at": created}))
        .collect();
        events.extend(rows);
    }

    let mail: Vec<serde_json::Value> = sqlx::query_as::<_, (String, Option<String>, String, Option<String>, chrono::DateTime<chrono::Utc>)>(
        "SELECT to_email, subject, status, detail, created_at FROM email_send_log
          WHERE tenant_id = $1 AND lower(to_email) = $2 ORDER BY created_at",
    )
    .bind(tenant_id)
    .bind(&address)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(to, subj, status, detail, created)| serde_json::json!({"to": to, "subject": subj, "status": status, "detail": detail, "created_at": created}))
    .collect();

    let consent: Vec<serde_json::Value> = sqlx::query_as::<_, (Uuid, String, String, String, chrono::DateTime<chrono::Utc>)>(
        "SELECT id, purpose, wording, decision, created_at FROM consent_records
          WHERE tenant_id = $1 AND lower(subject) = $2 ORDER BY created_at",
    )
    .bind(tenant_id)
    .bind(&address)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(id, purpose, wording, decision, created)| serde_json::json!({"id": id, "purpose": purpose, "wording": wording, "decision": decision, "created_at": created}))
    .collect();

    let payload = serde_json::json!({
        "subject": address,
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "leads": leads,
        "events": events,
        "emails": mail,
        "consent": consent,
        "note": "This export covers FunnelSwift. Payment invoices are retained by law and are not part of a person's marketing profile."
    });

    let bytes = serde_json::to_vec_pretty(&payload).unwrap_or_default();
    (
        [
            ("content-type", "application/json"),
            (
                "content-disposition",
                &*format!(
                    "attachment; filename=\"export-{}.json\"",
                    &sha256_hex(&address)[..12]
                ),
            ),
        ],
        bytes,
    )
        .into_response()
}

/// `POST /api/v1/gdpr/person/erase` — erase one person's data and return a receipt of what was
/// deleted and what was retained. Invoices are kept (tax law); the receipt says so.
pub async fn erase_person(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let Ok(tenant_id) = caller_tenant(&auth) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid tenant");
    };
    let Some(email) = body.get("email").and_then(|v| v.as_str()).map(str::trim) else {
        return refusal(StatusCode::BAD_REQUEST, "an email address is required");
    };
    if !valid_email(email) {
        return refusal(StatusCode::BAD_REQUEST, "a full email address is required");
    }
    let address = normalise(email);

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::warn!("could not begin erasure transaction: {e}");
            return refusal(StatusCode::INTERNAL_SERVER_ERROR, "could not erase");
        }
    };

    let lead_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM leads WHERE tenant_id = $1 AND lower(email) = $2")
            .bind(tenant_id)
            .bind(&address)
            .fetch_all(&mut *tx)
            .await
            .unwrap_or_default();

    let mut deleted: i64 = 0;
    // lead_events has no FK to leads, so delete explicitly; leads cascade to the rest.
    for lid in &lead_ids {
        if let Ok(r) = sqlx::query("DELETE FROM lead_events WHERE lead_id = $1")
            .bind(lid)
            .execute(&mut *tx)
            .await
        {
            deleted += r.rows_affected() as i64;
        }
    }
    if let Ok(r) = sqlx::query("DELETE FROM leads WHERE tenant_id = $1 AND lower(email) = $2")
        .bind(tenant_id)
        .bind(&address)
        .execute(&mut *tx)
        .await
    {
        deleted += r.rows_affected() as i64;
    }
    if let Ok(r) =
        sqlx::query("DELETE FROM email_send_log WHERE tenant_id = $1 AND lower(to_email) = $2")
            .bind(tenant_id)
            .bind(&address)
            .execute(&mut *tx)
            .await
    {
        deleted += r.rows_affected() as i64;
    }
    if let Ok(r) =
        sqlx::query("DELETE FROM email_suppressions WHERE tenant_id = $1 AND lower(address) = $2")
            .bind(tenant_id)
            .bind(&address)
            .execute(&mut *tx)
            .await
    {
        deleted += r.rows_affected() as i64;
    }
    if let Ok(r) =
        sqlx::query("DELETE FROM consent_records WHERE tenant_id = $1 AND lower(subject) = $2")
            .bind(tenant_id)
            .bind(&address)
            .execute(&mut *tx)
            .await
    {
        deleted += r.rows_affected() as i64;
    }

    let retained = serde_json::json!({
        "invoices": "kept — payment records are a legal retention obligation",
        "support_threads": "kept — a support exchange is a relationship record, not a marketing profile"
    });

    let receipt_id = Uuid::new_v4();
    let receipt_inserted = sqlx::query(
        "INSERT INTO person_erasures (id, tenant_id, subject, subject_hash, rows_deleted, retained)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(receipt_id)
    .bind(tenant_id)
    .bind(&address)
    .bind(sha256_hex(&address))
    .bind(deleted)
    .bind(&retained)
    .execute(&mut *tx)
    .await
    .is_ok();

    match tx.commit().await {
        Ok(()) if receipt_inserted => Json(serde_json::json!({
            "erased": true,
            "subject": address,
            "receipt_id": receipt_id,
            "rows_deleted": deleted,
            "retained": retained
        }))
        .into_response(),
        Ok(()) => refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not write the erasure receipt",
        ),
        Err(e) => {
            tracing::warn!("erasure transaction failed: {e}");
            refusal(StatusCode::INTERNAL_SERVER_ERROR, "could not erase")
        }
    }
}

// ── retention: the default + last applied run ────────────────────────────────────────────────────

/// `GET /api/v1/gdpr/retention` — the number the admin panel shows, plus the last applied run, so
/// "leads are deleted after N months" is a promise with a receipt.
pub async fn get_retention(auth: AuthUser, State(state): State<AppState>) -> Response {
    // Read the global default; any authenticated operator may see it (it is not tenant data).
    if caller_tenant(&auth).is_err() {
        return refusal(StatusCode::BAD_REQUEST, "invalid tenant");
    }
    let months: i64 = sqlx::query_scalar(
        "SELECT COALESCE((value #>> '{}')::bigint, $1) FROM admin_settings WHERE key = 'lead_retention_months'",
    )
    .bind(RETENTION_DEFAULT_MONTHS)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(RETENTION_DEFAULT_MONTHS);

    let last_run = sqlx::query_as::<_, (i32, i64, i32, Option<chrono::DateTime<chrono::Utc>>)>(
        "SELECT months, leads_deleted, tenants_affected, finished_at
           FROM retention_runs ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();

    Json(serde_json::json!({
        "lead_retention_months": months,
        "last_run": last_run.map(|(m, del, ten, finished)| serde_json::json!({
            "months": m, "leads_deleted": del, "tenants_affected": ten, "finished_at": finished
        }))
    }))
    .into_response()
}

/// The authenticated routes this module contributes (consent ledger + per-person rights + retention
/// read). Mounted behind the app's auth guard, so every route is tenant-scoped by the caller.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/gdpr/consent", get(list_consent))
        .route("/api/v1/gdpr/person/export", post(export_person))
        .route("/api/v1/gdpr/person/erase", post(erase_person))
        .route("/api/v1/gdpr/retention", get(get_retention))
}

/// The public route: a one-click, no-login marketing-consent withdrawal. The token IS the credential.
pub fn public_router() -> Router<AppState> {
    Router::new().route(
        "/api/public/consent/withdraw/:token",
        get(withdraw_show).post(withdraw_one_click),
    )
}
