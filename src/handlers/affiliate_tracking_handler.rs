use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, http::StatusCode, Json};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

pub async fn list_affiliate_links(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let rows: Vec<(Uuid, String, Option<String>, String, Option<f64>, chrono::NaiveDateTime)> = sqlx::query_as(
        "SELECT al.id, al.affiliate_id, al.target_software, al.tracking_code, al.commission_rate::float8, al.created_at FROM affiliate_links al JOIN affiliates a ON a.id = al.affiliate_id WHERE a.tenant_id = $1 ORDER BY al.created_at DESC"
    ).bind(tenant_id).fetch_all(&state.pool).await
        .map_err(|e| tracing::error!("list_affiliate_links query failed: {:?}", e))
        .unwrap_or_default();
    let links: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.0.to_string(),
                "affiliate_id": r.1,
                // The product the link credits, the rate it pays and when it was minted: without these
                // a caller can only show a bare code, which is why no screen ever rendered this list.
                "target_software": r.2,
                "tracking_code": r.3,
                "commission_rate": r.4,
                "created_at": r.5.format("%Y-%m-%dT%H:%M:%S").to_string(),
            })
        })
        .collect();
    Ok(Json(json!(links)))
}
pub async fn create_affiliate_link(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // Resolve the affiliate from the authenticated user — never trust a body affiliate_id.
    let (affiliate_id, commission_rate): (String, Option<f64>) = sqlx::query_as(
        "SELECT id, commission_rate::float8 FROM affiliates WHERE email = $1 AND tenant_id = $2",
    )
    .bind(&auth.email)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Affiliate account not found".into()))?;

    // A link with no product is a code that credits nothing in particular: the product name is what
    // the affiliate and the operator both read to know what the link sells, so refuse an empty one
    // instead of minting an anonymous code.
    let target_software = payload["target_software"].as_str().unwrap_or("").trim();
    if target_software.is_empty() {
        return Err(AppError::Validation(
            "Choose the product this link promotes.".into(),
        ));
    }
    let id = Uuid::new_v4();
    let code = format!("TRACK{}", &id.to_string().replace("-", "")[..12]);
    sqlx::query("INSERT INTO affiliate_links (id, affiliate_id, target_software, tracking_code, commission_rate, tenant_id) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(id)
        .bind(&affiliate_id)
        .bind(target_software)
        .bind(&code)
        .bind(commission_rate)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({"id": id.to_string(), "tracking_code": code, "commission_rate": commission_rate}),
        ),
    ))
}
/// NOTE: `track_conversion` (`POST /api/v1/affiliate-conversions`) was REMOVED with kanban
/// t_617e957b — zero callers fleet-wide, and its PARTIAL `affiliate_commissions` insert (no
/// product_id / earned_at) duplicated the real ledger writes in `tag_logic` and the cross-app
/// webhook. See src/api_router.rs for the route-side note.
/// NOTE: `track_click` (GET /api/v1/track-click) was deleted with kanban t_813d51d4 — a no-op
/// stub that answered a constant `{"tracked":true}` and wrote nothing, with zero callers
/// fleet-wide and no reader of `affiliate_clicks` (see the note in `src/api_router.rs`).
/// A cross-app affiliate upgrade event (internal, x-internal-key).
///
/// Called by the other Swift apps (WorkflowSwift, CoreSwift, IncentiveSwift, etc.) when a
/// user — who was originally a FunnelSwift lead provisioned a free account via a system
/// tag — upgrades to a paid plan. Credits the referring affiliate PERMANENTLY: there is no
/// cookie/attribution expiry, so every upgrade (today, a year from now, after a downgrade
/// and re-upgrade) credits the same affiliate, resolved via the lead's originating user
/// account (leads.created_by -> affiliates.user_id).
pub async fn handle_affiliate_upgrade_event(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let key = headers
        .get("x-internal-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if state.internal_sync_key.is_empty() || key != state.internal_sync_key {
        return Err(AppError::Unauthorized("Invalid internal key".into()));
    }

    let email = payload["email"].as_str().unwrap_or("");
    let source_app = payload["source_app"].as_str().unwrap_or("");
    let plan_name = payload["plan_name"].as_str().unwrap_or("");
    // EXACT ENTRY (kanban t_e2a6f982): the sibling app's price is the MONEY this commission is
    // computed from. A JSON string (the exact digits) or a number is parsed by Decimal — never
    // `as_f64` — and more than 4 decimal places is refused by the parser rather than rounded.
    let plan_price = crate::exact_decimal::from_value("plan_price", payload.get("plan_price"))
        .map_err(AppError::BadRequest)?
        .unwrap_or(Decimal::ZERO);
    let event_id = payload["event_id"].as_str().map(|s| s.to_string());

    if email.is_empty() || source_app.is_empty() {
        return Err(AppError::BadRequest(
            "email and source_app are required".into(),
        ));
    }

    // Idempotency: skip if this exact upgrade event was already credited.
    if let Some(ref eid) = event_id {
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM affiliate_commissions WHERE metadata->>'event_id' = $1)",
        )
        .bind(eid)
        .fetch_one(&state.pool)
        .await?;
        if already {
            return Ok(Json(json!({"status": "already-credited", "event_id": eid})));
        }
    }

    // Resolve the lead by email — the join key captured when the free account was provisioned.
    let lead: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, created_by FROM leads WHERE email = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(email)
    .fetch_optional(&state.pool)
    .await?;
    let Some((lead_id, created_by)) = lead else {
        return Ok(Json(json!({"status": "no-lead", "email": email})));
    };

    // Resolve the affiliate from the lead's originating user account (permanent link).
    let Some(user_id) = created_by else {
        return Ok(Json(json!({"status": "no-affiliate", "email": email})));
    };
    let affiliate: Option<(String, Option<Decimal>)> = sqlx::query_as(
        "SELECT id, commission_rate FROM affiliates WHERE user_id = $1 AND is_active = true LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((affiliate_id, rate)) = affiliate else {
        return Ok(Json(json!({"status": "no-affiliate", "email": email})));
    };

    // Resolve the affiliate product by source app. The ONE reader of this column, with a
    // deterministic plan-aware tiebreak — see src/affiliate_products.rs for the decision and
    // migration 075 for the database-side invariant it relies on.
    let product_id = crate::affiliate_products::resolve_active_by_source_app(
        &state.pool,
        source_app,
        Some(plan_name),
    )
    .await?;

    // Commission = upgrade price x the affiliate's plan-derived rate (percentage), multiplied in
    // Decimal and rounded to cents by the ONE commission function the rest of the app uses
    // (`src/commission.rs`) — the same rule the conversion webhook applies (kanban t_e2a6f982).
    let commission = crate::commission::commission_for(plan_price, rate.unwrap_or(Decimal::ZERO));

    let id = Uuid::new_v4();
    // Metadata is a display record the console renders, so its numbers stay JSON numbers; the
    // money that is DECIDED here is `commission`, computed from the exact decimal above.
    let metadata = json!({
        "source_app": source_app,
        "plan_name": plan_name,
        "plan_price": plan_price.to_f64().unwrap_or(0.0),
        "event_id": event_id,
    });
    // A sibling app reporting a purchase IS the earning event: the referred customer has started
    // paying. It was written as 'pending' here and NOTHING in the codebase ever changed it, so an
    // affiliate's money stayed "pending" for ever however many customers upgraded. `earned_at` dates
    // it, and a later downgrade reverses it with its own date.
    // THE DATABASE DECIDES, NOT A PRE-CHECK (2026-12-11). The SELECT EXISTS above is the friendly
    // fast path; the unique index on `idempotency_key` is the guarantee. A None here means this
    // purchase is already credited and the timeline must not be written a second time either.
    let purchase_key = crate::commission::purchase_key(&payload);
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO affiliate_commissions (id, affiliate_id, lead_id, product_id, amount, status, earned_at, metadata, tenant_id, idempotency_key)
         VALUES ($1, $2, $3, $4, $5, 'earned', NOW(), $6, (SELECT tenant_id FROM leads WHERE id = $3), $7)
         ON CONFLICT (idempotency_key) DO NOTHING
         RETURNING id",
    )
    .bind(id)
    .bind(&affiliate_id)
    .bind(lead_id)
    .bind(product_id)
    .bind(commission)
    .bind(&metadata)
    .bind(purchase_key.as_deref())
    .fetch_optional(&state.pool)
    .await?;
    if inserted.is_none() {
        return Ok(Json(json!({
            "status": "already-credited",
            "event_id": event_id,
            "purchase_key": purchase_key,
        })));
    }

    // And the dated timeline entry, so this shows on both dashboards as "upgraded <date>". The
    // moving tenant belongs to the SIBLING's database, so it is passed as unknown and the lead is
    // found by email instead — the affiliate's history is the point, not the workspace id.
    if let Err(e) = crate::plan_movement::record(
        &state.pool,
        crate::plan_movement::Report {
            tenant_id: None,
            lead_email: Some(email),
            to_plan: plan_name,
            // The timeline row is a display record (`f64` on its struct); the money decided above
            // is already exact. This conversion happens after the commission is stored.
            to_price: plan_price.to_f64().unwrap_or(0.0),
            from: None,
            event_key: event_id.as_deref(),
            force_movement: Some("upgrade"),
        },
    )
    .await
    {
        tracing::error!(%email, error = %e, "could not date this upgrade on the affiliate timeline");
    }

    Ok(Json(json!({
        "status": "credited",
        "id": id.to_string(),
        "affiliate_id": affiliate_id,
        "product_id": product_id.map(|v| v.to_string()),
        "plan_name": plan_name,
        "plan_price": plan_price.to_f64().unwrap_or(0.0),
        "commission": commission.to_f64().unwrap_or(0.0),
    })))
}
