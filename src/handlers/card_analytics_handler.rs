// ── Card Analytics + UTM Handler ──
use crate::error::{AppError, AppResult};
use crate::features;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Debug)]
pub struct TrackQuery {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct TrackCardEventRequest {
    pub event_type: String,
    pub user_agent: Option<String>,
    pub referrer_url: Option<String>,
    pub device_type: Option<String>,
    pub screen_size: Option<String>,
    pub click_label: Option<String>,
    pub click_url: Option<String>,
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
    pub error_message: Option<String>,
    /// The visitor's own browser session (2026-11-27). The page's tracker mints one per tab and
    /// keeps it in `sessionStorage`, so two events from the same visitor count as ONE unique visitor
    /// while a second device counts again. Until this field existed the INSERT bound `NULL`
    /// unconditionally, so `unique_visitors` (`COUNT(DISTINCT session_id)` over rows where it is not
    /// null) could never be anything but zero on a screen that displays it.
    pub session_id: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct UpdateCardUtmRequest {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
}

/// Every free-text value this module writes, made storable before it reaches a `text` column.
///
/// A NUL byte is not storable in a Postgres `text` column: the driver answers `invalid byte
/// sequence for encoding "UTF8": 0x00`, the statement fails, and the caller is told nothing useful.
/// Measured live 2026-11-26 on BOTH doors in this file:
/// `PUT /api/v1/card-analytics/<card>/utm` with `utm_campaign = "spring\u0000sale"` answered
/// `500 {"error":"Database error"}` and stored NOTHING — the operator's whole UTM save lost, with
/// no field named — and the public tracker's `POST /card/<id>/track` lost the event the same way,
/// because a visitor's URL can carry `%00` inside any utm parameter.
///
/// These are SCRUBBED, never refused, on the same house rule as the rest of the free-text sweep:
/// UTM values, user agents, referrer and click URLs are machine text where no control character is
/// ever meant, the byte is invisible so there is nothing for the caller to point at, and the rest of
/// the value is still exactly what they meant.
fn storable(value: Option<String>) -> Option<String> {
    value.map(|v| v.chars().filter(|c| !c.is_control()).collect())
}

/// [`storable`] for a value the caller always sends.
fn storable_text(value: String) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}

/// [`storable`] for a label copied out of a page: newlines and tabs are legitimate there, a NUL is
/// not, so only the unstorable byte goes.
fn storable_label(value: Option<String>) -> Option<String> {
    value.map(|v| crate::security::lead_fields::strip_nul(&v))
}

/// Classify a referrer URL into UTM source/medium when no UTMs are present.
/// Returns None if the referrer doesn't match any known pattern.
fn classify_referrer(referrer: &str, device_type: &Option<String>) -> Option<(String, String)> {
    let is_mobile = device_type.as_deref() == Some("mobile");
    let ref_lower = referrer.to_lowercase();

    if ref_lower.is_empty() {
        // No referrer at all — mobile = likely shared via AirDrop/text/QR
        if is_mobile {
            return Some(("direct".into(), "mobile-share".into()));
        }
        // Desktop with no referrer = typed URL, bookmark, or email client
        return Some(("direct".into(), "none".into()));
    }

    // Email clients — check BEFORE search engines (mail.google.com vs google.com/search)
    if ref_lower.contains("mail.google.com")
        || ref_lower.contains("mail.yahoo.com")
        || ref_lower.contains("outlook.live.com")
        || ref_lower.contains("outlook.office.com")
        || ref_lower.contains("mail.proton")
    {
        return Some(("email".into(), "email".into()));
    }

    // Search engines
    if ref_lower.contains("google.com/search") || ref_has_domain(&ref_lower, "google.co") {
        return Some(("google".into(), "organic".into()));
    }
    if ref_lower.contains("bing.com/search") {
        return Some(("bing".into(), "organic".into()));
    }
    if ref_lower.contains("duckduckgo.com") {
        return Some(("duckduckgo".into(), "organic".into()));
    }
    if ref_lower.contains("yahoo.com/search") {
        return Some(("yahoo".into(), "organic".into()));
    }
    if ref_lower.contains("yandex.") {
        return Some(("yandex".into(), "organic".into()));
    }

    // Social media
    if ref_lower.contains("facebook.com") || ref_lower.contains("fb.com") {
        return Some(("facebook".into(), "social".into()));
    }
    if ref_lower.contains("instagram.com") {
        return Some(("instagram".into(), "social".into()));
    }
    if ref_lower.contains("linkedin.com") {
        return Some(("linkedin".into(), "social".into()));
    }
    if ref_has_domain(&ref_lower, "twitter.com")
        || ref_has_domain(&ref_lower, "t.co")
        || ref_has_domain(&ref_lower, "x.com")
    {
        return Some(("twitter".into(), "social".into()));
    }
    if ref_lower.contains("tiktok.com") {
        return Some(("tiktok".into(), "social".into()));
    }
    if ref_lower.contains("reddit.com") {
        return Some(("reddit".into(), "social".into()));
    }
    if ref_lower.contains("pinterest.com") || ref_lower.contains("pin.it") {
        return Some(("pinterest".into(), "social".into()));
    }
    if ref_lower.contains("youtube.com") {
        return Some(("youtube".into(), "social".into()));
    }
    if ref_lower.contains("snapchat.com") {
        return Some(("snapchat".into(), "social".into()));
    }
    if ref_lower.contains("whatsapp.com") {
        return Some(("whatsapp".into(), "social".into()));
    }
    if ref_lower.contains("telegram.org") || ref_lower.contains("t.me") {
        return Some(("telegram".into(), "social".into()));
    }
    if ref_lower.contains("discord.com") || ref_lower.contains("discord.gg") {
        return Some(("discord".into(), "social".into()));
    }
    if ref_lower.contains("slack.com") {
        return Some(("slack".into(), "social".into()));
    }

    // Known sites — use domain as source
    if let Some(domain) = extract_domain_from_url(referrer) {
        return Some((domain, "referral".into()));
    }

    None
}

/// Extract a clean domain from a URL string for referral attribution.
fn extract_domain_from_url(url: &str) -> Option<String> {
    let without_proto = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    let domain = without_proto.split('/').next().unwrap_or(without_proto);
    if domain.is_empty() || domain.contains(' ') {
        return None;
    }
    Some(domain.to_string())
}

/// Country of the connection, taken from the edge that terminated it (kanban t_0534f248).
///
/// `kinetic_card_locations` shipped in migration 028 with a unique index built on
/// `(card_id, country, COALESCE(region,''), COALESCE(city,''))` and two readers
/// (`get_card_analytics`, `get_tenant_analytics`) — but no writer anywhere in the fleet,
/// so "🌍 Top Locations" could never populate. Cloudflare terminates every public request
/// for this app, and Cloudflare sets `CF-IPCountry` (ISO-3166 alpha-2) on all plans, so the
/// country costs nothing: no new dependency, no mmdb in the image, no licence, and the
/// visitor's IP is still never stored (mig 028's "Location (from IP — anonymous)" intent).
/// City/region stay NULL — Cloudflare only exposes those on Enterprise, and the index was
/// written NULL-safe precisely so a country-only row is a first-class row.
///
/// Only a well-formed 2-letter code is accepted, so a client cannot plant arbitrary text
/// here; `XX` is Cloudflare's "unknown" and `T1` its Tor marker, neither of which is a country.
pub(crate) fn edge_country(headers: &axum::http::HeaderMap) -> Option<String> {
    for name in ["cf-ipcountry", "x-vercel-ip-country", "x-country-code"] {
        if let Some(raw) = headers.get(name).and_then(|v| v.to_str().ok()) {
            let code = raw.trim().to_ascii_uppercase();
            if code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()) && code != "XX" {
                return Some(code);
            }
        }
    }
    None
}

pub async fn track_card_event(
    Path(card_id): Path<Uuid>,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<TrackCardEventRequest>,
) -> (axum::http::StatusCode, Json<serde_json::Value>) {
    // Find tenant from card
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
        .bind(card_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| tracing::error!("track_card_event card lookup failed: {:?}", e))
        .unwrap_or_default();

    let tenant_id = match row {
        Some((tid,)) => tid,
        None => {
            return (
                axum::http::StatusCode::OK,
                Json(serde_json::json!({"status":"ignored","reason":"card_not_found"})),
            )
        }
    };

    let event_id = Uuid::new_v4();
    // A visitor's URL, referrer and click text all reach these columns verbatim; scrub the
    // unstorable byte once, here, so the event row and the rollups below all get the same value.
    let event_type = storable_text(payload.event_type.clone());

    // Use UTM from payload (JS tracker parses URL params)
    let mut utm_source = storable(payload.utm_source.clone());
    let mut utm_medium = storable(payload.utm_medium.clone());
    let utm_campaign = storable(payload.utm_campaign.clone());
    let utm_content = storable(payload.utm_content.clone());
    let utm_term = storable(payload.utm_term.clone());
    let referrer_url = storable(payload.referrer_url.clone());
    let device_type = storable(payload.device_type.clone());
    let screen_size = storable(payload.screen_size.clone());
    let click_label = storable_label(payload.click_label.clone());
    let click_url = storable(payload.click_url.clone());
    // The tracker's session id survives only as a bounded token: letters, digits, dash and
    // underscore, at most 64 characters. Anything else is dropped, so a client cannot plant free
    // text here and one visitor cannot smuggle a second identity in with punctuation.
    let session_id: Option<String> = storable(payload.session_id.clone())
        .map(|s| {
            s.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(64)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());

    // Referrer-based attribution fallback — when no UTMs are present,
    // classify traffic by referrer URL so mobile shares and direct links
    // still show up as attributed traffic in analytics.
    if utm_source.is_none() {
        let ref_url = referrer_url.clone().unwrap_or_default().to_lowercase();
        if let Some((src, med)) = classify_referrer(&ref_url, &device_type) {
            utm_source = Some(src);
            utm_medium = Some(med);
        }
    }

    // Parse browser/OS from user agent
    let ua = storable(payload.user_agent.clone()).unwrap_or_default();
    let (browser_family, os_family) = parse_user_agent(&ua);

    // Geography comes from the edge that terminated the connection, never from the payload
    // (kanban t_0534f248) — see `edge_country`.
    let country = edge_country(&headers);

    // Insert raw event
    sqlx::query(
        "INSERT INTO kinetic_card_events (id, card_id, tenant_id, event_type, utm_source, utm_medium, utm_campaign, utm_content, utm_term, user_agent, browser_family, os_family, referrer_url, device_type, screen_size, click_label, click_url, ip_address, session_id, country) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)"
    )
    .bind(event_id)
    .bind(card_id)
    .bind(tenant_id)
    .bind(&event_type)
    .bind(&utm_source)
    .bind(&utm_medium)
    .bind(&utm_campaign)
    .bind(&utm_content)
    .bind(&utm_term)
    .bind(&ua)
    .bind(&browser_family)
    .bind(&os_family)
    .bind(&referrer_url)
    .bind(&device_type)
    .bind(&screen_size)
    .bind(&click_label)
    .bind(&click_url)
    .bind(Option::<String>::None) // ip_address — skip for privacy
    .bind(&session_id) // session_id — the tracker's per-visitor id
    .bind(&country) // country — from CF-IPCountry (kanban t_0534f248)
    .execute(&state.pool)
    .await
    .map_err(|e| tracing::error!("track_card_event insert error: {:?}", e))
    .unwrap_or_default();

    // Upsert daily stats
    let today = chrono::Utc::now().date_naive();
    let is_view = event_type == "view";
    let is_click =
        event_type == "click" || event_type == "button_click" || event_type == "link_click";
    let is_share = event_type == "share";

    sqlx::query(
        "INSERT INTO kinetic_card_daily_stats (id, card_id, tenant_id, stat_date, views, clicks, shares, utm_source, utm_medium, utm_campaign) VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (card_id, stat_date, (COALESCE(utm_source, '')), (COALESCE(utm_medium, '')), (COALESCE(utm_campaign, ''))) DO UPDATE SET views = kinetic_card_daily_stats.views + $4, clicks = kinetic_card_daily_stats.clicks + $5, shares = kinetic_card_daily_stats.shares + $6"
    )
    .bind(card_id)
    .bind(tenant_id)
    .bind(today)
    .bind(if is_view { 1 } else { 0 })
    .bind(if is_click { 1 } else { 0 })
    .bind(if is_share { 1 } else { 0 })
    .bind(&utm_source)
    .bind(&utm_medium)
    .bind(&utm_campaign)
    .execute(&state.pool)
    .await
    .map_err(|e| tracing::error!("daily_stats insert error: {:?}", e))
    .unwrap_or_default();

    // Upsert the location rollup — the ONE writer of kinetic_card_locations (kanban t_0534f248).
    // Same shape as the daily_stats arm above: one row per key, incremented in place on the
    // table's own NULL-safe unique index (card_id, country, COALESCE(region,''), COALESCE(city,'')).
    // Only for a `view`, matching what `view_count` and the daily stats' `views` column mean.
    // A row with no country is skipped rather than written with a placeholder: the admin
    // "Top Locations" block reads real geography, and a starved table is honest where
    // "Unknown" rows would be inventable. country is NOT NULL, so there is no third option.
    if is_view {
        if let Some(cc) = country.as_deref() {
            sqlx::query(
                "INSERT INTO kinetic_card_locations (id, card_id, tenant_id, country, region, city, view_count, last_seen) VALUES (gen_random_uuid(), $1, $2, $3, NULL, NULL, 1, now()) ON CONFLICT (card_id, country, COALESCE(region,''), COALESCE(city,'')) DO UPDATE SET view_count = kinetic_card_locations.view_count + 1, last_seen = now()"
            )
            .bind(card_id)
            .bind(tenant_id)
            .bind(cc)
            .execute(&state.pool)
            .await
            .map_err(|e| tracing::error!("locations upsert error: {:?}", e))
            .unwrap_or_default();
        }
    }

    (
        axum::http::StatusCode::OK,
        Json(serde_json::json!({"status":"ok","event_id":event_id.to_string()})),
    )
}

// ── Get card-specific analytics ──
#[derive(Serialize, Default)]
#[serde(default)]
pub struct CardAnalyticsResponse {
    pub card_id: String,
    pub card_title: String,
    pub total_views: i64,
    pub total_clicks: i64,
    pub total_shares: i64,
    /// Exits: the card page reports one when the visitor leaves (`leave`). Until migration 147 the
    /// CHECK refused that type, so this counted nothing and every visit lost its exit to an ERROR
    /// line — the number is new, not a recount.
    pub total_leaves: i64,
    pub unique_visitors: i64,
    pub today_views: i64,
    pub this_week_views: i64,
    pub utm_sources: Vec<UtmSourceRow>,
    pub top_locations: Vec<LocationRow>,
    pub daily_stats: Vec<DailyStatsRow>,
    pub events_by_type: Vec<EventTypeRow>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct UtmSourceRow {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub count: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct LocationRow {
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub count: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct DailyStatsRow {
    pub date: Option<chrono::NaiveDate>,
    pub views: Option<i64>,
    pub clicks: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct EventTypeRow {
    pub event_type: Option<String>,
    pub count: Option<i64>,
}

pub async fn get_card_analytics(
    auth: crate::auth::middleware::AuthUser,
    Path(card_id): Path<Uuid>,
    State(state): State<AppState>,
) -> AppResult<Json<CardAnalyticsResponse>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    features::enforce_feature_flag(&state, tenant_id, "has_analytics", "Analytics").await?;
    // Verify the card exists AND belongs to the caller's tenant
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id=$1 AND tenant_id=$2)",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await?;

    if !exists {
        return Err(AppError::NotFound("Card not found".into()));
    }

    let total_views: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type='view'",
    )
    .bind(card_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let total_clicks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type IN ('click','button_click','link_click')"
    ).bind(card_id).fetch_one(&state.pool).await.unwrap_or(0);

    let total_shares: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type='share'",
    )
    .bind(card_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    // Exits — the type the card page already sends on visibilitychange (migration 147 accepts it).
    // Counted here so the console can say how many visits ended without a click.
    let total_leaves: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type='leave'",
    )
    .bind(card_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let unique_visitors: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT session_id) FROM kinetic_card_events WHERE card_id=$1 AND session_id IS NOT NULL"
    ).bind(card_id).fetch_one(&state.pool).await.unwrap_or(0);

    // Both counters are the WORKSPACE's calendar (`report_clock`), not the database's UTC day/week.
    let tz = crate::report_clock::report_tz();
    let today_views: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type='view' \
         AND (created_at AT TIME ZONE $2::text)::date = (now() AT TIME ZONE $2::text)::date",
    )
    .bind(card_id)
    .bind(&tz)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let this_week_views: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE card_id=$1 AND event_type='view' \
         AND created_at >= (date_trunc('week', now() AT TIME ZONE $2::text) AT TIME ZONE $2::text)",
    )
    .bind(card_id)
    .bind(&tz)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let utm_sources: Vec<UtmSourceRow> = sqlx::query_as(
        "SELECT utm_source, utm_medium, utm_campaign, COUNT(*) as count FROM kinetic_card_events WHERE card_id=$1 AND utm_source IS NOT NULL GROUP BY utm_source, utm_medium, utm_campaign ORDER BY count DESC LIMIT 10"
    )
    .bind(card_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("card_analytics utm_sources query failed: {:?}", e))
    .unwrap_or_default();

    // kinetic_card_locations.view_count is INTEGER (INT4) while LocationRow.count is
    // Option<i64>, which sqlx decodes as INT8 only -- so the first row failed to decode,
    // the error was logged and unwrap_or_default() rendered it as `top_locations: []`
    // for every card (kanban t_093024d2). Cast in SQL, matching the daily_stats arm below
    // and the tenant-wide top_countries below (SUM(int4) -> INT8 into the same struct).
    let top_locations: Vec<LocationRow> = sqlx::query_as(
        "SELECT country, region, city, view_count::bigint as count FROM kinetic_card_locations WHERE card_id=$1 ORDER BY view_count DESC LIMIT 20"
    )
    .bind(card_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("card_analytics top_locations query failed: {:?}", e))
    .unwrap_or_default();

    // views/clicks are INTEGER (INT4) in kinetic_card_daily_stats while DailyStatsRow holds
    // Option<i64>, which sqlx decodes as INT8 only -- so no row ever decoded and
    // unwrap_or_default() reported it as `daily_stats: []` (kanban t_4385aa2c). Cast in SQL: the
    // tenant-wide daily_trend below returns SUM(views)/SUM(clicks) as INT8 into the same struct.
    let daily_stats: Vec<DailyStatsRow> = sqlx::query_as(
        // ONE POINT PER DAY (2026-11-27, migration 149). The rollup's key is the NULL-safe
        // (card, day, coalesce(utm…)) triple, so direct traffic used to insert a NEW row per event
        // instead of incrementing the day's row: this query returned one point per event, the chart
        // drew them as separate days, and `LIMIT 30` could not reach 30 days back. Summing by date
        // here keeps a correct trend even for rows written before the migration was applied.
        "SELECT stat_date as date, SUM(views)::bigint as views, SUM(clicks)::bigint as clicks FROM kinetic_card_daily_stats WHERE card_id=$1 GROUP BY stat_date ORDER BY stat_date DESC LIMIT 30"
    )
    .bind(card_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| {
        tracing::error!(
            "card_analytics daily_stats decode failed for card {}: {:?}",
            card_id,
            e
        )
    })
    .unwrap_or_default();

    let events_by_type: Vec<EventTypeRow> = sqlx::query_as(
        "SELECT event_type, COUNT(*) as count FROM kinetic_card_events WHERE card_id=$1 GROUP BY event_type ORDER BY count DESC"
    )
    .bind(card_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("card_analytics events_by_type query failed: {:?}", e))
    .unwrap_or_default();

    Ok(Json(CardAnalyticsResponse {
        card_id: card_id.to_string(),
        card_title: String::new(), // Will be populated from the card data if loaded
        total_views,
        total_clicks,
        total_shares,
        total_leaves,
        unique_visitors,
        today_views,
        this_week_views,
        utm_sources,
        top_locations,
        daily_stats,
        events_by_type,
    }))
}

// ── Tenant analytics overview ──
#[derive(Serialize, Default, sqlx::FromRow)]
#[serde(default)]
pub struct TenantAnalyticsSummary {
    pub total_cards: i64,
    pub active_cards: i64,
    pub total_views: i64,
    pub total_clicks: i64,
    pub unique_visitors: i64,
    /// Visits that ended without a click, across every card in the workspace — the tenant-level twin
    /// of one card's own `total_leaves`. The `leave` event type only became storable in migration
    /// 147, so this is the roll-up the per-card panel can finally contribute to.
    pub total_leaves: i64,
    /// Shares recorded against the workspace's cards, from the same daily-stats rollup the table
    /// below reads, so the screen's own copy ("views, clicks and shares") names a real total.
    pub total_shares: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top_cards: Vec<CardPerformanceRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top_countries: Vec<LocationRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub daily_trend: Vec<DailyStatsRow>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct CardPerformanceRow {
    pub card_id: Option<Uuid>,
    pub card_title: Option<String>,
    pub card_type: Option<String>,
    pub views: Option<i64>,
    pub clicks: Option<i64>,
    pub shares: Option<i64>,
}

pub async fn get_tenant_analytics(
    State(state): State<AppState>,
    auth: crate::auth::middleware::AuthUser,
) -> AppResult<Json<TenantAnalyticsSummary>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    features::enforce_feature_flag(&state, tenant_id, "has_analytics", "Analytics").await?;

    let total_cards: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM kinetic_cards WHERE tenant_id=$1")
            .bind(tenant_id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);

    let active_cards: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_cards WHERE tenant_id=$1 AND is_active=true",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let total_views: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(views), 0) FROM kinetic_card_daily_stats WHERE tenant_id=$1",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let total_clicks: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(clicks), 0) FROM kinetic_card_daily_stats WHERE tenant_id=$1",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let unique_visitors: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT session_id) FROM kinetic_card_events WHERE tenant_id=$1 AND session_id IS NOT NULL"
    ).bind(tenant_id).fetch_one(&state.pool).await.unwrap_or(0);

    let total_shares: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(shares), 0) FROM kinetic_card_daily_stats WHERE tenant_id=$1",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    // `leave` is the card page's own exit event (migration 147). A workspace whose traffic predates
    // it simply reads 0 here, which is honest: nothing was recorded to count.
    let total_leaves: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kinetic_card_events WHERE tenant_id=$1 AND event_type='leave'",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let top_cards: Vec<CardPerformanceRow> = sqlx::query_as(
        // kanban t_747b4dd6 — this aliases `kinetic_cards.template_type` as `card_type`. Same column,
        // same value space (the canonical card types declared in `crate::card_types`), so the JSON key
        // is left alone: it is the *name* that differs, not the vocabulary, the column is already the
        // card type, and renaming a response key of a `has_api` plan's analytics payload would break
        // consumers for no gain.
        "SELECT k.id as card_id, k.title as card_title, k.template_type as card_type,
                COALESCE(d.views, 0) as views, COALESCE(d.clicks, 0) as clicks, COALESCE(d.shares, 0) as shares
         FROM kinetic_cards k
         LEFT JOIN (SELECT card_id, SUM(views) as views, SUM(clicks) as clicks, SUM(shares) as shares
                    FROM kinetic_card_daily_stats GROUP BY card_id) d ON d.card_id = k.id
         WHERE k.tenant_id = $1
         ORDER BY views DESC LIMIT 10"
         )
         .bind(tenant_id)
         .fetch_all(&state.pool)
         .await
         .map_err(|e| tracing::error!("tenant_analytics top_cards query failed: {:?}", e))
         .unwrap_or_default();

    let top_countries: Vec<LocationRow> = sqlx::query_as(
        "SELECT country, region, city, SUM(view_count) as count FROM kinetic_card_locations WHERE tenant_id=$1 GROUP BY country, region, city ORDER BY count DESC LIMIT 20"
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("tenant_analytics top_countries query failed: {:?}", e))
    .unwrap_or_default();

    let daily_trend: Vec<DailyStatsRow> = sqlx::query_as(
        "SELECT stat_date as date, SUM(views) as views, SUM(clicks) as clicks FROM kinetic_card_daily_stats WHERE tenant_id=$1 GROUP BY stat_date ORDER BY stat_date DESC LIMIT 30"
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("tenant_analytics daily_trend query failed: {:?}", e))
    .unwrap_or_default();

    Ok(Json(TenantAnalyticsSummary {
        total_cards,
        active_cards,
        total_views,
        total_clicks,
        unique_visitors,
        total_leaves,
        total_shares,
        top_cards,
        top_countries,
        daily_trend,
    }))
}

// ── UTM management ──
pub async fn update_card_utm(
    Path(card_id): Path<Uuid>,
    State(state): State<AppState>,
    auth: crate::auth::middleware::AuthUser,
    Json(payload): Json<UpdateCardUtmRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // Scrubbed, not refused: a pasted control character is invisible, so there is nothing for the
    // operator to correct and no field to name — but bound as-is it failed the statement and the
    // whole save was lost with a raw 500 (measured live 2026-11-26, see `storable`).
    let utm_source = storable(payload.utm_source);
    let utm_medium = storable(payload.utm_medium);
    let utm_campaign = storable(payload.utm_campaign);
    let utm_content = storable(payload.utm_content);
    let utm_term = storable(payload.utm_term);

    let result = sqlx::query(
        "UPDATE kinetic_cards SET utm_source=$3, utm_medium=$4, utm_campaign=$5, utm_content=$6, utm_term=$7 WHERE id=$1 AND tenant_id=$2"
    )
    .bind(card_id)
    .bind(tenant_id)
    .bind(&utm_source)
    .bind(&utm_medium)
    .bind(&utm_campaign)
    .bind(&utm_content)
    .bind(&utm_term)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Card not found".into()));
    }

    Ok(Json(serde_json::json!({"status":"ok"})))
}

pub async fn get_card_tracking_url(
    Path(card_id): Path<Uuid>,
    State(state): State<AppState>,
    auth: crate::auth::middleware::AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let row: Option<(String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT slug, utm_source, utm_medium, utm_campaign, utm_content, utm_term FROM kinetic_cards WHERE id=$1 AND tenant_id=$2"
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;

    let (slug, utm_source, utm_medium, utm_campaign, utm_content, utm_term) =
        row.ok_or_else(|| AppError::NotFound("Card not found".into()))?;

    // The card's public address on the username model (David, 2026-12-30): a workspace with a
    // username publishes every card at kntcrd.com/<username>/<slug>; one with no username yet
    // keeps the old spelling so a generated tracking link still resolves.
    let username: Option<String> = sqlx::query_scalar(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'subdomain' AND COALESCE(value #>> '{}', '') <> ''",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);
    let mut url = match username {
        Some(u) => format!("https://kntcrd.com/{}/{}", u, slug),
        None => {
            format!("https://kntcrd.com/k/{}", slug)
        }
    };
    let mut params = vec![];
    if let Some(ref s) = utm_source {
        params.push(format!("utm_source={}", pct_encode(s)));
    }
    if let Some(ref s) = utm_medium {
        params.push(format!("utm_medium={}", pct_encode(s)));
    }
    if let Some(ref s) = utm_campaign {
        params.push(format!("utm_campaign={}", pct_encode(s)));
    }
    if let Some(ref s) = utm_content {
        params.push(format!("utm_content={}", pct_encode(s)));
    }
    if let Some(ref s) = utm_term {
        params.push(format!("utm_term={}", pct_encode(s)));
    }
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }

    // The labels are returned WITH the link (2026-10-26). This is the only read that carries the
    // card's stored UTM fields — the card list does not include them — and without them the console
    // editor opened blank and its first Save overwrote four stored labels with nulls (measured: a
    // blank form wiped utm_source/medium/campaign/content in one press). The SELECT above already
    // fetches them; they were simply not in the answer.
    Ok(Json(serde_json::json!({
        "tracking_url": url,
        "slug": slug,
        "utm_source": utm_source,
        "utm_medium": utm_medium,
        "utm_campaign": utm_campaign,
        "utm_content": utm_content,
        "utm_term": utm_term
    })))
}

// ── Helpers ──
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Domain-boundary match — avoids substring false-positives like "x.com" matching "netflix.com".
fn ref_has_domain(ref_lower: &str, domain: &str) -> bool {
    ref_lower == domain
        || ref_lower.ends_with(&format!(".{domain}"))
        || ref_lower.contains(&format!("//{domain}"))
        || ref_lower.contains(&format!("{domain}/"))
}

pub(crate) fn parse_user_agent(ua: &str) -> (Option<String>, Option<String>) {
    let ua_lower = ua.to_lowercase();
    let browser = if ua_lower.contains("firefox") {
        Some("Firefox".into())
    } else if ua_lower.contains("edg") {
        Some("Edge".into())
    } else if ua_lower.contains("chrome") && !ua_lower.contains("edg") {
        Some("Chrome".into())
    } else if ua_lower.contains("safari") && !ua_lower.contains("chrome") {
        Some("Safari".into())
    } else if ua_lower.contains("opera") {
        Some("Opera".into())
    } else {
        None
    };

    let os = if ua_lower.contains("windows") {
        Some("Windows".into())
    } else if ua_lower.contains("mac os") || ua_lower.contains("macos") {
        Some("macOS".into())
    } else if ua_lower.contains("linux") && !ua_lower.contains("android") {
        Some("Linux".into())
    } else if ua_lower.contains("android") {
        Some("Android".into())
    } else if ua_lower.contains("iphone") || ua_lower.contains("ipad") || ua_lower.contains("ios") {
        Some("iOS".into())
    } else {
        None
    };

    (browser, os)
}

#[cfg(test)]
mod storable_tests {
    use super::*;

    /// The defect this guards: measured live 2026-11-26, `utm_campaign = "spring\u{0}sale"`
    /// answered `500 {"error":"Database error"}` on the panel save and lost the public event.
    #[test]
    fn an_unstorable_byte_is_dropped_and_the_rest_of_the_value_kept() {
        assert_eq!(
            storable(Some("spring\u{0}sale".to_string())).as_deref(),
            Some("springsale")
        );
        assert_eq!(storable(None), None);
        assert_eq!(storable_text("google\u{0}".to_string()), "google");
        // A visible value is untouched, so nothing that used to store is changed.
        assert_eq!(
            storable(Some("email newsletter".to_string())).as_deref(),
            Some("email newsletter")
        );
    }

    /// A link's own visible text is legitimate multi-line text: only the NUL goes.
    #[test]
    fn a_click_label_keeps_its_newlines_but_loses_a_nul() {
        assert_eq!(
            storable_label(Some("Read\nmore\u{0}".to_string())).as_deref(),
            Some("Read\nmore")
        );
    }
}
