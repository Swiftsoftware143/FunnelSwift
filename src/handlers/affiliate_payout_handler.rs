use crate::commission_cap::{cap_info, refusal_sentence, resolve_cap};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::json;
use uuid::Uuid;

/// Whole cents, for the MONTHLY CAP comparison only — the cap itself is held in cents (kanban
/// t_e2a6f982). The amount that is stored is never rounded: `create_payout` binds the exact decimal
/// the operator typed into the `numeric(14,4)` column.
fn cents_of(amount: Decimal) -> i64 {
    amount
        .checked_mul(Decimal::from(100))
        .map(|c| c.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero))
        .and_then(|c| c.to_i64())
        .unwrap_or(i64::MAX)
}

#[derive(Debug, serde::Deserialize)]
pub struct CreateTierRequest {
    pub name: String,
    pub commission_rate: Option<f64>,
    pub min_sales: Option<i32>,
    pub min_revenue: Option<f64>,
    pub description: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct UpdateTierRequest {
    pub name: Option<String>,
    pub commission_rate: Option<f64>,
    pub min_sales: Option<i32>,
    pub min_revenue: Option<f64>,
    pub description: Option<String>,
}

pub async fn list_payouts(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    // A NON-admin caller used to get a flat 403 here, while the console renders this route as the
    // tenant's own "My Payouts" screen — so the tenant's payout page always said "No payouts yet"
    // behind a failing request. The screen has always promised a tenant their OWN payouts, so a
    // non-admin now reads ONLY rows keyed to their user id; a platform admin still reads every
    // payout. The write verbs below stay admin-only.
    let own_only = !auth.is_admin;
    let caller = auth.user_id.clone();
    // `affiliate_payouts` (migration 021, extended by 165) is id / affiliate_user_id / amount /
    // method / status / paid_at plus the Stripe Connect fields. The old SELECT asked for p.affiliate_id, p.period and p.created_at -- none of which
    // exist -- so the query errored on EVERY call and unwrap_or_default() reported the failure as
    // `200 []` (kanban t_4385aa2c). amount is NUMERIC while f64 decodes FLOAT8 only, hence the
    // cast; the join keys on affiliates.user_id (affiliates.id is varchar, this column is uuid).
    let sql = if own_only {
        "SELECT p.id, p.affiliate_user_id, p.amount, p.status, p.method, p.paid_at, a.name AS affiliate_name, \
                p.provider, p.period, p.transfer_id, p.external_ref, p.reversal_ref, p.currency, p.last_error \
         FROM affiliate_payouts p LEFT JOIN affiliates a ON a.user_id = p.affiliate_user_id \
         WHERE p.affiliate_user_id = $1::uuid \
         ORDER BY p.paid_at DESC NULLS LAST, p.id"
    } else {
        "SELECT p.id, p.affiliate_user_id, p.amount, p.status, p.method, p.paid_at, a.name AS affiliate_name, \
                p.provider, p.period, p.transfer_id, p.external_ref, p.reversal_ref, p.currency, p.last_error \
         FROM affiliate_payouts p LEFT JOIN affiliates a ON a.user_id = p.affiliate_user_id \
         ORDER BY p.paid_at DESC NULLS LAST, p.id"
    };
    let mut query = sqlx::query_as::<
        _,
        (
            Uuid,
            Option<Uuid>,
            Option<Decimal>,
            Option<String>,
            Option<String>,
            Option<chrono::DateTime<chrono::Utc>>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(sql);
    if own_only {
        query = query.bind(caller);
    }
    let rows = query.fetch_all(&state.pool).await.map_err(|e| {
        tracing::error!("list_payouts query failed: {:?}", e);
        e
    })?;
    let payouts: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.0.to_string(),
                "affiliate_user_id": r.1.map(|u| u.to_string()),
                // legacy key kept for the shipped SPA (`p.affiliate_name || p.affiliate_id`)
                "affiliate_id": r.1.map(|u| u.to_string()),
                // The exact stored amount, turned into a JSON number only here, at the display edge
                // (kanban t_e2a6f982). The console's contract is a number.
                "amount": r.2.map(|d| d.to_f64().unwrap_or(0.0)),
                "status": r.3,
                "method": r.4,
                "paid_at": r.5,
                "affiliate_name": r.6,
                // A Stripe Connect payout carries the rail, the period it paid for and the transfer
                // id from Stripe. A row with no provider is a MANUAL payment — money the operator
                // sent outside Stripe — and the console labels it as such rather than implying a
                // transfer that never existed.
                "provider": r.7,
                "period": r.8,
                "transfer_id": r.9,
                "external_ref": r.10,
                "reversal_ref": r.11,
                "currency": r.12.clone().unwrap_or_else(|| "usd".to_string()),
                "last_error": r.13,
            })
        })
        .collect();
    Ok(Json(json!(payouts)))
}

pub async fn create_payout(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let id = Uuid::new_v4();
    // same column drift as list_payouts: this INSERT named affiliate_id/period, which do not
    // exist on affiliate_payouts, so POST /affiliate-payouts always 500'd (kanban t_4385aa2c)
    let affiliate_user_id = req["affiliate_user_id"]
        .as_str()
        .or_else(|| req["affiliate_id"].as_str())
        .ok_or_else(|| AppError::BadRequest("affiliate_user_id is required".into()))?;
    let affiliate_user_id: Uuid = affiliate_user_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid affiliate_user_id".into()))?;
    // An amount is REQUIRED and must be positive. This used to default to 0.0, so a caller who
    // omitted it recorded a real $0.00 payout row the affiliate then saw in "My Payouts"
    // (measured 2026-10-31: POST with no `amount` answered 201 and stored 0.00).
    // EXACT ENTRY (kanban t_e2a6f982): read the box's own text with Decimal — never `as_f64` —
    // so the digits typed are the digits stored. More than 4 decimal places is refused by the
    // parser, never rounded.
    let amount = crate::exact_decimal::from_value("amount", req.get("amount"))
        .map_err(AppError::BadRequest)?
        .filter(|a| *a > Decimal::ZERO)
        .ok_or_else(|| AppError::BadRequest("Enter an amount greater than zero.".into()))?;
    let status = req["status"].as_str().unwrap_or("pending");
    if !matches!(status, "pending" | "paid") {
        return Err(AppError::BadRequest(
            "status must be pending or paid".into(),
        ));
    }
    let method = req["method"].as_str();

    // The id must belong to an affiliate who actually has a linked account. Without this the
    // INSERT hit the `users(id)` foreign key and answered a bare 500 "Database error" for a
    // typo'd or stale id (measured 2026-10-31) — an operator deserves the reason, not a server
    // error. The UI's own picker only offers linked affiliates; the API is now just as strict.
    let linked: Option<(i32,)> = sqlx::query_as(
        "SELECT 1::int FROM affiliates a JOIN users u ON u.id = a.user_id \
         WHERE a.user_id = $1 LIMIT 1",
    )
    .bind(affiliate_user_id)
    .fetch_optional(&state.pool)
    .await?;
    if linked.is_none() {
        return Err(AppError::UnprocessableEntity(
            "That affiliate has no linked user account, so a payout cannot be recorded against them."
                .into(),
        ));
    }

    // The cap governs what can be PAID this month. A payout created directly as `paid` pays NOW, so
    // it is held to the cap at this door; a `pending` payout pays nothing yet, so it is recorded
    // freely and checked when it is settled (`mark_payout_paid`). A pending payout does not consume
    // the cap (only `status='paid'` with `paid_at` in the month does).
    let paid_at = if status == "paid" {
        let amount_cents = cents_of(amount);
        if let Some(cap) = resolve_cap(&state.pool, affiliate_user_id).await? {
            if amount_cents > cap.remaining_cents {
                return Err(AppError::UnprocessableEntity(refusal_sentence(
                    &cap,
                    amount_cents,
                )));
            }
        }
        // A payout created directly as `paid` must be dated the moment it is paid, or it would
        // never count toward the month's cap (`paid_at IS NULL` skipped it).
        Some(Utc::now())
    } else {
        None
    };

    sqlx::query(
        "INSERT INTO affiliate_payouts (id, affiliate_user_id, amount, method, status, paid_at, tenant_id) VALUES ($1, $2, $3, $4, $5, $6, (SELECT tenant_id FROM users WHERE id = $2))"
    )
    .bind(id)
    .bind(affiliate_user_id)
    .bind(amount)
    .bind(method)
    .bind(status)
    .bind(paid_at)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "message": "Payout created"})),
    ))
}

pub async fn mark_payout_paid(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    // Read the row first so a double-press is idempotent (200, no re-count, no re-check) and so a
    // refusal can name the right amount. `amount` is NUMERIC and is read as the exact decimal it
    // is (kanban t_e2a6f982); only the cap comparison turns it into cents.
    let existing: Option<(Option<Decimal>, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT amount, status, affiliate_user_id FROM affiliate_payouts WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((amount, status, affiliate_user_id)) = existing else {
        return Err(AppError::NotFound("That payout does not exist.".into()));
    };
    if status == "paid" {
        return Ok(Json(json!({ "already_paid": true })));
    }
    // Another payout may have been settled since this one was recorded, so the cap is re-checked
    // NOW, against the month's actual paid total, not what it was when the row was created.
    let amount_cents = amount.map(cents_of).unwrap_or(0);
    if let Some(uid) = affiliate_user_id {
        if let Some(cap) = resolve_cap(&state.pool, uid).await? {
            if amount_cents > cap.remaining_cents {
                return Err(AppError::UnprocessableEntity(refusal_sentence(
                    &cap,
                    amount_cents,
                )));
            }
        }
    }
    // A 200 here has to mean a row actually moved. This used to answer
    // {"message":"Payout marked as paid"} for ANY id, including one that does not exist (measured
    // 2026-10-31: 200 on a made-up uuid, 0 rows changed) — so the console could report a payout
    // settled while nothing had happened.
    let res =
        sqlx::query("UPDATE affiliate_payouts SET status = 'paid', paid_at = NOW() WHERE id = $1")
            .bind(id)
            .execute(&state.pool)
            .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("That payout does not exist.".into()));
    }
    Ok(Json(json!({"message": "Payout marked as paid"})))
}

/// GET /api/v1/affiliate-payouts/cap/:affiliate_user_id — the current-month cap picture for one
/// affiliate, painted under the amount input on the payout form so an operator sees the cap (or its
/// absence) BEFORE recording a payout. An uncapped payout is visible, never assumed.
pub async fn get_cap(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(affiliate_user_id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let info = cap_info(&state.pool, affiliate_user_id).await?;
    Ok(Json(json!({
        "cap": info.cap,
        "paid_this_month": (info.paid_cents as f64) / 100.0,
        "remaining": info.remaining_cents.map(|c| (c as f64) / 100.0),
        "band_label": info.band_label,
        "period_start": info.period_start,
        "period_end": info.period_end,
        "in_band": info.in_band,
    })))
}
