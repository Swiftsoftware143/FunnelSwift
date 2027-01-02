//! Email Template Admin API
//! Manage email templates (welcome, password_reset, purchase_confirmed, etc.)

use axum::{extract::Query, extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

/// The one string a masked secret is replaced with in responses — the SAME marker the tenant
/// settings view answers with (`email_provider::SECRET_MASK`), so the two credential surfaces
/// cannot drift apart.
const MASK: &str = crate::email_provider::SECRET_MASK;

/// True when an incoming value is really the mask, or blank ("leave the stored credential alone").
/// Shared with the tenant settings write path so both surfaces agree what "masked" means.
fn is_masked(v: &str) -> bool {
    crate::email_provider::is_masked(v)
}

/// True when a body — AFTER the masked-secret restore and the `<field>_set` strip — names no key
/// at all, i.e. there is nothing to write (kanban t_e14b4c36). Kept as a named predicate so the
/// "empty document" arm is unit-tested without a database.
fn email_config_body_is_empty(body: &serde_json::Value) -> bool {
    body.as_object().map(|o| o.is_empty()).unwrap_or(true)
}

/// The write arm for the global email config (kanban t_e14b4c36).
///
/// The row is ONE jsonb document (`admin_settings.value`), but this admin surface has no contract
/// that a caller sends every key: a POST of `{}` used to REPLACE the whole document and silently
/// drop `api_url` / `provider` / `from_address` (measured live 2026-10-02, restored from the daily
/// dump). MERGE instead of replace — `stored || incoming`, the jsonb shallow merge in which a key
/// named by the caller wins — so a partial document touches only the keys it names.
/// `jsonb_typeof` keeps a legacy non-object value from turning the merge into an array
/// concatenation; the column is `NOT NULL DEFAULT '{}'` so the guard is belt-and-braces.
///
/// Compile-time literal (gate rule 5d refuses SQL built at run time) and pinned by the unit test
/// below, so a silent revert to `value = $1::jsonb` cannot pass.
const EMAIL_CONFIG_UPSERT_SQL: &str = "\
INSERT INTO admin_settings (key, value, description, updated_at)
VALUES ('email', $1::jsonb, 'Global system email provider (admin-editable)', NOW())
ON CONFLICT (key) DO UPDATE SET
  value = CASE WHEN jsonb_typeof(admin_settings.value) = 'object'
               THEN admin_settings.value || EXCLUDED.value
               ELSE EXCLUDED.value END,
  updated_at = NOW()
RETURNING value";

/// Defence in depth for the platform-wide e-mail surface (kanban t_9cf378bc): every handler in
/// this module is mounted only under `/api/v1/admin/*`, which the router choke point
/// (`auth::global_auth::require_auth`) already refuses for a non-platform-admin token. The
/// check is repeated here so a handler is not authorised merely by being mounted behind that
/// middleware — the same shape ADASwift used in t_d2df1ae1.
fn require_platform_admin(user: &crate::auth::middleware::AuthUser) -> Result<(), AppError> {
    if crate::auth::global_auth::is_platform_admin(&user.role) {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Platform admin role required".to_string(),
        ))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EmailTemplate {
    pub id: Uuid,
    pub template_type: String,
    pub name: String,
    pub subject: String,
    pub body: Option<String>,
    pub html_body: Option<String>,
    pub is_default: bool,
    pub aid: Option<Uuid>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTemplateRequest {
    pub template_type: String,
    pub name: String,
    pub subject: String,
    pub body: Option<String>,
    pub html_body: Option<String>,
    pub is_default: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTemplateRequest {
    /// Editable since kanban t_052b4c7a: the panel's Type select now sends `template_type`, and an
    /// update that silently ignored it would let an admin pick a type and see nothing change.
    pub template_type: Option<String>,
    pub name: Option<String>,
    pub subject: Option<String>,
    pub body: Option<String>,
    pub html_body: Option<String>,
    pub is_default: Option<bool>,
}

/// `idx_email_templates_unique` is a PARTIAL unique index: one `is_default = true` row per
/// `template_type` among the rows with `aid IS NULL`. So `is_default = true` while the type already
/// has a default is a 23505 (500) unless the incumbent is demoted first — do it in the SAME
/// transaction as the write, which is what "one default per type" means for the admin panel's
/// toggle. `keep` excludes the row being updated from its own demotion.
async fn demote_default(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    template_type: &str,
    keep: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE email_templates SET is_default = false, updated_at = NOW() \
         WHERE template_type = $1 AND aid IS NULL AND is_default = true AND ($2::uuid IS NULL OR id <> $2)",
    )
    .bind(template_type)
    .bind(keep)
    .execute(&mut **tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to re-point the default template: {e}")))?;
    Ok(())
}

/// GET /api/v1/admin/email-templates
pub async fn list_templates(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<EmailTemplate>>, AppError> {
    require_platform_admin(&user)?;
    let rows = sqlx::query(
        "SELECT id, template_type, name, subject, body, html_body, is_default, aid, created_at, updated_at FROM email_templates ORDER BY is_default DESC, template_type"
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to fetch templates: {e}")))?;

    let templates = rows
        .iter()
        .map(|r| EmailTemplate {
            id: r.get("id"),
            template_type: r.get("template_type"),
            name: r.get("name"),
            subject: r.get("subject"),
            body: r.get("body"),
            html_body: r.get("html_body"),
            is_default: r.get("is_default"),
            aid: r.get("aid"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect();

    Ok(Json(templates))
}

/// POST /api/v1/admin/email-templates
pub async fn create_template(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    Json(req): Json<CreateTemplateRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), AppError> {
    require_platform_admin(&user)?;
    let id = Uuid::new_v4();
    let is_default = req.is_default.unwrap_or(false);

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to create template: {e}")))?;

    if is_default {
        demote_default(&mut tx, &req.template_type, None).await?;
    }

    // A template body is pasted HTML/text, so newlines and tabs stay — but a NUL byte is not
    // storable in any of these columns and answered a raw 500 with the operator's edit lost.
    // Scrubbed rather than refused: the byte is invisible, and the rest is still what they wrote.
    let name = crate::security::lead_fields::strip_nul(&req.name);
    let subject = crate::security::lead_fields::strip_nul(&req.subject);
    let body = req
        .body
        .as_deref()
        .map(crate::security::lead_fields::strip_nul);
    let html_body = req
        .html_body
        .as_deref()
        .map(crate::security::lead_fields::strip_nul);

    sqlx::query(
        "INSERT INTO email_templates (id, template_type, name, subject, body, html_body, is_default) VALUES ($1, $2, $3, $4, $5, $6, $7)"
    )
    .bind(id)
    .bind(&req.template_type)
    .bind(&name)
    .bind(&subject)
    .bind(body)
    .bind(html_body)
    .bind(is_default)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to create template: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to create template: {e}")))?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({"id": id, "status": "created"})),
    ))
}

/// PUT /api/v1/admin/email-templates/:id
pub async fn update_template(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    Json(req): Json<UpdateTemplateRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    let existing = sqlx::query(
        "SELECT template_type, name, subject, body, html_body, is_default FROM email_templates WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| AppError::Internal(format!("DB error: {e}")))?
    .ok_or_else(|| AppError::NotFound("Template not found".into()))?;

    let template_type: String = req
        .template_type
        .unwrap_or_else(|| existing.get("template_type"));
    // Same rule as the create door: an invisible byte is scrubbed, the rest of the edit is kept.
    let strip = crate::security::lead_fields::strip_nul;
    let name = strip(&req.name.unwrap_or_else(|| existing.get("name")));
    let subject = strip(&req.subject.unwrap_or_else(|| existing.get("subject")));
    let body: Option<String> = match req.body {
        Some(b) => Some(strip(&b)),
        None => existing.get("body"),
    };
    let html_body: Option<String> = match req.html_body {
        Some(h) => Some(strip(&h)),
        None => existing.get("html_body"),
    };
    let is_default: bool = req.is_default.unwrap_or_else(|| existing.get("is_default"));

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update template: {e}")))?;

    if is_default {
        demote_default(&mut tx, &template_type, Some(id)).await?;
    }

    sqlx::query("UPDATE email_templates SET template_type=$1, name=$2, subject=$3, body=$4, html_body=$5, is_default=$6, updated_at=NOW() WHERE id=$7")
        .bind(&template_type)
        .bind(&name)
        .bind(&subject)
        .bind(&body)
        .bind(&html_body)
        .bind(is_default)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update template: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update template: {e}")))?;

    Ok(Json(serde_json::json!({"id": id, "status": "updated"})))
}

/// DELETE /api/v1/admin/email-templates/:id
pub async fn delete_template(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    sqlx::query("DELETE FROM email_templates WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to delete template: {e}")))?;

    Ok(Json(serde_json::json!({"id": id, "status": "deleted"})))
}

/// GET /api/v1/admin/email-templates/:id
pub async fn get_template(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<Json<EmailTemplate>, AppError> {
    require_platform_admin(&user)?;
    let r = sqlx::query(
        "SELECT id, template_type, name, subject, body, html_body, is_default, aid, created_at, updated_at FROM email_templates WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| AppError::Internal(format!("DB error: {e}")))?
    .ok_or_else(|| AppError::NotFound("Template not found".into()))?;

    Ok(Json(EmailTemplate {
        id: r.get("id"),
        template_type: r.get("template_type"),
        name: r.get("name"),
        subject: r.get("subject"),
        body: r.get("body"),
        html_body: r.get("html_body"),
        is_default: r.get("is_default"),
        aid: r.get("aid"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }))
}

/// GET /api/v1/admin/email-templates/types
///
/// The types the senders can actually reach, each with the merge fields that sender binds
/// (`src/email.rs`). This list is the panel's Type select, so a type absent from it cannot be
/// chosen and its copy cannot be edited. Before kanban t_2f9a6576 the list held the two types no
/// sender in this app ever reaches (`welcome`, `purchase_confirmed`) and omitted `credentials` —
/// the mail that carries the generated password on every signup and every admin-created user.
///
/// `welcome` / `purchase_confirmed` stay listed (their rows exist and are editable) but their
/// description says plainly that nothing sends them, rather than implying mail that never goes out.
///
/// `brand_name` / `logo_url` (kanban t_c06a32eb) are advertised for EVERY type because the render
/// funnel binds them on every send: the recipient's account sets its branding in the tenant console
/// (Settings -> Email branding) and `crate::email::render_template` adds the header block whether or
/// not the copy mentions the fields. An account with no branding renders the app's own name and an
/// empty logo URL, so `{{brand_name}}` still never reaches a recipient literally.
pub async fn list_template_types(
    user: crate::auth::middleware::AuthUser,
) -> Result<Json<Vec<serde_json::Value>>, AppError> {
    require_platform_admin(&user)?;
    Ok(Json(vec![
        serde_json::json!({"type": "credentials", "description": "Sent when an account is created (signup, or an admin adds a user) — carries the generated first password", "merge_fields": ["name", "email", "password", "login_url", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "password_reset", "description": "Sent when a user requests a password reset — carries the reset code", "merge_fields": ["name", "token", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "welcome", "description": "Stored only — no sender in this app reaches it; signup sends `credentials`", "merge_fields": ["name", "email", "login_url", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "purchase_confirmed", "description": "Stored only — no sender in this app (there is no in-app checkout)", "merge_fields": ["name", "plan_name", "login_url", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "plan_request_update", "description": "Sent when the operator answers a customer's plan request — carries the new state and the operator's note", "merge_fields": ["name", "plan_name", "status_word", "reply", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "plan_request_received", "description": "Sent the moment a customer files a plan request — acknowledges the ask and says nothing has been charged", "merge_fields": ["name", "plan_name", "note", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "support_reply", "description": "Sent when the operator answers a support request — carries the customer's own subject and the operator's answer", "merge_fields": ["name", "subject_line", "status_word", "reply", "app_name", "brand_name", "logo_url"]}),
        // THE KEYS ADDED LATER (kanban t_63c65a5c). Every one of these has a sender AND an inline
        // arm, but the list above had drifted and offered none of them, so an operator could not
        // give any of these messages a stored row — including the 50/75/99 storage reminder, the
        // one whose wording an owner most often wants softened.
        serde_json::json!({"type": "plan_changed", "description": "Sent when the operator moves a workspace onto a plan by hand — names the plan and says nothing was charged", "merge_fields": ["name", "plan_name", "app_url", "login_url", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "email_change", "description": "Sent when a user asks to change their sign-in address — carries the one-shot confirmation link and the new address", "merge_fields": ["name", "new_email", "link", "token", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "branding_preview", "description": "Sent to the operator's own address as a live preview of the account's email branding", "merge_fields": ["name", "email", "logo_is_own", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "account_closed", "description": "Sent to the customer the moment they close their own account — confirms the closure and that every session and key on it has ended", "merge_fields": ["name", "workspace", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "new_lead", "description": "Sent to the workspace owner when a visitor fills in one of their public funnels", "merge_fields": ["name", "lead_name", "lead_email", "lead_phone", "funnel_name", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "lead_cap_notice", "description": "Sent when a public form is stopped by the plan's allowance — says nothing is broken and how to raise the allowance", "merge_fields": ["name", "plan_name", "noun", "app_name", "brand_name", "logo_url"]}),
        serde_json::json!({"type": "storage_warning", "description": "Sent at 50%, 75% and 99% of the inbox's storage allowance — at most one per level per month", "merge_fields": ["name", "threshold", "percent", "used", "quota", "mail_used", "files_used", "inbox_url", "plans_url", "retention", "retention_days", "app_name", "brand_name", "logo_url"]}),
    ]))
}

/// GET /api/v1/admin/email-config — global (system mail) provider config, secrets masked.
/// DB-backed: nothing here reads the process environment.
///
/// Admin-gated in-handler as well as at the router choke point (kanban t_9cf378bc): the
/// handler must not be reachable merely because it is mounted behind the auth middleware.
/// `GET /api/v1/admin/email-log` — the last 50 transactional sends this installation attempted.
///
/// The Email Provider panel's "last email" line answers only the most recent attempt; this is the
/// history beside it, so a credentials mail that was refused at signup is still visible after later
/// mail succeeded. `withheld` rows are reserved/harness recipients that were never attempted.
///
/// THOSE ROWS ARE NOT IN THE LIST (2026-10-23). The fleet's own probe signups write a `withheld` row
/// per run, so the tail was 48/50 harness addresses when measured live on this app and 50/50 on
/// ADASwift — the list could not answer the question its own comment says it exists for ("did that
/// customer ever get their password?"), because real attempts had been pushed out of the window by
/// rows that were never sends. The tail now lists only attempts that went to a real address; the
/// harness rows are still counted in `summary.withheld` (last 7 days), so nothing is silently dropped.
pub async fn email_log(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT to_email, subject, status, detail, created_at FROM email_send_log \
         WHERE status <> 'withheld' OR detail LIKE '%do-not-mail list%' \
         ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let sends: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "to": r.get::<String, _>("to_email"),
                "subject": r.get::<Option<String>, _>("subject"),
                "status": r.get::<String, _>("status"),
                "detail": r.get::<Option<String>, _>("detail"),
                "at": r
                    .get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .to_rfc3339(),
            })
        })
        .collect();
    // THE WINDOW, NOT JUST THE TAIL (2026-10-21). The list above answers "what happened to the last
    // 50 attempts"; it cannot answer "has ANY customer mail been refused this week", because a
    // refusal older than the last 50 sends has scrolled out of it. That is the question an operator
    // asks before trusting the signup path, so it is counted here rather than left to be inferred
    // from a list. `withheld` is separated from `refused` on purpose: a reserved/harness recipient
    // was never attempted and is not a delivery failure.
    let counts = sqlx::query(
        "SELECT status, COUNT(*)::bigint AS n, \
                COUNT(*) FILTER (WHERE COALESCE(detail, '') LIKE '%do-not-mail list%')::bigint AS opt_out \
           FROM email_send_log \
          WHERE created_at > NOW() - INTERVAL '7 days' GROUP BY status",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let mut sent: i64 = 0;
    let mut withheld: i64 = 0;
    let mut refused: i64 = 0;
    // A CUSTOMER'S OPT-OUT IS NOT A TEST ADDRESS (2026-11-22). Every `withheld` row used to be
    // reported as "not sent (reserved/test addresses)", which is a lie the moment the do-not-mail
    // gate holds a real customer's notice: the panel then tells the operator a person who asked us
    // to stop was a probe, and nobody can see WHO stopped. The gate writes its reason into `detail`
    // ("… do-not-mail list (<reason>) …"), so those rows are counted apart and listed (the query
    // above keeps them) instead of being lumped with the probes.
    let mut opt_out: i64 = 0;
    for r in counts.iter() {
        let status: String = r.get("status");
        let n: i64 = r.get("n");
        let o: i64 = r.get("opt_out");
        match status.as_str() {
            "sent" => sent += n,
            "withheld" => {
                withheld += n - o;
                opt_out += o;
            }
            _ => refused += n,
        }
    }
    // The most recent REFUSAL anywhere in the window, so a failure the tail no longer shows still
    // names its recipient and reason. `null` means nothing was refused.
    let last_refused = sqlx::query(
        "SELECT to_email, subject, detail, created_at FROM email_send_log \
         WHERE status NOT IN ('sent', 'withheld') AND created_at > NOW() - INTERVAL '7 days' \
         ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None)
    .map(|r| {
        serde_json::json!({
            "to": r.get::<String, _>("to_email"),
            "subject": r.get::<Option<String>, _>("subject"),
            "detail": r.get::<Option<String>, _>("detail"),
            "at": r
                .get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .to_rfc3339(),
        })
    });
    Ok(Json(serde_json::json!({
        "sends": sends,
        "summary": {
            "window_days": 7,
            "sent": sent,
            "withheld": withheld,
            "opt_out": opt_out,
            "refused": refused,
            "last_refused": last_refused,
        }
    })))
}

pub async fn get_email_config(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM admin_settings WHERE key = 'email'")
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);

    let cfg = value
        .as_ref()
        .map(|v| crate::email_provider::EmailConfig::from_json(v, "smtp"));

    // At-rest posture of the stored credential (the rule CoreSwift's panel set, kanban t_d1fcda7e):
    // read from the STORED row before it is masked below, because the masked document can no longer
    // answer it. `configured` says the send path has a credential; this says whether the DATABASE
    // holds it encrypted. They differ only between a write made outside the panel (a restored dump, a
    // manual write, a rotation tool) and the next start, whose boot backfill seals the row.
    let credential_present = value
        .as_ref()
        .map(crate::email_provider::stored_credential_present)
        .unwrap_or(false);
    let sealed = value
        .as_ref()
        .map(crate::email_provider::stored_credential_sealed)
        .unwrap_or(false);

    let mut out = value.unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = out.as_object_mut() {
        // Mask EVERY credential field the crypto vocabulary seals (kanban t_b040a78e item 1). The
        // list used to be two hardcoded names, so a row carrying the legacy SMTP-password aliases
        // (`password` / `pass`, which `EmailConfig::from_json` reads) shipped its CIPHERTEXT to the
        // panel — the seal vocabulary and the reader/masker vocabulary have to be the same one.
        // A field the row does not carry is left alone rather than answered with a marker for a
        // field that is not there, so this surface stays the shape the stored config has.
        //
        // `set` is read from the STORED field, not from an opened value: this route deliberately
        // does not decrypt (the mask is a fixed string, so nothing leaks either way) and reporting
        // a row this deployment cannot open as "not set" would let a subsequent save overwrite the
        // credential with an empty string. The tenant surface, which does open, reports it unset.
        for field in crate::email_provider::CONFIG_SECRET_FIELDS {
            if !obj.contains_key(field) {
                continue;
            }
            let set = obj
                .get(field)
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            obj.insert(
                field.to_string(),
                serde_json::json!(if set { MASK } else { "" }),
            );
            obj.insert(format!("{}_set", field), serde_json::json!(set));
        }
    }

    // The LAST transactional send this installation attempted, as recorded by the one send funnel
    // (`src/email.rs::record_last_send`). Read here so the operator's own panel reports whether the
    // most recent real customer mail — a signup's credentials mail, a password reset — was accepted
    // by the provider or refused, instead of that fact living only in the tracing log.
    let last_send: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM admin_settings WHERE key = 'email_last_send'")
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);

    Ok(Json(serde_json::json!({
        "config": out,
        "configured": cfg.as_ref().map(|c| c.is_configured()).unwrap_or(false),
        "credential_present": credential_present,
        "sealed": sealed,
        "provider": cfg.as_ref().map(|c| c.provider.clone()).unwrap_or_default(),
        "providers": crate::email_provider::available(),
        "last_send": last_send,
    })))
}

/// POST /api/v1/admin/email-config — save the global system-mail provider.
/// A masked secret coming back from the UI never overwrites the stored one.
pub async fn update_email_config(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    Json(mut body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    let existing: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM admin_settings WHERE key = 'email'")
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);
    let existing = existing.unwrap_or_else(|| serde_json::json!({}));

    let obj = body
        .as_object_mut()
        .ok_or_else(|| AppError::BadRequest("Expected a JSON object".to_string()))?;

    // The SAME vocabulary seals, masks and restores (kanban t_b040a78e item 1): a masked field
    // coming back from the panel keeps the stored credential whatever it is named — including the
    // legacy `password` / `pass` aliases — and the `<field>_set` markers that `get_email_config`
    // answers with are UI scaffolding, not config, so they are stripped before the row is stored.
    //
    // Only a field the caller actually NAMED is restored (kanban t_e14b4c36). Now that the write is
    // a merge, a field the caller did not name is preserved by the database anyway; restoring it
    // into the body was what made a `{}` document look non-empty and slip past the "nothing to
    // update" refusal below — the exact body that used to delete the sibling keys.
    for secret in crate::email_provider::CONFIG_SECRET_FIELDS {
        if !obj.contains_key(secret) {
            continue;
        }
        let incoming = obj.get(secret).and_then(|v| v.as_str()).unwrap_or("");
        if is_masked(incoming) {
            let kept = existing
                .get(secret)
                .cloned()
                .unwrap_or(serde_json::json!(""));
            obj.insert(secret.to_string(), kept);
        }
    }
    for field in crate::email_provider::CONFIG_SECRET_FIELDS {
        obj.remove(&format!("{}_set", field));
    }

    // An empty document is not a write. Before kanban t_e14b4c36 a `{}` body answered 200 and
    // replaced the row (deleting every sibling key); now the merge would make it a no-op, so it is
    // refused instead of reported as a successful save.
    if email_config_body_is_empty(&body) {
        return Err(AppError::BadRequest(
            "Nothing to update: the request body carried no email-config keys.".to_string(),
        ));
    }

    if let Some(p) = body.get("provider").and_then(|v| v.as_str()) {
        let valid = crate::email_provider::available()
            .iter()
            .any(|v| v.get("value").and_then(|x| x.as_str()) == Some(p));
        if !valid {
            return Err(AppError::BadRequest(format!(
                "Unknown email provider '{p}'. Choose one of the values served by GET /api/v1/admin/email-config."
            )));
        }
    }

    // The credential must be SEALED before it reaches the database (kanban t_a794cb09). This row
    // is where the fleet-wide Mailgun private key lives, and it used to be written in the clear,
    // so a dump or a read-only psql handed out a working key.
    crate::email_provider::seal_config_secrets(&state.pool, &mut body)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to seal email credentials: {e}")))?;

    // MERGE into the stored document, never replace it (kanban t_e14b4c36): the literal below is
    // `stored || incoming`, so a partial body touches only the keys it names.
    let stored: serde_json::Value = sqlx::query_scalar(EMAIL_CONFIG_UPSERT_SQL)
        .bind(&body)
        .fetch_one(&state.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to save email config: {e}")))?;

    Ok(Json(serde_json::json!({
        "success": true,
        // The provider ACTUALLY stored, read back from the merged row: a partial body that names no
        // provider must not answer `null` while the row still carries one.
        "provider": stored
            .get("provider")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    })))
}

/// Optional explicit recipient for the "Send test email" button: `POST …/test?to=<addr>`.
///
/// When `to` is absent the test goes to the signed-in admin's own address — the button's original
/// behaviour, unchanged. Added 2026-10-10 (test-mail-hygiene): an automated fleet probe MUST be able
/// to aim the test at a disposable mailbox, because otherwise every probe run mails whatever inbox
/// the signed-in admin owns (the class that flooded the owner ~270 times).
#[derive(Deserialize)]
pub struct TestRecipient {
    pub to: Option<String>,
}

/// POST /api/v1/admin/email-config/test — send a real message and return the
/// provider's true response (used by the "Send test email" button).
pub async fn test_email_config(
    State(state): State<AppState>,
    Query(q): Query<TestRecipient>,
    user: crate::auth::middleware::AuthUser,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    let Some(cfg) = crate::email_provider::resolve(&state.pool, None).await else {
        return Ok(Json(serde_json::json!({
            "success": false,
            "detail": "Global email provider not configured — save provider + credentials first."
        })));
    };

    // A test press must NEVER guess a recipient (test-mail-hygiene). This arm used to fall back to a
    // hardcoded owner address, so a press from a session carrying no email mailed the owner directly.
    // Refuse and name the two ways to give it one.
    let to = match q.to.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => explicit.to_string(),
        None if user.email.trim().is_empty() => {
            return Ok(Json(serde_json::json!({
                "success": false,
                "detail": "No recipient: this session carries no email address. Pass ?to=<address> (a test inbox), or sign in with an account that has one — this route will not guess an address."
            })));
        }
        None => user.email.clone(),
    };

    // The same support footer every transactional send carries (kanban t_f1931c05). An admin
    // clicking "Send test email" must see exactly what a customer's mail carries, so this body
    // goes through the ONE footer helper rather than a second, quietly drifting copy of the
    // wording. Before this, the test route bypassed `render_template` (where the footer is
    // applied) and its mail carried no support address at all.
    let (body, _) = crate::email::with_support_footer(
        Some("This is a test of the FunnelSwift system email provider.\n\nIf you received it, sending works.\n\n- FunnelSwift".to_string()),
        None,
    );

    // ConsentLayer (kanban t_d6c7cf6b): the two checks — before queueing and again just before
    // sending — apply to this sender too; nothing leaves without a check (fail closed).
    for point in [
        crate::consent_check::Point::Queue,
        crate::consent_check::Point::Send,
    ] {
        if let Some(reason) =
            crate::consent_check::gate_email(&state.pool, None, &to, "email_test", point)
                .await
                .block_reason
        {
            crate::email::record_withheld(
                &state.pool,
                "system email test",
                &to,
                &format!("ConsentLayer: {reason}"),
            )
            .await;
            return Ok(Json(serde_json::json!({
                "success": false,
                "withheld": true,
                "provider": cfg.provider,
                "to": to,
                "detail": format!("withheld by the ConsentLayer check ({}): {reason}", point.as_str())
            })));
        }
    }

    let outcome = crate::email_provider::deliver(
        &cfg,
        &to,
        "FunnelSwift System Email Test",
        body.as_deref().unwrap_or_default(),
        None,
        None,
    )
    .await;

    // Record the press on the SAME panel-visible line a real customer mail writes, and record a
    // withheld recipient as the non-send it is: `deliver` answers Ok(()) for a reserved/harness
    // address because it deliberately attempts nothing, and answering "accepted the message" for it
    // was the misreport (2026-10-14, same class fixed on ADASwift and MissedCall the same day).
    match (&outcome, crate::security::probe_addr::harness_domain(&to)) {
        (Ok(()), Some(domain)) => {
            crate::email::record_withheld(
                &state.pool,
                "system email test",
                &to,
                &format!("'{domain}' is a fleet-harness / reserved address"),
            )
            .await;
        }
        (Ok(()), None) => {
            crate::email::record_last_send(
                &state.pool,
                &to,
                "FunnelSwift System Email Test",
                true,
                "",
            )
            .await;
        }
        (Err(e), _) => {
            crate::email::record_last_send(
                &state.pool,
                &to,
                "FunnelSwift System Email Test",
                false,
                e,
            )
            .await;
        }
    }

    match outcome {
        Ok(()) if crate::security::probe_addr::harness_domain(&to).is_some() => {
            Ok(Json(serde_json::json!({
                "success": false,
                "withheld": true,
                "provider": cfg.provider,
                "to": to,
                "detail": "withheld: the recipient is a reserved/fleet-harness address, so nothing was sent (no provider request)"
            })))
        }
        Ok(()) => Ok(Json(serde_json::json!({
            "success": true,
            "provider": cfg.provider,
            "to": to,
            "detail": format!("{} accepted the message", cfg.provider)
        }))),
        Err(e) => Ok(Json(serde_json::json!({
            "success": false,
            "provider": cfg.provider,
            "to": to,
            "detail": e
        }))),
    }
}

/// POST /api/v1/admin/email-log/send-reset — the operator's "this customer never got in" action.
///
/// The send history (`GET /api/v1/admin/email-log`) answers *what left the box*; it cannot help the
/// person on the phone who never received the credentials mail. Before this arm the only remedy an
/// operator had was telling the customer to use "forgot password" — which a customer who receives
/// no mail from this app cannot complete either. This mints a fresh one-hour reset token for the
/// account behind the address the operator clicked and sends the app's own `password_reset`
/// template through the same sender the public flow uses, so branding, templates and the
/// reserved-address withhold all behave identically (a `.invalid`/harness address is recorded as
/// withheld and never attempted).
///
/// Body: `{"email": "<address>"}`. Every arm that is not a server fault answers 200 with a plain
/// sentence; `sent` is true only when the provider hand-off actually happened.
#[derive(Debug, Deserialize)]
pub struct AdminSendResetRequest {
    pub email: String,
}

pub async fn admin_send_reset(
    user: crate::auth::middleware::AuthUser,
    State(state): State<AppState>,
    body: Result<Json<AdminSendResetRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_platform_admin(&user)?;
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    let key = crate::security::email_addr::lookup_key(&req.email);
    let found = sqlx::query(
        "SELECT id, tenant_id, email, name, role FROM users \
         WHERE lower(email) = $1 AND is_active = true",
    )
    .bind(&key)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = found else {
        return Ok(Json(serde_json::json!({
            "sent": false,
            "reason": "no_account",
            "message": "No active account uses that address, so there is nobody to send sign-in help to.",
        })));
    };
    let target_id: Uuid = row.get("id");
    let tenant_id: Uuid = row.get("tenant_id");
    let target_email: String = row.get("email");
    let target_name: String = row.get("name");
    let target_role: String = row.get("role");

    if !crate::handlers::tenant_handler::workspace_access_allowed(
        &state.pool,
        tenant_id,
        &target_role,
    )
    .await?
    {
        return Ok(Json(serde_json::json!({
            "sent": false,
            "reason": "workspace_retired",
            "message": "That workspace is retired, so no new sign-in help is issued. Reactivate the workspace first.",
        })));
    }

    let token = Uuid::new_v4().to_string();
    let expires_at = Utc::now() + chrono::Duration::hours(1);
    sqlx::query("UPDATE password_resets SET used = true WHERE user_id = $1 AND used = false")
        .bind(target_id)
        .execute(&state.pool)
        .await
        .ok();
    sqlx::query("INSERT INTO password_resets (tenant_id, user_id, token, expires_at) VALUES ((SELECT tenant_id FROM users WHERE id = $1), $1, $2, $3)")
        .bind(target_id)
        .bind(crate::security::reset_token::hash(&token))
        .bind(expires_at)
        .execute(&state.pool)
        .await?;

    if let Some(domain) = crate::security::probe_addr::harness_domain(&target_email) {
        crate::email::record_withheld(
            &state.pool,
            "password reset email",
            &target_email,
            &format!("'{domain}' is a fleet-harness / reserved address"),
        )
        .await;
        return Ok(Json(serde_json::json!({
            "sent": false,
            "withheld": true,
            "reason": "reserved_address",
            "message": format!("'{domain}' is a reserved test address, so nothing was sent. The reset code was still issued."),
        })));
    }

    match crate::email::send_reset_email_outcome(
        &state.pool,
        tenant_id,
        &target_email,
        &token,
        &target_name,
    )
    .await
    {
        Ok(crate::email::SendOutcome::Queued) => Ok(Json(serde_json::json!({
            "sent": true,
            "message": format!("A one-hour reset link is on its way to {target_email}."),
        }))),
        // The funnel deliberately withheld this message (2026-11-22): the address is on the
        // workspace's do-not-mail list — an opt-out, or a hard bounce / spam complaint, which stops
        // every class — so no provider request was made. Answering `sent: true` here told an
        // operator on the phone that a link was on its way to a mailbox that will never receive it.
        Ok(crate::email::SendOutcome::Withheld { code, reason }) => Ok(Json(serde_json::json!({
            "sent": false,
            "withheld": true,
            "reason": code,
            "message": format!(
                "Nothing was sent: {reason}. Clear that on this workspace's do-not-mail list and try again, or give the customer sign-in help another way."
            ),
        }))),
        Err(e) => Ok(Json(serde_json::json!({
            "sent": false,
            "reason": "send_failed",
            "message": format!(
                "The provider refused the message: {}",
                e.chars().take(200).collect::<String>()
            ),
        }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// kanban t_e14b4c36 — the write arm must MERGE into the stored document, never replace it.
    ///
    /// The live defect (a POST of `{}` deleting `api_url` / `provider` / `from_address` from the
    /// platform's only mail config) came back because the literal was `value = $1::jsonb`: whatever
    /// the caller sent BECAME the row. This pins the semantics so a silent revert cannot pass.
    #[test]
    fn email_config_upsert_merges_the_stored_document() {
        let sql = EMAIL_CONFIG_UPSERT_SQL;
        assert!(
            sql.contains("admin_settings.value || EXCLUDED.value"),
            "the UPSERT no longer merges the stored document — a partial body would DELETE every \
             sibling key: {sql}"
        );
        assert!(
            !sql.contains("value = $1::jsonb"),
            "the UPSERT replaces the whole document again: {sql}"
        );
        assert!(
            sql.contains("jsonb_typeof(admin_settings.value) = 'object'"),
            "the merge lost its object guard — a non-object row would concatenate into an array: {sql}"
        );
        assert!(sql.contains("RETURNING value"));
    }

    /// The other half of the same defect: an empty document must not be reported as a successful
    /// save. `{}` and a body carrying only the panel's `<field>_set` scaffolding (stripped before
    /// this predicate sees it) both name nothing.
    #[test]
    fn empty_document_is_not_a_write() {
        assert!(email_config_body_is_empty(&serde_json::json!({})));
        assert!(email_config_body_is_empty(&serde_json::json!(null)));
        assert!(!email_config_body_is_empty(
            &serde_json::json!({ "from_name": "FunnelSwift" })
        ));
        assert!(!email_config_body_is_empty(
            &serde_json::json!({ "provider": "mailgun" })
        ));
    }
}
