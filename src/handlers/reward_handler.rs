//! "Claim reward" — a kinetic card OR a funnel shows ONE IncentiveSwift reward button. The owner
//! picks the campaign in the editor; the public page fetches that one campaign (never the full
//! list) and a click records an "opened" hand-off. The IncentiveSwift lead-back webhook flips it
//! to "claimed". Rate-limited per email AND per IP AND per source (one open/minute each).

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::http::HeaderMap;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use uuid::Uuid;

/// A resolved reward source: the page's row id, its tenant, and the picked campaign.
struct RewardSource {
    id: Uuid,
    tenant_id: Uuid,
    campaign_slug: Option<String>,
    campaign_name: Option<String>,
    /// the lead_reward_claims column that points at this page: `card_id` or `funnel_id`.
    column: &'static str,
}

/// The client IP (the left-most `x-forwarded-for` value, or empty when absent).
fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

async fn resolve_card(
    state: &AppState,
    slug: &str,
    host: &str,
    headers: &HeaderMap,
) -> AppResult<Option<RewardSource>> {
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
    Ok(row.map(|(id, tenant_id, s, n)| RewardSource {
        id,
        tenant_id,
        campaign_slug: s,
        campaign_name: n,
        column: "card_id",
    }))
}

async fn resolve_funnel(
    state: &AppState,
    slug: &str,
    host: &str,
    headers: &HeaderMap,
) -> AppResult<Option<RewardSource>> {
    let scope = crate::handlers::kinetic_handler::request_scope(state, host, headers).await;
    let row = sqlx::query_as::<_, (Uuid, Uuid, Option<String>, Option<String>)>(
        "SELECT id, tenant_id, reward_campaign_slug, reward_campaign_name FROM funnels \
         WHERE slug = $1 AND ($2::uuid IS NULL OR tenant_id = $2) \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|(id, tenant_id, s, n)| RewardSource {
        id,
        tenant_id,
        campaign_slug: s,
        campaign_name: n,
        column: "funnel_id",
    }))
}

/// The one picked campaign, or `null`. Never the workspace's full list; `null` when no campaign is
/// picked, it is gone, or it has ended.
async fn picked_reward(state: &AppState, src: &RewardSource) -> AppResult<Value> {
    let Some(campaign_slug) = src.campaign_slug.as_ref().filter(|s| !s.trim().is_empty()) else {
        return Ok(Value::Null);
    };
    let campaigns =
        crate::handlers::incentiveswift_handler::campaigns_for_tenant(state, src.tenant_id)
            .await?
            .unwrap_or_default();
    let Some(c) = campaigns
        .iter()
        .find(|c| c.get("slug").and_then(|v| v.as_str()) == Some(campaign_slug.as_str()))
    else {
        return Ok(Value::Null);
    };
    let status = c.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if matches!(
        status.to_ascii_lowercase().as_str(),
        "ended" | "inactive" | "paused"
    ) {
        return Ok(Value::Null);
    }
    Ok(json!({
        "slug": c.get("slug").cloned().unwrap_or(Value::Null),
        "name": src.campaign_name
            .as_ref()
            .filter(|n| !n.trim().is_empty())
            .cloned()
            .map(Value::String)
            .or_else(|| c.get("name").cloned())
            .unwrap_or(Value::Null),
        "link": c.get("link").cloned().unwrap_or(Value::Null),
    }))
}

/// `GET /k/:slug/reward` — the card's one picked campaign, or `null`.
/// `GET /u/:username/:slug/reward` — the nested card address's Claim reward read (David,
/// 2026-12-30). The card is resolved from the slug and this host's workspace.
pub async fn list_card_reward_nested(
    axum::extract::Path((_username, slug)): axum::extract::Path<(String, String)>,
    host: axum::extract::Host,
    state: State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    list_card_reward(axum::extract::Path(slug), host, state, headers).await
}

/// `POST /u/:username/:slug/reward` — the nested card address's Claim reward.
pub async fn claim_card_reward_nested(
    axum::extract::Path((_username, slug)): axum::extract::Path<(String, String)>,
    host: axum::extract::Host,
    state: State<AppState>,
    headers: HeaderMap,
    body: Json<Value>,
) -> AppResult<Json<Value>> {
    claim_card_reward(axum::extract::Path(slug), host, state, headers, body).await
}

pub async fn list_card_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let src = resolve_card(&state, &slug, &host, &headers).await?;
    let reward = match src {
        Some(ref s) => picked_reward(&state, s).await?,
        None => Value::Null,
    };
    Ok(Json(json!({ "reward": reward })))
}

/// `GET /funnel/:slug/reward` — the funnel's one picked campaign, or `null` (thank-you button).
pub async fn list_funnel_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let src = resolve_funnel(&state, &slug, &host, &headers).await?;
    let reward = match src {
        Some(ref s) => picked_reward(&state, s).await?,
        None => Value::Null,
    };
    Ok(Json(json!({ "reward": reward })))
}

/// Shared claim: rate-limit (email + IP + source), record an "opened" hand-off, return the link.
async fn claim(
    state: &AppState,
    headers: &HeaderMap,
    body: &Value,
    src: Option<RewardSource>,
) -> AppResult<Json<Value>> {
    let Some(src) = src else {
        return Err(AppError::NotFound("Page not found".into()));
    };
    let Some(campaign_slug) = src.campaign_slug.as_ref().filter(|s| !s.trim().is_empty()) else {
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
    let ip = client_ip(headers);
    // The source is either a card or a funnel — its id lives in exactly one column.
    let (card_id, funnel_id) = if src.column == "card_id" {
        (Some(src.id), None)
    } else {
        (None, Some(src.id))
    };

    // Rate-limit: one open per email AND per IP AND per source per minute.
    let recent_email: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_reward_claims WHERE (card_id = $1 OR funnel_id = $1) \
         AND lead_email = $2 AND opened_at > NOW() - interval '1 minute'",
    )
    .bind(src.id)
    .bind(&email)
    .fetch_one(&state.pool)
    .await?;
    let recent_ip: i64 = if ip.is_empty() {
        0
    } else {
        sqlx::query_scalar(
            "SELECT count(*) FROM lead_reward_claims WHERE (card_id = $1 OR funnel_id = $1) \
             AND ip = $2 AND opened_at > NOW() - interval '1 minute'",
        )
        .bind(src.id)
        .bind(&ip)
        .fetch_one(&state.pool)
        .await?
    };
    if recent_email > 0 || recent_ip > 0 {
        return Err(AppError::TooManyRequests {
            retry_after_secs: 60,
            message: "You just opened this reward — try again in a minute.".to_string(),
        });
    }

    // Resolve the campaign link server-side (the visitor's payload is never trusted for the link).
    let link = crate::handlers::incentiveswift_handler::campaigns_for_tenant(state, src.tenant_id)
        .await?
        .unwrap_or_default()
        .iter()
        .find(|c| c.get("slug").and_then(|v| v.as_str()) == Some(campaign_slug.as_str()))
        .and_then(|c| c.get("link").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();

    sqlx::query(
        "INSERT INTO lead_reward_claims \
         (tenant_id, card_id, funnel_id, lead_email, ip, campaign_slug, campaign_name, campaign_link, status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'opened')",
    )
    .bind(src.tenant_id)
    .bind(card_id)
    .bind(funnel_id)
    .bind(&email)
    .bind(if ip.is_empty() { None } else { Some(ip) })
    .bind(campaign_slug)
    .bind(
        src.campaign_name
            .as_ref()
            .filter(|n| !n.trim().is_empty())
            .cloned(),
    )
    .bind(if link.is_empty() {
        None
    } else {
        Some(link.clone())
    })
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({ "status": "opened", "link": link })))
}

/// `POST /k/:slug/reward` — a visitor opens the card's reward.
pub async fn claim_card_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let src = resolve_card(&state, &slug, &host, &headers).await?;
    claim(&state, &headers, &body, src).await
}

/// `POST /funnel/:slug/reward` — a visitor opens the funnel's reward (thank-you button).
pub async fn claim_funnel_reward(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let src = resolve_funnel(&state, &slug, &host, &headers).await?;
    claim(&state, &headers, &body, src).await
}
