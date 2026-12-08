//! Affiliate payout accounts on Stripe Connect (kanban t_bf3ee1c2).
//!
//! Two audiences, two doors:
//!
//! * the AFFILIATE — `GET/POST /api/v1/affiliate/connect` reads their own onboarding state and hands
//!   them a one-time Stripe link. There is no user id in the URL: the account is always the caller's
//!   own `affiliates.user_id`, so one affiliate can never touch another's payout account.
//! * the OPERATOR — `/api/v1/payout-settings` and `/api/v1/affiliate-payouts/run` (admin only) show
//!   the payout account masked, set automatic payouts and the minimum, and pay one affiliate or all
//!   eligible affiliates.
//!
//! Every money-moving call refuses in words when the payout account is not connected. Nothing here
//! ever reads the collection processor's key: see `src/payouts.rs` for the two-credential rule.

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::payouts;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

/// The affiliate row that belongs to the CALLER. `None` means the caller has not joined the
/// programme in this workspace, and the screen tells them that instead of inventing an account.
async fn my_affiliate(
    state: &AppState,
    auth: &AuthUser,
) -> AppResult<Option<(String, String, String)>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let user_id =
        Uuid::parse_str(&auth.user_id).map_err(|_| AppError::BadRequest("Invalid user".into()))?;
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT id, email, COALESCE(NULLIF(TRIM(name), ''), email) FROM affiliates \
         WHERE tenant_id = $1 AND user_id = $2",
    )
    .bind(tenant_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row)
}

fn get_uuid(auth: &AuthUser) -> AppResult<Uuid> {
    Uuid::parse_str(&auth.user_id).map_err(|_| AppError::BadRequest("Invalid user".into()))
}

/// GET /api/v1/affiliate/connect — the affiliate's own payout-account state.
pub async fn my_connect(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let Some((_, _, display)) = my_affiliate(&state, &auth).await? else {
        return Ok(Json(json!({
            "is_affiliate": false,
            "connected": false,
            "status": null,
            "message": "Join the affiliate programme first — then you can connect a payout account."
        })));
    };
    let user_id = get_uuid(&auth)?;
    let row: Option<(String, String, bool, bool, Value, Option<String>)> = sqlx::query_as(
        "SELECT connected_account_id, onboarding_status, payouts_enabled, details_submitted, \
                requirements_due, requirements_disabled_reason \
           FROM affiliate_connect_accounts WHERE provider = $1 AND affiliate_user_id = $2",
    )
    .bind(payouts::PROVIDER)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    let cred = payouts::load_platform_credential(&state.pool).await?;
    match row {
        None => Ok(Json(json!({
            "is_affiliate": true,
            "name": display,
            "connected": false,
            "status": null,
            "can_connect": cred.is_some(),
            "message": if cred.is_some() {
                "No payout account yet. Connect one so your commissions can be paid to you."
            } else {
                "Payouts are not switched on yet — the operator has not connected the payout account."
            }
        }))),
        Some((acct, status, enabled, submitted, due, disabled)) => Ok(Json(json!({
            "is_affiliate": true,
            "name": display,
            "connected": true,
            "account_tail": acct.chars().rev().take(6).collect::<String>().chars().rev().collect::<String>(),
            "status": status,
            "payouts_enabled": enabled,
            "details_submitted": submitted,
            "requirements_due": due,
            "disabled_reason": disabled,
            "can_connect": cred.is_some(),
            "message": match status.as_str() {
                "active" => "Your payout account is ready — commissions can be sent to it.",
                "restricted" => "Stripe is holding your payout account until it receives more information.",
                _ => "Finish connecting your payout account with Stripe.",
            }
        }))),
    }
}

/// POST /api/v1/affiliate/connect — create the connected account (once) and hand back a one-time
/// onboarding link. Idempotent: a second press re-uses the SAME account.
pub async fn start_onboarding(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let Some((_, email, _)) = my_affiliate(&state, &auth).await? else {
        return Err(AppError::Validation(
            "Join the affiliate programme first — then you can connect a payout account.".into(),
        ));
    };
    let user_id = get_uuid(&auth)?;
    let cred = payouts::load_platform_credential(&state.pool)
        .await?
        .ok_or_else(|| {
            AppError::UnprocessableEntity(
                "Payouts are not switched on yet — the operator has not connected the payout \
                 account, so there is nowhere to send your money."
                    .into(),
            )
        })?;

    // An account already onboarded needs no link.
    let existing = payouts::connected_account(&state.pool, user_id).await?;
    let account_id = match existing {
        Some((_, status)) if status == "active" => {
            return Ok(Json(json!({
                "status": "active",
                "already_connected": true,
                "message": "Your payout account is already connected."
            })));
        }
        Some((acct, _)) => acct,
        None => {
            let st = payouts::create_account(&cred, &email, user_id)
                .await
                .map_err(AppError::UnprocessableEntity)?;
            payouts::store_account_state(
                &state.pool,
                Uuid::parse_str(&auth.tenant_id).ok(),
                user_id,
                &st,
            )
            .await?;
            st.id
        }
    };

    let url = payouts::account_link(&cred, &account_id)
        .await
        .map_err(AppError::UnprocessableEntity)?;
    Ok(Json(json!({
        "status": "pending",
        "url": url,
        "message": "Open this link to finish connecting your payout account with Stripe."
    })))
}

/// POST /api/v1/affiliate/connect/refresh — re-read the state from Stripe (onboarding finished?
/// money still due?). Cheap, and the screen offers it so nobody has to wait for a payout run.
pub async fn refresh_my_account(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    if my_affiliate(&state, &auth).await?.is_none() {
        return Err(AppError::Validation(
            "Join the affiliate programme first — then you can connect a payout account.".into(),
        ));
    }
    let user_id = get_uuid(&auth)?;
    let Some((account_id, _)) = payouts::connected_account(&state.pool, user_id).await? else {
        return Err(AppError::NotFound(
            "No payout account has been created for you yet.".into(),
        ));
    };
    let cred = payouts::load_platform_credential(&state.pool)
        .await?
        .ok_or_else(|| {
            AppError::UnprocessableEntity(
                "Payouts are not switched on yet — the operator has not connected the payout \
                 account."
                    .into(),
            )
        })?;
    let st = payouts::fetch_account(&cred, &account_id)
        .await
        .map_err(AppError::UnprocessableEntity)?;
    payouts::store_account_state(
        &state.pool,
        Uuid::parse_str(&auth.tenant_id).ok(),
        user_id,
        &st,
    )
    .await?;
    Ok(Json(json!({
        "status": st.status,
        "payouts_enabled": st.payouts_enabled,
        "details_submitted": st.details_submitted,
        "requirements_due": st.requirements_due,
        "disabled_reason": st.disabled_reason,
    })))
}

// ── operator doors ────────────────────────────────────────────────────────────────────────────

fn require_admin(auth: &AuthUser) -> AppResult<()> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    Ok(())
}

/// GET /api/v1/payout-settings — one read that paints the whole operator panel: the payout account
/// masked, the switches, and every affiliate's balance + onboarding state.
pub async fn get_settings(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let settings = payouts::load_settings(&state.pool).await;
    let account = match payouts::load_platform_credential(&state.pool).await {
        Ok(Some(cred)) => payouts::masked_account(&cred),
        Ok(None) => json!({ "connected": false, "provider": payouts::PROVIDER }),
        // The ambiguity refusal is shown, not hidden: the operator must fix it before money moves.
        Err(e) => json!({ "connected": false, "error": e.to_string() }),
    };
    let affiliates = payouts::balances(&state.pool).await?;
    Ok(Json(json!({
        "account": account,
        "auto_payouts": settings.auto_payouts,
        // `min_payout` is a JSON number for the shipped console; `min_payout_exact` carries the
        // stored digits so a 4-place minimum is visible without a float in the way.
        "min_payout": settings.min_payout.to_f64().unwrap_or(0.0),
        "min_payout_exact": settings.min_payout.normalize().to_string(),
        "currency": settings.currency,
        "period": payouts::current_period(),
        "affiliates": affiliates,
    })))
}

/// PUT /api/v1/payout-settings — `auto_payouts`, `min_payout` (dollars), `currency`.
pub async fn update_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let mut s = payouts::load_settings(&state.pool).await;
    if let Some(v) = body.get("auto_payouts").and_then(|v| v.as_bool()) {
        s.auto_payouts = v;
    }
    // EXACT ENTRY (kanban t_e2a6f982): the console sends the box's own text and the server parses
    // it with Decimal — never `as_f64`. More than 4 decimal places is refused by name, not rounded
    // to cents behind the operator's back; a threshold is money and is stored as typed.
    if let Some(v) = body.get("min_payout") {
        let min = crate::exact_decimal::from_value("min_payout", Some(v))
            .map_err(AppError::Validation)?
            .ok_or_else(|| {
                AppError::Validation("Enter a minimum between 0 and 1,000,000.".into())
            })?;
        let ceiling = Decimal::from(1_000_000);
        if min < Decimal::ZERO || min > ceiling {
            return Err(AppError::Validation(
                "Enter a minimum between 0 and 1,000,000.".into(),
            ));
        }
        s.min_payout = min;
    }
    if let Some(v) = body.get("currency").and_then(|v| v.as_str()) {
        let v = v.trim().to_lowercase();
        if v.len() != 3 || !v.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(AppError::Validation(
                "Currency must be a three-letter code, for example usd.".into(),
            ));
        }
        s.currency = v;
    }
    payouts::save_settings(&state.pool, &s).await?;
    Ok(Json(json!({
        "auto_payouts": s.auto_payouts,
        "min_payout": s.min_payout.to_f64().unwrap_or(0.0),
        "min_payout_exact": s.min_payout.normalize().to_string(),
        "currency": s.currency,
    })))
}

/// POST /api/v1/affiliate-payouts/run — pay every eligible affiliate for this period.
pub async fn run_payouts(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let (period, outcomes) = payouts::run(&state.pool, None).await?;
    let paid: Vec<&payouts::RunOutcome> = outcomes.iter().filter(|o| o.status == "paid").collect();
    Ok(Json(json!({
        "period": period,
        "paid_count": paid.len(),
        "outcomes": outcomes,
    })))
}

/// POST /api/v1/affiliate-payouts/pay/:affiliate_user_id — "Pay now" for ONE affiliate.
pub async fn pay_affiliate(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(affiliate_user_id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let (period, mut outcomes) = payouts::run(&state.pool, Some(affiliate_user_id)).await?;
    let outcome = outcomes.pop().ok_or_else(|| {
        AppError::NotFound(
            "That affiliate is not an active affiliate with a linked account.".into(),
        )
    })?;
    Ok(Json(json!({ "period": period, "outcome": outcome })))
}

/// POST /api/v1/affiliate-payouts/:id/reverse — reverse a paid Stripe transfer.
pub async fn reverse_payout(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(payouts::reverse(&state.pool, id).await?))
}
