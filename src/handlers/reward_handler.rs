//! "Claim reward" — a kinetic card shows ONE IncentiveSwift reward button. The owner picks the
//! campaign in the editor; the public page fetches that one campaign (never the full list) and a
//! click records an "opened" hand-off. The IncentiveSwift lead-back webhook flips it to "claimed".

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::http::HeaderMap;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use uuid::Uuid;

/// Resolve a card (id, tenant, reward slug, reward name) the same way the card page resolves itself:
/// claimed host first, then account-wide slug. `None` = no such card.
async fn resolve_card(
    state: &AppState,
    slug: &str,
    host: &str,
    headers: &HeaderMap,
) -> AppResult<Option<(Uuid, Uuid, Option<String>, Option<String>)>> {
    let scope = crate::handlers::kinetic_handler::request_scope(state, host, headers).await;
    let row = sqlx::query_as::<_, (Uuid, Uuid, Option<String>, Option<String>)>(
        "SELECT id, tenant_id, reward_campaign_slug, reward_campaign_name FROM kinetic_cards \
         WHERE slug = $1 AND ($2::uuid IS NULL OR tenant_id = $2) \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row)
}

/// `GET /k/:slug/reward` — the card's ONE picked campaign, or `null`. Public (the card page is
/// unauthenticated). Returns only name + public play link; never the workspace's full list, and
/// `null` when no campaign is picked or it has ended/been removed.
pub async fn list_card_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let Some((_card_id, tenant_id, campaign_slug, campaign_name)) =
        resolve_card(&state, &slug, &host, &headers).await?
    else {
        return Ok(Json(json!({ "reward": Value::Null })));
    };
    let Some(campaign_slug) = campaign_slug.filter(|s| !s.trim().is_empty()) else {
        return Ok(Json(json!({ "reward": Value::Null })));
    };
    let campaigns =
        crate::handlers::incentiveswift_handler::campaigns_for_tenant(&state, tenant_id)
            .await?
            .unwrap_or_default();
    let Some(c) = campaigns
        .iter()
        .find(|c| c.get("slug").and_then(|v| v.as_str()) == Some(campaign_slug.as_str()))
    else {
        return Ok(Json(json!({ "reward": Value::Null })));
    };
    let status = c.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if matches!(
        status.to_ascii_lowercase().as_str(),
        "ended" | "inactive" | "paused"
    ) {
        return Ok(Json(json!({ "reward": Value::Null })));
    }
    Ok(Json(json!({ "reward": {
        "slug": c.get("slug").cloned().unwrap_or(Value::Null),
        "name": campaign_name
            .filter(|n| !n.trim().is_empty())
            .map(Value::String)
            .or_else(|| c.get("name").cloned())
            .unwrap_or(Value::Null),
        "link": c.get("link").cloned().unwrap_or(Value::Null),
    }})))
}

/// `POST /k/:slug/reward/claim` — a visitor opens the reward. Records "opened" (NOT "claimed" — the
/// IncentiveSwift lead-back webhook flips it). Rate-limited: one open per email per card per minute.
pub async fn claim_card_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let Some((card_id, tenant_id, campaign_slug, campaign_name)) =
        resolve_card(&state, &slug, &host, &headers).await?
    else {
        return Err(AppError::NotFound("Page not found".into()));
    };
    let Some(campaign_slug) = campaign_slug.filter(|s| !s.trim().is_empty()) else {
        return Err(AppError::Validation(
            "No reward is set for this page.".into(),
        ));
    };
    let email = body
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if email.is_empty() || !email.contains('@') {
        return Err(AppError::Validation(
            "Enter your email address first.".into(),
        ));
    }

    // Rate-limit: one open per email per card per minute.
    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_reward_claims WHERE card_id = $1 AND lead_email = $2 \
         AND opened_at > NOW() - interval '1 minute'",
    )
    .bind(card_id)
    .bind(&email)
    .fetch_one(&state.pool)
    .await?;
    if recent > 0 {
        return Err(AppError::TooManyRequests {
            retry_after_secs: 60,
            message: "You just opened this reward — try again in a minute.".to_string(),
        });
    }

    // Resolve the campaign link server-side (the visitor's payload is never trusted for the link).
    let link = crate::handlers::incentiveswift_handler::campaigns_for_tenant(&state, tenant_id)
        .await?
        .unwrap_or_default()
        .iter()
        .find(|c| c.get("slug").and_then(|v| v.as_str()) == Some(campaign_slug.as_str()))
        .and_then(|c| c.get("link").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();

    sqlx::query(
        "INSERT INTO lead_reward_claims \
         (tenant_id, card_id, lead_email, campaign_slug, campaign_name, campaign_link, status) \
         VALUES ($1, $2, $3, $4, $5, $6, 'opened')",
    )
    .bind(tenant_id)
    .bind(card_id)
    .bind(&email)
    .bind(&campaign_slug)
    .bind(campaign_name)
    .bind(if link.is_empty() {
        None
    } else {
        Some(link.clone())
    })
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({ "status": "opened", "link": link })))
}
