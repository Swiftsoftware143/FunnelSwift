use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::models::setting::*;
use crate::state::AppState;
use sqlx::Row;

pub async fn get_settings(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<TenantSetting>>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let mut settings =
        sqlx::query_as::<_, TenantSetting>("SELECT * FROM tenant_settings WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_all(&state.pool)
            .await?;

    // A tenant mail-config row is CIPHERTEXT at rest, so the tenant's own view must render a mask
    // computed from the OPENED value (kanban t_b040a78e). Left raw, `SELECT *` ships the `enc:v1:`
    // envelope to the console — and a mask derived from the ciphertext is itself the defect. Only
    // the three keys `resolve` reads are touched; every other setting (lead_stages, subdomain, …)
    // passes through untouched.
    for setting in settings.iter_mut() {
        if crate::email_provider::TENANT_CONFIG_KEYS.contains(&setting.key.as_str()) {
            setting.value =
                crate::email_provider::open_and_mask_config_secrets(&state.pool, &setting.value)
                    .await;
        }
    }

    // A branding `logo_url` is a POINTER into `tenant_logos`, and the console renders it as the
    // brand thumbnail while every sender embeds it in the mail header. The pointer and the row are
    // written by different paths, so a row removed on its own (restore, hand-run DELETE, residue
    // sweep) would otherwise leave a broken image in both places. Same invariant
    // `crate::branding::load` holds for the senders.
    let points_at_logo = settings.iter().any(|s| {
        s.key == crate::branding::SETTINGS_KEY
            && s.value
                .get("logo_url")
                .and_then(|v| v.as_str())
                .map(|u| !u.trim().is_empty())
                .unwrap_or(false)
    });
    if points_at_logo && !crate::branding::logo_exists(&state.pool, tenant_id).await {
        for setting in settings
            .iter_mut()
            .filter(|s| s.key == crate::branding::SETTINGS_KEY)
        {
            if let Some(obj) = setting.value.as_object_mut() {
                obj.insert("logo_url".to_string(), json!(""));
            }
        }
    }

    Ok(Json(settings))
}

pub async fn update_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<UpdateSettingsRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // This route takes an ARBITRARY `{key, value}`, so a tenant can write the three keys
    // `email_provider::resolve` reads for it (`email_config` / `mailgun_config` / `smtp_config`),
    // and those carry a provider credential. Seal them before they reach the row (kanban
    // t_b040a78e): left raw, a dump, a backup or a read-only psql yields a working provider key.
    // A masked credential coming back from the tenant's own view restores the STORED (already
    // sealed) value instead of storing the mask as the credential.
    // A control character in a settings VALUE or KEY is invisible and unstorable: Postgres refuses
    // a NUL inside a jsonb string (`unsupported Unicode escape sequence`) and inside a text key
    // (`invalid byte sequence for encoding "UTF8": 0x00`), and this door answered a raw 500
    // `{"error":"Database error"}` with the customer's save lost (measured live 2026-11-26: PUT
    // /api/v1/settings {"key":"company_name","value":"ACME\u0000Corp"} -> 500). Same house rule as
    // the rest of the app: free text is SCRUBBED, everything typed survives, because the byte is
    // invisible and there is nothing to point at.
    let mut value = crate::security::lead_fields::strip_nul_json(&req.value);
    let key = crate::security::lead_fields::strip_nul(&req.key);
    if crate::email_provider::TENANT_CONFIG_KEYS.contains(&key.as_str()) {
        // Refuse a document the send path could only misread (kanban t_7ac7ceb5). This runs BEFORE
        // the row is touched, so a rejected save stores nothing — the same discipline the API uses
        // for a provider key nothing can read.
        crate::email_provider::validate_config_document(&value).map_err(AppError::BadRequest)?;
        let stored: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2",
        )
        .bind(tenant_id)
        .bind(&key)
        .fetch_optional(&state.pool)
        .await?;
        crate::email_provider::restore_masked_config_secrets(&mut value, stored.as_ref());
        crate::email_provider::seal_config_secrets(&state.pool, &mut value)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to seal email credentials: {e}")))?;
    }

    // Email branding (kanban t_c06a32eb). The document has two owners: `brand_name` /
    // `brand_color` are written HERE (and validated here), while `logo_url` belongs to the logo
    // endpoints. A panel echo that omits `logo_url` must not un-reference a logo that is still
    // stored, so an omitted key INHERITS the stored value; an explicit "" (= "no logo") is kept.
    if key == crate::branding::SETTINGS_KEY {
        crate::branding::validate_value(&value).map_err(AppError::BadRequest)?;
        if let Some(obj) = value.as_object_mut() {
            if !obj.contains_key("logo_url") {
                let stored_logo: Option<String> = sqlx::query_scalar(
                    "SELECT value->>'logo_url' FROM tenant_settings WHERE tenant_id = $1 AND key = $2",
                )
                .bind(tenant_id)
                .bind(crate::branding::SETTINGS_KEY)
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten();
                // A stored pointer whose `tenant_logos` row is gone is NOT inherited: inheriting it
                // would re-save a dead URL that answers 404 in every mail. Same invariant the
                // settings read and `branding::load` hold.
                let inherited = match stored_logo {
                    Some(u) if !u.trim().is_empty() => {
                        if crate::branding::logo_exists(&state.pool, tenant_id).await {
                            u
                        } else {
                            String::new()
                        }
                    }
                    other => other.unwrap_or_default(),
                };
                obj.insert("logo_url".to_string(), serde_json::Value::String(inherited));
            }
        }
    }

    // A tenant's card subdomain has exactly ONE set of rules, and they live in
    // `kinetic_handler::normalize_subdomain` (length, charset, the reserved-hostname list, and
    // uniqueness). This generic `{key, value}` door used to write whatever the client sent —
    // measured 2026-10-25 it answered `200 {"message":"Setting updated"}` for `www` (a reserved
    // infrastructure hostname) and for the 2-character placeholder `ss`, while the Kinetic Cards
    // door refused both. Two writers, one rule: validate here with the same function, and store
    // the NORMALISED value so a mixed-case or padded input cannot create a second spelling of a
    // claim that already exists.
    if key == "subdomain" {
        let normalized = super::kinetic_handler::normalize_subdomain(
            &state.pool,
            tenant_id,
            value.as_str().unwrap_or(""),
        )
        .await?;
        value = serde_json::Value::String(normalized);
    }

    // CoreSwift lead sync (kanban t_934b3a07). Every capture door reads this switch, so a document
    // it cannot interpret must never be stored: a list id the hub cannot parse would silently put
    // the workspace's leads OUTSIDE the list it chose, and "on" with no credential would put every
    // capture straight into "skipped" without anyone noticing.
    if key == crate::coreswift::SYNC_SETTINGS_KEY {
        let Some(obj) = value.as_object() else {
            return Err(AppError::BadRequest(
                "coreswift_sync must be an object such as {\"enabled\": true, \"list_id\": \"<hub list id>\", \"tags\": [\"vip\"]}".into(),
            ));
        };
        if obj.get("enabled").and_then(|v| v.as_bool()).is_none() {
            return Err(AppError::BadRequest(
                "coreswift_sync: `enabled` must be true or false".into(),
            ));
        }
        // Same arm as `PUT /api/v1/integrations/coreswift/sync`: "" (the picker's "No list") means
        // none, a non-uuid string is refused. One reader (`coreswift::parse_list_id`) so the two
        // write doors cannot disagree about what a valid document is.
        if let Err(reason) = crate::coreswift::parse_list_id(obj.get("list_id")) {
            return Err(AppError::BadRequest(reason));
        }
        if let Some(tags) = obj.get("tags") {
            if !tags.is_null() && !tags.is_array() {
                return Err(AppError::BadRequest(
                    "coreswift_sync: `tags` must be a list of tag names".into(),
                ));
            }
        }
        let settings = crate::coreswift::sync_settings_from_value(&value);
        if settings.enabled
            && crate::coreswift::resolve_conn(&state.pool, tenant_id)
                .await
                .map_err(AppError::Internal)?
                .is_none()
        {
            return Err(AppError::BadRequest(
                "Connect CoreSwift first: store your CoreSwift API key on the Integration \
                     Center, then switch lead sync on. Without a key there is nothing to push into \
                     and no capture could reach your CRM."
                    .into(),
            ));
        }
        // Store the NORMALISED document — trimmed, de-duplicated tags and a validated list id — so
        // the reader (`coreswift::load_sync_settings`) and this writer cannot disagree.
        value = json!({
            "enabled": settings.enabled,
            "list_id": settings.list_id,
            "tags": settings.tags,
        });
    }

    // tenant_settings.id is NOT NULL with no default — the insert omitted it, so every
    // settings save died with "null value in column id violates not-null constraint".
    sqlx::query(
        r#"INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES (gen_random_uuid(), $1, $2, $3)
           ON CONFLICT (tenant_id, key) DO UPDATE SET value = $3, updated_at = NOW()"#,
    )
    .bind(tenant_id)
    .bind(&key)
    .bind(&value)
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({"message": "Setting updated"})))
}
pub async fn delete_setting(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // Don't allow deleting seo settings or lead_stages
    if key.starts_with("seo_") || key == "lead_stages" {
        return Err(AppError::BadRequest(
            "Cannot delete protected setting".into(),
        ));
    }
    // The three mail rows resolve in a fixed order, so deleting ONE of them can leave the workspace
    // still sending through its own transport while the panel says it removed it. This generic
    // route cannot clear all three (it names one key), so it refuses them and points at the route
    // that can — the same guard shape as the protected keys above.
    if crate::email_provider::TENANT_CONFIG_KEYS.contains(&key.as_str()) {
        return Err(AppError::BadRequest(
            "Remove your workspace's email provider through DELETE /api/v1/settings/email-config — \
             it clears every stored mail setting at once."
                .into(),
        ));
    }

    let result = sqlx::query("DELETE FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
        .bind(tenant_id)
        .bind(&key)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Setting not found".into()));
    }

    Ok(Json(json!({"message": "Setting deleted"})))
}

/// GET /api/v1/settings/email-config — the workspace's OWN sending identity, and which
/// configuration a send would actually use right now.
///
/// Why a route instead of reading `GET /api/v1/settings` in the browser: the answer to "who sends
/// this workspace's mail" is decided by the SERVER's resolution order (own row → legacy rows →
/// system row, and a half-filled own row FALLS THROUGH). A console that re-implemented that order
/// would eventually disagree with the send path, so the screen asks the same function the send
/// uses (kanban t_7ac7ceb5, the "render the same truth as the API" requirement).
///
/// The credential fields are masked exactly as `GET /api/v1/settings` masks them. The `effective`
/// arm carries no credential at all — only which configuration would speak and the sender it uses.
pub async fn get_email_config(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let own_raw: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'email_config'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;

    let own = match own_raw {
        Some(v) => crate::email_provider::open_and_mask_config_secrets(&state.pool, &v).await,
        None => serde_json::Value::Null,
    };

    let effective = crate::email_provider::resolve_source(&state.pool, Some(tenant_id))
        .await
        .map(|(cfg, src)| {
            json!({
                "source": src.as_str(),
                "provider": cfg.provider,
                "sender": cfg.sender(),
            })
        })
        .unwrap_or_else(|| json!({"source": "none", "provider": null, "sender": null}));

    Ok(Json(json!({
        "own": own,
        "own_set": !own.is_null(),
        "effective": effective,
    })))
}

/// DELETE /api/v1/settings/email-config — remove this workspace's OWN sending identity.
///
/// **Every row that can speak for the workspace, not just one.** A send resolves its configuration
/// in a fixed order (`email_provider::resolve_source`): `email_config`, then the legacy
/// `mailgun_config`, then the legacy `smtp_config`. The screen used to send its remove through the
/// generic `DELETE /api/v1/settings/:key` with `key='email_config'`, which deleted exactly that one
/// row — so a workspace that had ever saved a provider under a legacy key kept sending through its
/// OWN transport while the panel said "Removed — this workspace is back on FunnelSwift's mail
/// service". A destructive control that reports a state it did not reach is worse than no control,
/// so the delete now names all three keys in one statement and answers with the source a send
/// would actually use afterwards.
///
/// Idempotent: with no rows stored it removes nothing and still answers `200` with the effective
/// source (which is the system mail), because "it is already removed" is the state the caller asked
/// for. `removed` names each key that existed, so the console can say what it actually cleared.
pub async fn delete_email_config(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let keys: Vec<String> = crate::email_provider::TENANT_CONFIG_KEYS
        .iter()
        .map(|k| k.to_string())
        .collect();
    let rows: Vec<(String,)> = sqlx::query_as(
        "DELETE FROM tenant_settings
          WHERE tenant_id = $1 AND key = ANY($2)
      RETURNING key",
    )
    .bind(tenant_id)
    .bind(&keys)
    .fetch_all(&state.pool)
    .await?;
    let removed: Vec<String> = rows.into_iter().map(|(k,)| k).collect();

    let effective = crate::email_provider::resolve_source(&state.pool, Some(tenant_id))
        .await
        .map(|(cfg, src)| {
            json!({
                "source": src.as_str(),
                "provider": cfg.provider,
                "sender": cfg.sender(),
            })
        })
        .unwrap_or_else(|| json!({"source": "none", "provider": null, "sender": null}));

    Ok(Json(json!({
        "status": "ok",
        "removed": removed,
        "effective": effective,
    })))
}

/// POST /api/v1/settings/email-config/test — send ONE real message through THIS WORKSPACE's own
/// configuration and report what the transport answered.
///
/// Three deliberate constraints (kanban t_7ac7ceb5):
///
/// * the recipient is the CALLER'S OWN sign-in address and is never taken from the request, so this
///   route cannot be aimed at a third party and is not a relay;
/// * it sends only when the workspace's OWN row is the one in use (`ConfigSource::Workspace`).
///   Without that, a signed-in user of any workspace could post to this route repeatedly and spend
///   the installation's shared sending reputation on messages to themselves — the system-mail door
///   already has its own admin-only test;
/// * a 2xx here is the transport's answer, NOT delivery proof — the panel says so, and the fleet's
///   proof of delivery reads the message off the transport (see the card's live-send proof).
pub async fn test_email_config(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let to = auth.email.trim().to_string();
    if to.is_empty() || !to.contains('@') {
        return Ok(Json(json!({
            "success": false,
            "detail": "Your sign-in address is not a usable recipient for a test message.",
        })));
    }

    let Some((cfg, source)) =
        crate::email_provider::resolve_source(&state.pool, Some(tenant_id)).await
    else {
        return Ok(Json(json!({
            "success": false,
            "detail": "No email provider is configured for this workspace yet.",
        })));
    };
    if source != crate::email_provider::ConfigSource::Workspace {
        return Ok(Json(json!({
            "success": false,
            "source": source.as_str(),
            "detail": "Save your own email provider first — this test sends through YOUR \
                       workspace's setting, not through FunnelSwift's own mail service.",
        })));
    }

    let (body, _) = crate::email::with_support_footer(
        Some(
            "This is a test of YOUR workspace's email provider.\n\nIf you received it, the \
             workspace's own provider is sending.\n\n- FunnelSwift"
                .to_string(),
        ),
        None,
    );

    // ConsentLayer (kanban t_d6c7cf6b): the two checks — before queueing and again just before
    // sending — apply to this sender too; nothing leaves without a check (fail closed).
    for point in [
        crate::consent_check::Point::Queue,
        crate::consent_check::Point::Send,
    ] {
        if let Some(reason) = crate::consent_check::gate_email(
            &state.pool,
            Some(tenant_id),
            &to,
            "workspace_email_test",
            point,
        )
        .await
        .block_reason
        {
            crate::email::record_withheld(
                &state.pool,
                "workspace email test",
                &to,
                &format!("ConsentLayer: {reason}"),
            )
            .await;
            return Ok(Json(json!({
                "success": false,
                "withheld": true,
                "source": source.as_str(),
                "provider": cfg.provider,
                "to": to,
                "detail": format!("withheld by the ConsentLayer check ({}): {reason}", point.as_str()),
            })));
        }
    }

    match crate::email_provider::deliver(
        &cfg,
        &to,
        "FunnelSwift — workspace email test",
        body.as_deref().unwrap_or_default(),
        None,
        None,
    )
    .await
    {
        Ok(()) => Ok(Json(json!({
            "success": true,
            "source": source.as_str(),
            "provider": cfg.provider,
            "sender": cfg.sender(),
            "to": to,
            "detail": format!("{} accepted the message", cfg.provider),
        }))),
        Err(e) => Ok(Json(json!({
            "success": false,
            "source": source.as_str(),
            "provider": cfg.provider,
            "to": to,
            "detail": e,
        }))),
    }
}

/// `GET /api/v1/settings/mail-log` — whether this workspace's own mail actually left.
///
/// `email_send_log` (migration 109) records the outcome of every send funnel: `sent`, `failed`
/// (the provider refused it — a bad key, a bounce, a paused mailer) or `withheld` (a reserved
/// test address, deliberately not sent). It carries NO tenant column, so this route scopes by
/// RECIPIENT: rows addressed to this workspace's own people (`users.email`) or its own leads
/// (`leads.email`). A recipient that belongs to ANY OTHER workspace is excluded outright, so a
/// shared address can never make one tenant's mail visible in another tenant's console.
///
/// Before this route a workspace had no way to answer the one question every support thread
/// starts with — "did my customer actually get the email?" — from its own console.
pub async fn mail_log(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // The scope expression, emitted as ONE literal through a macro so both statements below are
    // compile-time-built (`concat!`) rather than run-time `format!` — the fleet gate forbids building
    // SQL at run time, and it is right to: nothing here is dynamic, so nothing should look dynamic.
    macro_rules! scoped_mail {
        () => {
            r#"
        WITH mine AS (
            SELECT lower(email) AS addr FROM users WHERE tenant_id = $1 AND email <> ''
            UNION
            SELECT lower(email) FROM leads
             WHERE tenant_id = $1 AND email IS NOT NULL AND email <> ''
        ), theirs AS (
            SELECT lower(email) AS addr FROM users WHERE tenant_id <> $1 AND email <> ''
            UNION
            SELECT lower(email) FROM leads
             WHERE tenant_id <> $1 AND email IS NOT NULL AND email <> ''
        ), scoped AS (
            SELECT l.created_at, l.to_email, COALESCE(l.subject, '') AS subject, l.status,
                   COALESCE(l.detail, '') AS detail
              FROM email_send_log l
              JOIN mine m ON lower(l.to_email) = m.addr
             WHERE NOT EXISTS (SELECT 1 FROM theirs t WHERE t.addr = lower(l.to_email))
        )
    "#
        };
    }

    let counts: Vec<(String, i64)> = sqlx::query_as(concat!(
        scoped_mail!(),
        " SELECT status, count(*) AS n FROM scoped \
          WHERE created_at > now() - interval '30 days' GROUP BY status"
    ))
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    let rows = sqlx::query(concat!(
        scoped_mail!(),
        " SELECT created_at, to_email, subject, status, detail FROM scoped \
          ORDER BY created_at DESC LIMIT 25"
    ))
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    let mut sent = 0i64;
    let mut failed = 0i64;
    let mut withheld = 0i64;
    for (status, n) in &counts {
        match status.as_str() {
            "sent" => sent += n,
            "failed" => failed += n,
            "withheld" => withheld += n,
            _ => {}
        }
    }

    let sends: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "at": r
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|t| t.to_rfc3339())
                    .unwrap_or_default(),
                "to": r.try_get::<String, _>("to_email").unwrap_or_default(),
                "subject": r.try_get::<String, _>("subject").unwrap_or_default(),
                "status": r.try_get::<String, _>("status").unwrap_or_default(),
                "detail": r.try_get::<String, _>("detail").unwrap_or_default(),
            })
        })
        .collect();

    Ok(Json(json!({
        "window_days": 30,
        "sent": sent,
        "failed": failed,
        "withheld": withheld,
        "total": sent + failed + withheld,
        "sends": sends,
    })))
}
