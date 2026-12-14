//! The OPERATOR's affiliate application desk (2026-12-12).
//!
//! This is the approval side of the front door. A person applies (self-service
//! `POST /api/v1/affiliate/signup`, which now lands them as `pending_approval`), the operator is
//! emailed, and here the operator approves or rejects — a console action, never an API key
//! (the `/api/v1/admin/affiliate` prefix is already closed to keys by the money boundary, and every
//! handler below additionally checks `auth.is_admin`).
//!
//! Approval records who approved and when, then pushes the affiliate into the configured CoreSwift
//! 'Affiliates' list. The push is best-effort: a failed sync never blocks approval, it is recorded
//! on the row as `not_synced: <reason>` with a Retry, and re-pushing is idempotent at the hub
//! (upsert by email). FunnelSwift sends NO onboarding campaign — its job ends at "they are on the
//! list" (David, 2026-12-11).

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

fn require_admin(auth: &AuthUser) -> Result<(), AppError> {
    if auth.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden("Admin access required".into()))
    }
}

/// The outcome of one sync attempt, so the row can be stamped and the console can paint it.
struct SyncOutcome {
    status: String,
    error: Option<String>,
    list_id: Option<String>,
}

/// Push one affiliate into the configured CoreSwift 'Affiliates' list and stamp the row's delivery
/// state. Never returns an error to the caller — a failed sync is a recorded outcome, not a failure
/// of the approval (David's rule 5).
async fn sync_affiliate(pool: &PgPool, affiliate_id: &str, name: &str, email: &str) -> SyncOutcome {
    let settings = crate::coreswift::load_affiliate_sync_settings(pool).await;
    let list_id = settings.coreswift_list_id.clone();
    let (status, error) =
        match crate::coreswift::push_affiliate_to_coreswift(pool, &settings, email, name).await {
            Ok(()) => ("synced".to_string(), None),
            Err(reason) => ("not_synced".to_string(), Some(reason)),
        };
    let _ = sqlx::query(
        "UPDATE affiliates SET \
           coreswift_sync_status = $2, \
           coreswift_sync_error = $3, \
           coreswift_synced_at = CASE WHEN $2 = 'synced' THEN now() ELSE coreswift_synced_at END, \
           coreswift_list_id = $4, \
           updated_at = now() \
         WHERE id = $1",
    )
    .bind(affiliate_id)
    .bind(&status)
    .bind(&error)
    .bind(&list_id)
    .execute(pool)
    .await;
    SyncOutcome {
        status,
        error,
        list_id,
    }
}

/// GET /api/v1/admin/affiliates — the operator's programme-wide roster + applications.
///
/// Deliberately CROSS-TENANT, like the sibling `GET /api/v1/admin/affiliate-leads`: the applications
/// belong to the APPLICANTS' tenants, so a tenant-scoped read would show the operator an empty
/// screen. Admin only.
pub async fn list_affiliate_applications(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let rows = sqlx::query(
        "SELECT a.id, a.tenant_id, a.name, a.email, a.industry, a.is_active, \
                a.approval_status, a.application_notes, a.reviewed_by, a.approved_at, \
                a.attribution_window_months, \
                a.traffic_source, a.application_alert_sent_at, \
                a.coreswift_sync_status, a.coreswift_sync_error, a.coreswift_synced_at, \
                a.coreswift_list_id, a.created_at, a.updated_at, \
                t.name AS tenant_name, u.email AS reviewer_email \
           FROM affiliates a \
           LEFT JOIN tenants t ON t.id = a.tenant_id \
           LEFT JOIN users u ON u.id = a.reviewed_by \
          ORDER BY a.created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<String, _>("id").unwrap_or_default(),
                "tenant_id": r.try_get::<Uuid, _>("tenant_id").map(|v| v.to_string()).unwrap_or_default(),
                "tenant_name": r.try_get::<Option<String>, _>("tenant_name").ok().flatten(),
                "name": r.try_get::<String, _>("name").unwrap_or_default(),
                "email": r.try_get::<String, _>("email").unwrap_or_default(),
                "industry": r.try_get::<Option<String>, _>("industry").ok().flatten(),
                "is_active": r.try_get::<bool, _>("is_active").unwrap_or(false),
                "approval_status": r.try_get::<Option<String>, _>("approval_status").ok().flatten().unwrap_or_else(|| "active".into()),
                "application_notes": r.try_get::<Option<String>, _>("application_notes").ok().flatten(),
                "reviewed_by": r.try_get::<Option<Uuid>, _>("reviewed_by").ok().flatten().map(|v| v.to_string()),
                "reviewer_email": r.try_get::<Option<String>, _>("reviewer_email").ok().flatten(),
                "approved_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").ok().flatten(),
                "attribution_window_months": r.try_get::<Option<i32>, _>("attribution_window_months").ok().flatten(),
                "traffic_source": r.try_get::<Option<String>, _>("traffic_source").ok().flatten(),
                "application_alert_sent_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("application_alert_sent_at").ok().flatten(),
                "coreswift_sync_status": r.try_get::<Option<String>, _>("coreswift_sync_status").ok().flatten(),
                "coreswift_sync_error": r.try_get::<Option<String>, _>("coreswift_sync_error").ok().flatten(),
                "coreswift_synced_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("coreswift_synced_at").ok().flatten(),
                "coreswift_list_id": r.try_get::<Option<String>, _>("coreswift_list_id").ok().flatten(),
                "created_at": r.try_get::<Option<chrono::NaiveDateTime>, _>("created_at").ok().flatten(),
            })
        })
        .collect();

    Ok(Json(json!({ "items": items, "total": items.len() })))
}

/// POST /api/v1/admin/affiliates/:id/approve — approve the application, record who/when, and push
/// the affiliate to the configured CoreSwift list (best-effort).
pub async fn approve_affiliate(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let reviewer: Option<Uuid> = Uuid::parse_str(&auth.user_id).ok();

    let row = sqlx::query_as::<_, (String, String, Uuid)>(
        "SELECT name, email, tenant_id FROM affiliates WHERE id = $1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    sqlx::query(
        "UPDATE affiliates SET \
           approval_status = 'active', \
           is_active = true, \
           reviewed_by = $2, \
           approved_at = now(), \
           attribution_window_months = $3, \
           updated_at = now() \
         WHERE id = $1",
    )
    .bind(&id)
    .bind(reviewer)
    .bind(crate::commission::load_attribution_window_months(&state.pool).await)
    .execute(&state.pool)
    .await?;

    // LEAD BANK (t_c9efd489): an approved affiliate is one lead, flagged. Ensure the lead exists (by
    // email, across tenants — "one person, one record") and set the badge on every matching lead.
    let _ = crate::tag_logic::ensure_affiliate_lead(&state.pool, row.2, &row.0, &row.1).await;
    let _ = crate::tag_logic::sync_lead_affiliate_flag(&state.pool, &row.1).await;

    let outcome = sync_affiliate(&state.pool, &id, &row.0, &row.1).await;

    Ok(Json(json!({
        "id": id,
        "approved": true,
        "approved_by": reviewer.map(|v| v.to_string()),
        "sync": {
            "status": outcome.status,
            "error": outcome.error,
            "list_id": outcome.list_id,
        }
    })))
}

/// POST /api/v1/admin/affiliates/:id/reject — reject with a reason, recording who and what.
pub async fn reject_affiliate(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let reviewer: Option<Uuid> = Uuid::parse_str(&auth.user_id).ok();
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("(no reason given)");

    // LEAD BANK (t_c9efd489): rejecting de-activates the affiliate, so any lead flagged by this email
    // must lose the badge (unless another ACTIVE affiliate shares it).
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM affiliates WHERE id = $1")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;

    let affected = sqlx::query(
        "UPDATE affiliates SET \
           approval_status = 'rejected', \
           application_notes = $2, \
           is_active = false, \
           reviewed_by = $3, \
           updated_at = now() \
         WHERE id = $1",
    )
    .bind(&id)
    .bind(reason)
    .bind(reviewer)
    .execute(&state.pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(AppError::NotFound("Affiliate not found".into()));
    }

    if let Some(ref e) = email {
        let _ = crate::tag_logic::sync_lead_affiliate_flag(&state.pool, e).await;
    }

    Ok(Json(json!({
        "id": id,
        "rejected": true,
        "reason": reason,
    })))
}

/// POST /api/v1/admin/affiliates/:id/retry-sync — re-run the CoreSwift push for an approved
/// affiliate whose earlier sync failed (the Retry on a "not synced" row).
pub async fn retry_affiliate_sync(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let row =
        sqlx::query_as::<_, (String, String)>("SELECT name, email FROM affiliates WHERE id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    let outcome = sync_affiliate(&state.pool, &id, &row.0, &row.1).await;

    Ok(Json(json!({
        "id": id,
        "sync": {
            "status": outcome.status,
            "error": outcome.error,
            "list_id": outcome.list_id,
        }
    })))
}

/// GET /api/v1/admin/affiliate-sync-settings — the roster configuration plus the operator's live
/// CoreSwift lists (so the picker can re-pick without leaving the screen).
pub async fn get_affiliate_sync_settings(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let settings = crate::coreswift::load_affiliate_sync_settings(&state.pool).await;

    // Best-effort list catalogue from the operator's own CoreSwift connection; an outage or a
    // missing key must not hide the stored setting, so `lists` just comes back empty with a reason.
    let mut lists: Value = json!([]);
    let mut lists_reason: Option<String> = None;
    match crate::coreswift::resolve_conn(&state.pool, settings.coreswift_tenant_id).await {
        Ok(Some(conn)) => match crate::coreswift::hub_lists(&conn).await {
            Ok(v) => lists = v,
            Err(e) => lists_reason = Some(e),
        },
        Ok(None) => {
            lists_reason =
                Some("CoreSwift is not connected for the SwiftSoftware workspace".to_string())
        }
        Err(e) => lists_reason = Some(e),
    }

    Ok(Json(json!({
        "coreswift_list_id": settings.coreswift_list_id,
        "coreswift_tenant_id": settings.coreswift_tenant_id.to_string(),
        "lists": lists,
        "lists_reason": lists_reason,
    })))
}

/// PUT /api/v1/admin/affiliate-sync-settings — set the target CoreSwift list (a uuid, or empty to
/// clear it, which makes approve-with-sync refuse the push with the sentence).
pub async fn put_affiliate_sync_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let list_id = match body.get("coreswift_list_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                None
            } else if Uuid::parse_str(s).is_err() {
                return Err(AppError::BadRequest(
                    "coreswift_list_id must be a CoreSwift list id (uuid) or empty".into(),
                ));
            } else {
                Some(s.to_string())
            }
        }
        Some(_) => {
            return Err(AppError::BadRequest(
                "coreswift_list_id must be a string (a CoreSwift list uuid) or empty".into(),
            ))
        }
    };

    let mut settings = crate::coreswift::load_affiliate_sync_settings(&state.pool).await;
    settings.coreswift_list_id = list_id;
    crate::coreswift::save_affiliate_sync_settings(&state.pool, &settings).await?;

    Ok(Json(json!({
        "coreswift_list_id": settings.coreswift_list_id,
        "coreswift_tenant_id": settings.coreswift_tenant_id.to_string(),
    })))
}

/// GET /api/v1/admin/affiliate-attribution-settings — the operator's current attribution-window
/// default. `window_months` NULL = lifetime.
pub async fn get_affiliate_attribution_settings(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(json!({
        "window_months": crate::commission::load_attribution_window_months(&state.pool).await,
    })))
}

/// PUT /api/v1/admin/affiliate-attribution-settings — set the attribution window. `window_months`
/// absent/null/0 = lifetime; a positive integer is the window in months. Existing affiliates keep
/// the value they were approved under; this only changes what the NEXT approval snapshots.
pub async fn put_affiliate_attribution_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let window = match body.get("window_months") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => match n.as_i64() {
            Some(v) if v > 0 => Some(v as i32),
            Some(_) => None, // 0 or negative means lifetime
            None => {
                return Err(AppError::BadRequest(
                    "window_months must be a whole number of months, or empty for lifetime".into(),
                ))
            }
        },
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                None
            } else {
                match s.parse::<i32>() {
                    Ok(v) if v > 0 => Some(v),
                    Ok(_) => None, // 0 or negative means lifetime
                    Err(_) => {
                        return Err(AppError::BadRequest(
                            "window_months must be a whole number of months, or empty for lifetime"
                                .into(),
                        ))
                    }
                }
            }
        }
        Some(_) => {
            return Err(AppError::BadRequest(
                "window_months must be a whole number of months, or empty for lifetime".into(),
            ))
        }
    };

    crate::commission::save_attribution_window_months(&state.pool, window).await?;

    Ok(Json(json!({ "window_months": window })))
}

// ── AFFILIATE PRODUCT REQUEST DESK (kanban t_3b0c3ad3) ─────────────────────────────────────────
// A product selection is a REQUEST now: the affiliate asks to promote a product, and — depending on
// the auto-approve toggle — it is either instantly approved or held pending until the operator
// approves or rejects it here. Same shape as the application desk: `auth.is_admin` only, the
// `/api/v1/admin/...` prefix is already closed to API keys by the money boundary.

/// GET /api/v1/admin/affiliate-product-approval-settings — the operator's auto-approve toggle.
pub async fn get_product_approval_settings(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(json!({
        "auto_approve": crate::commission::load_product_auto_approve(&state.pool).await,
    })))
}

/// PUT /api/v1/admin/affiliate-product-approval-settings — flip auto-approve vs manual. Manual means
/// a new product request lands `pending` and waits here; auto means it is approved instantly.
pub async fn put_product_approval_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let auto_approve = match body.get("auto_approve") {
        Some(Value::Bool(b)) => *b,
        _ => {
            return Err(AppError::BadRequest(
                "auto_approve must be true or false".into(),
            ))
        }
    };
    crate::commission::save_product_auto_approve(&state.pool, auto_approve).await?;
    Ok(Json(json!({ "auto_approve": auto_approve })))
}

/// GET /api/v1/admin/affiliate-product-requests — the operator's product-request desk: every current
/// selection with its product and the affiliate who asked, pending first.
pub async fn list_product_requests(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let rows = sqlx::query(
        "SELECT s.id, s.product_id, s.affiliate_id, s.status, s.requested_at, s.decided_at, \
                s.reviewed_by, p.name AS product_name, p.source_app, a.name AS affiliate_name, \
                a.email AS affiliate_email, t.name AS tenant_name, u.email AS reviewer_email \
           FROM affiliate_selections s \
           JOIN affiliate_products p ON p.id = s.product_id \
           JOIN affiliates a ON a.id = s.affiliate_id \
           LEFT JOIN tenants t ON t.id = s.tenant_id \
           LEFT JOIN users u ON u.id = s.reviewed_by \
          WHERE s.is_active \
          ORDER BY CASE s.status WHEN 'pending' THEN 0 ELSE 1 END, s.requested_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    let requests: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<Uuid, _>("id").ok().map(|v| v.to_string()),
                "product_id": r.try_get::<Uuid, _>("product_id").ok().map(|v| v.to_string()),
                "affiliate_id": r.try_get::<String, _>("affiliate_id").ok(),
                "status": r.try_get::<String, _>("status").ok().unwrap_or_else(|| "approved".into()),
                "requested_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").ok(),
                "decided_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("decided_at").ok(),
                "reviewed_by": r.try_get::<Option<Uuid>, _>("reviewed_by").ok().flatten().map(|v| v.to_string()),
                "product_name": r.try_get::<String, _>("product_name").ok(),
                "source_app": r.try_get::<Option<String>, _>("source_app").ok().flatten(),
                "affiliate_name": r.try_get::<String, _>("affiliate_name").ok(),
                "affiliate_email": r.try_get::<String, _>("affiliate_email").ok(),
                "tenant_name": r.try_get::<Option<String>, _>("tenant_name").ok().flatten(),
                "reviewer_email": r.try_get::<Option<String>, _>("reviewer_email").ok().flatten(),
            })
        })
        .collect();

    Ok(Json(json!({ "requests": requests })))
}

/// POST /api/v1/admin/affiliate-product-requests/:id/approve — approve a pending product request,
/// recording who and when. The affiliate's picker then shows the product as selected.
pub async fn approve_product_request(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let reviewer: Option<Uuid> = Uuid::parse_str(&auth.user_id).ok();
    let affected = sqlx::query(
        "UPDATE affiliate_selections SET status = 'approved', reviewed_by = $2, decided_at = now(), \
                is_active = true \
          WHERE id = $1",
    )
    .bind(id)
    .bind(reviewer)
    .execute(&state.pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(AppError::NotFound("Product request not found".into()));
    }

    Ok(Json(json!({
        "id": id.to_string(),
        "approved": true,
        "approved_by": reviewer.map(|v| v.to_string()),
    })))
}

/// POST /api/v1/admin/affiliate-product-requests/:id/reject — reject a pending product request,
/// recording who and when. The affiliate sees the product as rejected, never as selected.
pub async fn reject_product_request(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let reviewer: Option<Uuid> = Uuid::parse_str(&auth.user_id).ok();
    let affected = sqlx::query(
        "UPDATE affiliate_selections SET status = 'rejected', reviewed_by = $2, decided_at = now() \
          WHERE id = $1",
    )
    .bind(id)
    .bind(reviewer)
    .execute(&state.pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(AppError::NotFound("Product request not found".into()));
    }

    Ok(Json(json!({
        "id": id.to_string(),
        "rejected": true,
        "rejected_by": reviewer.map(|v| v.to_string()),
    })))
}
