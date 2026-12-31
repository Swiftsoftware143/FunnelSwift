use axum::{
    extract::State,
    http::{header, StatusCode},
    response::Response,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// GET /api/v1/seo/sitemap.xml — dynamic sitemap
pub async fn sitemap_xml(State(state): State<AppState>) -> Response {
    let base = "https://funnelswift.net";
    let mut urls = Vec::new();

    // Static pages. This file is the one `robots.txt` points a crawler at, so every page the
    // marketing site actually serves has to be in it. Measured live 2026-11-22: the dynamic
    // sitemap carried only the home page, /kinetic, /download-app and /guide, while the served
    // site also has /pricing (the page the business sells from), the two guide pages and the four
    // legal pages — the hand-written www/sitemap.xml lists all eleven, but nothing points a
    // crawler at THAT file, so Google was being told about four pages and none of the prices.
    // The list below mirrors www/sitemap.xml; /pricing leads the commercial pages because it is
    // the one a searcher for "digital business card" should land on.
    urls.push(xml_url(base, "", "weekly", "1.0", None));
    urls.push(xml_url(base, "/kinetic", "weekly", "0.9", None));
    urls.push(xml_url(base, "/pricing", "weekly", "0.9", None));
    // THE SIGNUP DOOR (2026-11-26). Every /pricing card's CTA lands on /signup, and it is the page a
    // searcher for "funnel builder sign up" should be given — yet it was in NEITHER sitemap (this one
    // nor www/sitemap.xml): the legal pages were listed and the conversion page was invisible. One
    // canonical URL, deliberately without `?plan=` (every card's arrival is the same page).
    urls.push(xml_url(base, "/signup", "monthly", "0.9", None));
    urls.push(xml_url(base, "/download-app", "monthly", "0.8", None));
    urls.push(xml_url(base, "/guide", "monthly", "0.7", None));
    urls.push(xml_url(base, "/guide-admin", "monthly", "0.7", None));
    urls.push(xml_url(base, "/guide-affiliate", "monthly", "0.7", None));
    // The Micro Page explainer (kanban t_974569ad): the page that answers a searcher who types
    // "hero page" or "offer page" — one canonical URL, the parenthetical carried in its <title>.
    urls.push(xml_url(base, "/micro-page", "monthly", "0.7", None));
    urls.push(xml_url(base, "/terms", "yearly", "0.3", None));
    urls.push(xml_url(base, "/privacy", "yearly", "0.3", None));
    urls.push(xml_url(base, "/refunds", "yearly", "0.3", None));
    urls.push(xml_url(base, "/cookies", "yearly", "0.3", None));

    // Public kinetic cards
    if let Ok(rows) = sqlx::query(
        // Same phantom column as the card counter: `is_template` does not exist on
        // kinetic_cards, the query errored, `if let Ok(...)` swallowed it and the sitemap
        // silently listed ZERO card pages.
        // Only cards that are PUBLIC: an inactive card, and any fleet/probe fixture, must never
        // be advertised to a crawler (cron 2026-11-01). Three arms, because a probe can arrive
        // through any of them: `tenants.probe_harness` is the authoritative tag written at
        // signup; the address arm covers a row minted at a door that did not write it; the slug
        // arm covers a fixture minted INSIDE an otherwise ordinary workspace — measured live on
        // the funnels arm below, where `zz-probe-funnel-capture` sat in a tenant with no email
        // and no probe tag, so neither of the other two arms could see it.
        "SELECT c.slug, c.updated_at, COALESCE(ts.value #>> '{}', '') AS username \
         FROM kinetic_cards c \
         LEFT JOIN tenants t ON t.id = c.tenant_id \
         LEFT JOIN tenant_settings ts ON ts.tenant_id = c.tenant_id AND ts.key = 'subdomain' \
         WHERE COALESCE(c.slug,'') <> '' AND c.is_active \
           AND COALESCE(c.seo_noindex, false) = false \
           AND COALESCE(c.password_hash,'') = '' \
           AND COALESCE(c.age_gate_type,'') = '' \
           AND c.consent_required = false \
           AND COALESCE(t.probe_harness,'') = '' \
           AND COALESCE(t.email,'') !~* '@(example\\.invalid|maxxspace\\.com)$' \
           AND c.slug !~* '(^|[-_])(probe|test)([-_]|$)' \
         ORDER BY c.updated_at DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    {
        for row in &rows {
            let slug: String = row.try_get("slug").unwrap_or_default();
            // The username model (David, 2026-12-30): a card's canonical address is
            // kntcrd.com/<username>/<slug>; a workspace with no username yet keeps /<slug>.
            let username: String = row.try_get("username").unwrap_or_default();
            // updated_at is `timestamp with time zone`; reading it as NaiveDateTime made
            // Row::get PANIC (sqlx row.rs:72 type mismatch). try_get cannot panic, and the
            // Utc type matches the column.
            let updated: Option<chrono::DateTime<chrono::Utc>> =
                row.try_get("updated_at").unwrap_or(None);
            let lastmod = updated.map(|d| d.format("%Y-%m-%d").to_string());
            let path = if username.is_empty() {
                format!("/{slug}")
            } else {
                format!("/{username}/{slug}")
            };
            urls.push(xml_url(
                "https://kntcrd.com",
                // The card's canonical address, never a redirect: kntcrd.com/<username>/<slug> on
                // the username model (or /<slug> for a workspace with no username yet).
                &path,
                "daily",
                "0.8",
                lastmod,
            ));
        }
    }

    // Public funnels
    if let Ok(rows) = sqlx::query(
        // Same three arms as the card query above, plus `is_active`: this endpoint is the file
        // `robots.txt` points a crawler at, and it was listing EVERY row with a slug — including
        // a retired funnel and the live `zz-probe-funnel-capture` fixture, so the only funnel
        // page Google was told about was a test artefact.
        // A landing page (migration 205) is listed only once it is published and its owner has not
        // ticked "Hide from search engines".
        "SELECT f.slug, f.created_at FROM funnels f \
         LEFT JOIN tenants t ON t.id = f.tenant_id \
         LEFT JOIN landing_pages lp ON lp.funnel_id = f.id \
         WHERE COALESCE(f.slug,'') <> '' AND f.is_active \
           AND (lp.funnel_id IS NULL OR lp.live IS NOT NULL OR lp.had_simple_page) \
           AND COALESCE(lp.live->'seo'->>'noindex', 'false') = 'false' \
           AND COALESCE(f.password_hash,'') = '' \
           AND COALESCE(f.age_gate_type,'') = '' \
           AND f.consent_required = false \
           AND COALESCE(t.probe_harness,'') = '' \
           AND COALESCE(t.email,'') !~* '@(example\\.invalid|maxxspace\\.com)$' \
           AND f.slug !~* '(^|[-_])(probe|test)([-_]|$)' \
         ORDER BY f.created_at DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    {
        // A slug is unique PER WORKSPACE since t_c50db970, so two businesses' `/funnel/spring-promo`
        // are two rows but ONE sitemap URL (the shared host serves the older one). Listing it twice
        // is a duplicate entry a crawler must be told nothing about, so the same address is emitted
        // once.
        let mut seen_slugs: std::collections::HashSet<String> = std::collections::HashSet::new();
        for row in &rows {
            let slug: String = row.try_get("slug").unwrap_or_default();
            if !seen_slugs.insert(slug.clone()) {
                continue;
            }
            // `funnels.created_at` is `timestamp without time zone` (migration 054), because
            // funnel_handler decodes it as NaiveDateTime; decoding it here as DateTime<Utc>
            // was a silent type mismatch whose `unwrap_or(None)` dropped every <lastmod> from
            // the sitemap while still listing the URL (found by the scanner as a new
            // TIMESTAMP row on this line, kanban t_7197ad72).  The kinetic_cards block above
            // keeps DateTime<Utc>: that column really is timestamptz.
            let created: Option<chrono::NaiveDateTime> = row.try_get("created_at").unwrap_or(None);
            let lastmod = created.map(|d| d.format("%Y-%m-%d").to_string());
            urls.push(xml_url(
                base,
                &format!("/funnel/{}", slug),
                "weekly",
                "0.7",
                lastmod,
            ));
        }
    }

    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
{}
</urlset>"#,
        urls.join("\n")
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .body(axum::body::Body::from(body))
        .unwrap()
}

fn xml_url(
    base: &str,
    path: &str,
    changefreq: &str,
    priority: &str,
    lastmod: Option<String>,
) -> String {
    format!(
        r#"  <url>
    <loc>{}{}</loc>
    <changefreq>{}</changefreq>
    <priority>{}</priority>{}
  </url>"#,
        base,
        path,
        changefreq,
        priority,
        lastmod
            .map(|d| format!("\n    <lastmod>{}</lastmod>", d))
            .unwrap_or_default()
    )
}

/// GET /robots.txt — dynamic with configurable crawl rules
pub async fn robots_txt(State(state): State<AppState>) -> Response {
    let base = "https://funnelswift.net";

    // Load crawl-delay from tenant_settings (global key)
    let crawl_delay = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(value::text, '') FROM site_settings WHERE key = 'seo_robots'",
    )
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
    .and_then(|raw| {
        let v = crate::handlers::site_settings_handler::value_from_text(&raw);
        v.get("crawl_delay").map(|d| {
            d.as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| d.to_string())
        })
    })
    .unwrap_or_else(|| "1".to_string());

    let body = format!(
        r#"User-agent: *
Allow: /k/
Allow: /funnel/
Allow: /kinetic
Allow: /download-app
Allow: /guide
Allow: /micro-page
Disallow: /api/
Disallow: /admin
Disallow: /app
Crawl-delay: {}

Sitemap: {}/api/v1/seo/sitemap.xml
"#,
        crawl_delay, base
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=86400")
        .body(axum::body::Body::from(body))
        .unwrap()
}

/// GET /api/v1/seo/settings — get all SEO-related settings
pub async fn get_seo_settings(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    // Platform-wide surface, not tenant data: this reads the GLOBAL `site_settings` rows
    // (`key LIKE 'seo_%'`) that the served marketing site's meta tags come from, and its only
    // caller (`LSEO()` in www-app/index.html) sits behind `if(!U||!U.is_admin) return;`. The
    // extractor here used to be discarded (`_auth`), so any tenant token could read the platform's
    // SEO configuration — the same authenticated-but-not-authorised class as
    // `/api/v1/admin/email-config` (kanban t_9cf378bc). The write arm already checked `is_admin`.
    if !crate::auth::global_auth::is_platform_admin(&auth.role) {
        return Err(AppError::Forbidden("Platform admin role required".into()));
    }
    let rows: Vec<(String, Value)> = sqlx::query_as::<_, (String, String)>(
        "SELECT COALESCE(key, ''), COALESCE(value::text, '') FROM site_settings WHERE key LIKE 'seo_%' ORDER BY key",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("get_seo_settings query failed: {:?}", e))
    .unwrap_or_default()
    .into_iter()
    .map(|(k, raw)| {
        (
            k,
            crate::handlers::site_settings_handler::value_from_text(&raw),
        )
    })
    .collect();

    let mut settings = serde_json::Map::new();
    for (key, value) in rows {
        let short_key = key.strip_prefix("seo_").unwrap_or(&key).to_string();
        settings.insert(short_key, value);
    }
    Ok(Json(Value::Object(settings)))
}

/// PUT /api/v1/seo/settings — update SEO settings
pub async fn update_seo_settings(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    if let Value::Object(obj) = &payload {
        for (k, v) in obj {
            let key = format!("seo_{}", k);
            sqlx::query(
                "INSERT INTO site_settings (id, key, value) VALUES ($1, $2, $3) ON CONFLICT (key) DO UPDATE SET value = $3"
            )
            .bind(uuid::Uuid::new_v4())
            .bind(&key)
            .bind(serde_json::to_string(v).unwrap_or_default())
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(Json(json!({"message": "SEO settings updated"})))
}

/// GET /api/v1/seo/inject — return meta/script tags for SSR injection
pub async fn seo_inject_tags(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let rows: Vec<(String, Value)> = sqlx::query_as::<_, (String, String)>(
        "SELECT COALESCE(key, ''), COALESCE(value::text, '') FROM site_settings WHERE key LIKE 'seo_%' ORDER BY key",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("seo_inject_tags query failed: {:?}", e))
    .unwrap_or_default()
    .into_iter()
    .map(|(k, raw)| {
        (
            k,
            crate::handlers::site_settings_handler::value_from_text(&raw),
        )
    })
    .collect();

    let mut meta_tags = Vec::new();
    let mut script_tags = Vec::new();

    for (key, value) in rows {
        let short = key.strip_prefix("seo_").unwrap_or(&key);
        match short {
            "site_name" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!(
                        "<meta property=\"og:site_name\" content=\"{}\">",
                        v
                    ));
                }
            }
            "description" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!("<meta name=\"description\" content=\"{}\">", v));
                    meta_tags.push(format!(
                        "<meta property=\"og:description\" content=\"{}\">",
                        v
                    ));
                }
            }
            "keywords" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!("<meta name=\"keywords\" content=\"{}\">", v));
                }
            }
            "og_image" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!("<meta property=\"og:image\" content=\"{}\">", v));
                    meta_tags.push(format!(
                        "<meta property=\"twitter:image\" content=\"{}\">",
                        v
                    ));
                }
            }
            "twitter_handle" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!("<meta name=\"twitter:site\" content=\"{}\">", v));
                    meta_tags.push(format!("<meta name=\"twitter:creator\" content=\"{}\">", v));
                }
            }
            "google_analytics" => {
                if let Some(v) = value.as_str() {
                    script_tags.push(format!(
                        "<script async src=\"https://www.googletagmanager.com/gtag/js?id={}\"></script><script>window.dataLayer=window.dataLayer||[];function gtag(){{dataLayer.push(arguments);}}gtag('js',new Date());gtag('config','{}');</script>",
                        v, v
                    ));
                }
            }
            "facebook_pixel" => {
                if let Some(v) = value.as_str() {
                    script_tags.push(format!(
                        "<script>!function(f,b,e,v,n,t,s){{if(f.fbq)return;n=f.fbq=function(){{n.callMethod?n.callMethod.apply(n,arguments):n.queue.push(arguments)}};if(!f._fbq)f._fbq=n;n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}}(window,document,'script','https://connect.facebook.net/en_US/fbevents.js');fbq('init','{}');fbq('track','PageView');</script><noscript><img height=\"1\" width=\"1\" src=\"https://www.facebook.com/tr?id={}&ev=PageView&noscript=1\"/></noscript>",
                        v, v
                    ));
                }
            }
            "site_verification" => {
                if let Some(v) = value.as_str() {
                    meta_tags.push(format!(
                        "<meta name=\"google-site-verification\" content=\"{}\">",
                        v
                    ));
                }
            }
            "schema_type" => {
                // Stored as JSON: {"type":"Organization","name":"...",...}
                let schema_json = serde_json::to_string(&value).unwrap_or_default();
                script_tags.push(format!(
                    "<script type=\"application/ld+json\">{}</script>",
                    schema_json
                ));
            }
            _ => {}
        }
    }

    Ok(Json(json!({
        "meta_tags": meta_tags.join("\n"),
        "script_tags": script_tags.join("\n")
    })))
}
