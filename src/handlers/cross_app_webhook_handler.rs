//! Cross-app conversion receiver.
//!
//! `POST /api/v1/webhooks/conversion` is posted by the fleet's sibling apps when a paid
//! checkout carries referral/affiliate data (WorkflowSwift, ADASwift and missedcallrespondr
//! all point `FUNNELSWIFT_URL` at this app). Until kanban t_f408b7cc this module was a
//! two-function no-op: it answered `200 {"received": true}` and wrote nothing, so the
//! referring affiliate was never credited and the senders — which read the 2xx — never
//! retried.
//!
//! It now writes the row the attribution path reads: `affiliate_commissions`, the ledger the
//! affiliate portal sums (`affiliate_portal_handler`), the affiliate's conversion list
//! (`affiliate_handler`) and the payout handler pay out from. Attribution is the fleet link
//! `leads.created_by -> affiliates.user_id` (same resolution as
//! `/api/v1/internal/affiliate/upgrade-event`), with a direct `affiliate_id` fallback.
//!
//! **A 2xx always means a row was written.** An authorised caller whose conversion cannot be
//! attributed gets 422 and no row, never a receipt for work that did not happen.
//!
//! The sibling `POST /api/v1/track/lead` was deleted by the same card: it had no caller in
//! the fleet and no consumer.
//!
//! Auth: the route is in `global_auth::PUBLIC_EXACT` because the callers send no JWT, so the
//! handler gates itself on `x-internal-key` exactly like this app's other internal receivers
//! (`/api/v1/internal/affiliate/upgrade-event`, `/api/v1/internal/portfolio-sync`).

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, http::HeaderMap, Json};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

/// Length-independent constant-time compare of the internal key.
fn ct_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let mut diff = a.len() ^ b.len();
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= (x ^ y) as usize;
    }
    diff == 0
}

/// POST /api/v1/webhooks/conversion
///
/// Body keys (all optional except `source_app`): `source_app`, `event`, `affiliate_id`,
/// `cookie_id`, `lead_id`, `lead_email` (or `email`), `product_id`, `product_name`,
/// `amount`, `provider_session_id`, `event_id`, `metadata`.
pub async fn handle_conversion_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let key = headers
        .get("x-internal-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if state.internal_sync_key.is_empty() || !ct_eq(key, &state.internal_sync_key) {
        return Err(AppError::Unauthorized("Invalid internal key".into()));
    }

    let source_app = payload["source_app"].as_str().unwrap_or("");
    if source_app.is_empty() {
        return Err(AppError::BadRequest("source_app is required".into()));
    }
    let event = payload["event"].as_str().unwrap_or("conversion");

    // "Claim reward" lead-back (David): IncentiveSwift confirms a lead actually claimed a reward.
    // Flips the matching "opened" hand-off to "claimed". Rewards stay in IncentiveSwift — this only
    // tracks the hand-off. The open is keyed on the lead's email; campaign_slug disambiguates.
    if event.eq_ignore_ascii_case("reward_claimed") {
        let claimed_email = payload["lead_email"]
            .as_str()
            .or(payload["email"].as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if claimed_email.is_empty() {
            return Err(AppError::BadRequest(
                "lead_email is required for a reward_claimed event".into(),
            ));
        }
        let campaign_slug = payload["campaign_slug"].as_str().unwrap_or("");
        let tenant_id: Option<Uuid> = payload["tenant_id"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok());
        // Match workspace + campaign + email before flipping. `status = 'opened'` makes the second
        // identical webhook a no-op (there is no longer an 'opened' row to match). The target row is
        // resolved with a subquery because PostgreSQL does NOT allow `ORDER BY … LIMIT` directly on
        // an UPDATE — the original `UPDATE … ORDER BY opened_at DESC LIMIT 1` was a syntax error
        // (measured live: "syntax error at or near ORDER", 500 on every reward_claimed lead-back).
        let confirmed = sqlx::query(
            "UPDATE lead_reward_claims SET status = 'claimed', claimed_at = NOW() \
             WHERE id = ( \
               SELECT id FROM lead_reward_claims \
               WHERE lead_email = $1 AND status = 'opened' \
                 AND ($2 = '' OR campaign_slug = $2) \
                 AND ($3::uuid IS NULL OR tenant_id = $3) \
               ORDER BY opened_at DESC LIMIT 1 \
             ) RETURNING id",
        )
        .bind(&claimed_email)
        .bind(campaign_slug)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?;
        return Ok(Json(json!({
            "status": if confirmed.is_some() { "claimed" } else { "no-open-claim" },
        })));
    }

    // The sale amount is money, so parse it as an exact `Decimal` (string or JSON number) instead of
    // letting serde_json's `as_f64` round it before `commission_for` ever sees it.
    let amount = match &payload["amount"] {
        Value::String(s) => s.parse::<Decimal>().unwrap_or_default(),
        Value::Number(n) => n.to_string().parse::<Decimal>().unwrap_or_default(),
        _ => Decimal::default(),
    };
    let cookie_id = payload["cookie_id"].as_str().map(str::to_string);
    let provider_session_id = payload["provider_session_id"].as_str().map(str::to_string);
    let lead_email = payload["lead_email"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| payload["email"].as_str().filter(|s| !s.is_empty()))
        .map(str::to_string);

    // Idempotency: the senders retry a purchase, so crediting twice must be impossible.
    // `event_id` (the fleet's upgrade-event key) or `provider_session_id` (the checkout
    // session) identifies the purchase.
    if let Some(k) = payload["event_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or(provider_session_id.as_deref())
    {
        let already: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM affiliate_commissions
             WHERE metadata->>'event_id' = $1 OR metadata->>'provider_session_id' = $1
             LIMIT 1",
        )
        .bind(k)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(id) = already {
            return Ok(Json(json!({
                "status": "already-recorded",
                "id": id.to_string(),
            })));
        }
    }

    // ── Attribution ──────────────────────────────────────────────────────────────────────
    // The permanent fleet link is leads.created_by -> affiliates.user_id (the affiliate who
    // captured the lead, whether or not the referral cookie still exists).
    let mut lead_id: Option<Uuid> = payload["lead_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok());
    let mut created_by: Option<Uuid> = None;
    if let Some(id) = lead_id {
        created_by = sqlx::query_scalar("SELECT created_by FROM leads WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    } else if let Some(ref email) = lead_email {
        let row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT id, created_by FROM leads WHERE email = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(email)
        .fetch_optional(&state.pool)
        .await?;
        if let Some((id, by)) = row {
            lead_id = Some(id);
            created_by = by;
        }
    }

    let mut affiliate: Option<(String, Option<f64>, Option<i32>)> = None;
    // PER-PRODUCT FIRST (kanban t_e54fd761, rules 2 & 4). The caller's `affiliate_id` is the
    // referral-link affiliate for THIS product, captured by the sibling app at provision. It wins
    // over the lead's originator so a person referred to a second product by a second affiliate
    // credits THAT affiliate for THAT product — an affiliate for app A takes no credit for app B.
    if let Some(aid) = payload["affiliate_id"].as_str().filter(|s| !s.is_empty()) {
        affiliate = sqlx::query_as(
            "SELECT id, commission_rate::float8, attribution_window_months FROM affiliates
             WHERE id = $1 AND is_active = true LIMIT 1",
        )
        .bind(aid)
        .fetch_optional(&state.pool)
        .await?;
    }
    if affiliate.is_none() {
        // Person-level fallback: the permanent fleet link leads.created_by -> affiliates.user_id
        // (the affiliate who captured the lead, used when the referral cookie is gone and no
        // affiliate_id was recorded at provision). Honoured only if that affiliate exists here —
        // an unknown id must not reach the NOT NULL / FK on affiliate_commissions.
        if let Some(user_id) = created_by {
            affiliate = sqlx::query_as(
                "SELECT id, commission_rate::float8, attribution_window_months FROM affiliates
                 WHERE user_id = $1 AND is_active = true LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await?;
        }
    }
    // The stored rate is deliberately ignored from here on: it is one input among several, and
    // `crate::commission::resolve` is the only thing allowed to decide. Kept in the SELECT so the
    // affiliate lookup itself is unchanged.
    let Some((mut affiliate_id, _stored_rate, mut affiliate_window)) = affiliate else {
        // Nothing was written, so this cannot be a 2xx: a false receipt is what this card is
        // about. The senders are fire-and-forget, so the log line is their only trace.
        tracing::warn!(
            "cross-app conversion NOT recorded (unattributed): source_app={} lead_id={:?} lead_email={:?} affiliate_id={:?}",
            source_app,
            lead_id,
            lead_email,
            payload["affiliate_id"].as_str()
        );
        return Err(AppError::UnprocessableEntity(
            "conversion not attributable: no lead or affiliate matches lead_id, lead_email or affiliate_id"
                .into(),
        ));
    };

    // Product: the caller's product_id when this DB knows it, else the product registered
    // for that source app.
    let mut product_id: Option<Uuid> = payload["product_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok());
    if let Some(pid) = product_id {
        let known: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM affiliate_products WHERE id = $1)")
                .bind(pid)
                .fetch_one(&state.pool)
                .await?;
        if !known {
            product_id = None;
        }
    }
    if product_id.is_none() {
        // The plan (or product) name the caller reported is the plan-aware tiebreak of the ONE
        // resolver both readers share — see src/affiliate_products.rs and migration 075.
        let hint = payload["plan_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| payload["product_name"].as_str().filter(|s| !s.is_empty()));
        product_id =
            crate::affiliate_products::resolve_active_by_source_app(&state.pool, source_app, hint)
                .await?;
    }

    // ── (person, product) attribution — first touch wins, the money event carries THAT product's
    // affiliate (kanban t_e54fd761, rules 2 & 4). ──────────────────────────────────────────────
    if let (Some(lid), Some(pid)) = (lead_id, product_id) {
        // If this pair is already attributed, that affiliate is authoritative: a later affiliate
        // for the same (person, product) is refused by never overwriting the first.
        let stored: Option<(String, Option<i32>)> = sqlx::query_as(
            "SELECT a.id, a.attribution_window_months
               FROM affiliate_attributions aa
               JOIN affiliates a ON a.id = aa.affiliate_id
              WHERE aa.lead_id = $1 AND aa.product_id = $2 LIMIT 1",
        )
        .bind(lid)
        .bind(pid)
        .fetch_optional(&state.pool)
        .await?;
        if let Some((stored_id, stored_window)) = stored {
            affiliate_id = stored_id;
            affiliate_window = stored_window;
        } else {
            // First touch for this pair: record it. ON CONFLICT DO NOTHING keeps first-touch-wins
            // structural even under a concurrent duplicate.
            let _ = sqlx::query(
                "INSERT INTO affiliate_attributions (lead_id, product_id, affiliate_id, tenant_id)
                 VALUES ($1, $2, $3, COALESCE((SELECT tenant_id FROM leads WHERE id = $1),
                                              (SELECT tenant_id FROM affiliates WHERE id = $3)))
                 ON CONFLICT (lead_id, product_id) DO NOTHING",
            )
            .bind(lid)
            .bind(pid)
            .bind(&affiliate_id)
            .execute(&state.pool)
            .await?;
        }
    }

    // THE rate. Before 2026-09-29 this line was `amount * rate.unwrap_or(0.0) / 100.0` reading only
    // `affiliates.commission_rate`, so a product's own rate, a group override and a per-affiliate
    // override were all ignored — and an affiliate with no rate on file earned exactly 0.
    // `resolve` walks, highest first: this affiliate's override -> the product's group rate -> the
    // product's own rate -> the product's legacy rate -> the plan's rate -> the default.
    let resolved = crate::commission::resolve(&state.pool, product_id, Some(&affiliate_id)).await;
    let rate = resolved.rate;
    // THE OFFER DECIDES THE MONEY (kanban t_ef7052c9): a partner offer sold on a flat amount pays that
    // amount, not a percentage of a sale the partner values differently. `offer_commission` reads the
    // shape once and returns the terms with it, so the row's metadata can still explain itself.
    let offer = crate::commission::offer_commission(&state.pool, product_id, amount, rate).await;
    // The attribution window is applied SERVER-SIDE, when the commission is computed (kanban
    // t_e76597e1). Two independent terms both must still be open: the affiliate's OWN snapshot
    // (the value in force when they were approved — NULL = lifetime) and the per-offer window
    // (migration 176 — a partner's contract may be 6 months while the software is lifetime).
    if crate::commission::attribution_expired(&state.pool, lead_id, offer.attribution_window_months)
        .await
        || crate::commission::attribution_expired(&state.pool, lead_id, affiliate_window).await
    {
        tracing::info!(
            "cross-app conversion outside the attribution window: source_app={} product_id={:?} window_months={:?} affiliate_window_months={:?}",
            source_app,
            product_id,
            offer.attribution_window_months,
            affiliate_window
        );
        return Ok(Json(json!({
            "status": "attribution-expired",
            "product_id": product_id.map(|v| v.to_string()),
            "window_months": offer.attribution_window_months,
            "affiliate_window_months": affiliate_window,
        })));
    }
    let commission = offer.amount;
    let metadata = json!({
        "source_app": source_app,
        "event": event,
        "event_id": payload["event_id"].as_str(),
        "provider_session_id": provider_session_id,
        "cookie_id": cookie_id,
        "product_name": payload["product_name"].as_str(),
        "sale_amount": crate::commission::display_f64(amount),
        // Which rule produced this rate, in the row itself, so a payout can be explained long after
        // the rate that produced it has been changed.
        "rate": crate::commission::display_f64(rate),
        "rate_source": resolved.source,
        "rate_explanation": resolved.explanation,
        "rate_group": resolved.group_name,
        // The OFFER's terms at the moment of credit (kanban t_ef7052c9): the book it belongs to, the
        // shape that decided the amount, and how long it is held. Stamped so a later edit to the
        // offer cannot rewrite the history of a sale that already happened.
        "product_origin": offer.origin,
        "commission_type": offer.commission_type,
        "currency": offer.currency,
        "hold_days": offer.hold_days,
    });

    let id = Uuid::new_v4();
    // THE DATABASE DECIDES, NOT A PRE-CHECK (2026-12-11). Two retries arriving together used to pass
    // the SELECT above and both insert. The unique index on `idempotency_key` makes the second
    // insert a no-op; a None here means this purchase is already credited and no money moved.
    let purchase_key = crate::commission::purchase_key(&payload);
    // THE BOOK'S TENANT (measured live 2026-12-12, kanban t_ef7052c9): a partner sale is reported
    // against the AFFILIATE, with no lead, so `(SELECT tenant_id FROM leads WHERE id = NULL)` was NULL
    // and the NOT NULL column turned a legitimate partner conversion into a 500. The lead still wins
    // when there is one (it names the workspace the sale happened in); otherwise the affiliate's own
    // tenant — the workspace that will be paid — is the only correct book.
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO affiliate_commissions (id, affiliate_id, lead_id, product_id, amount, status, metadata, tenant_id, idempotency_key)
         VALUES ($1, $2, $3, $4, $5, 'pending', $6,
                 COALESCE((SELECT tenant_id FROM leads WHERE id = $3),
                          (SELECT tenant_id FROM affiliates WHERE id = $2)), $7)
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
        tracing::info!(
            "cross-app conversion already credited: key={:?} affiliate={} — no second commission",
            purchase_key,
            affiliate_id
        );
        return Ok(Json(json!({
            "status": "already-recorded",
            "purchase_key": purchase_key,
            "affiliate_id": affiliate_id,
        })));
    }

    tracing::info!(
        "cross-app conversion recorded: source_app={} event={} affiliate={} amount={} commission={}",
        source_app,
        event,
        affiliate_id,
        amount,
        commission
    );

    Ok(Json(json!({
        "status": "recorded",
        "id": id.to_string(),
        "affiliate_id": affiliate_id,
        "lead_id": lead_id.map(|v| v.to_string()),
        "product_id": product_id.map(|v| v.to_string()),
        "sale_amount": crate::commission::display_f64(amount),
        "commission": crate::commission::display_f64(commission),
    })))
}
