//! A workspace's landing pages. The page is a `funnels` row (link, domain, gates, views, leads);
//! `landing_pages` holds its blocks as a draft and, once published, the copy visitors see.

use super::model::{PageDoc, Personal};
use super::render::{self, Ctx, Mode};
use super::{add_funnel, library, need_landing_pages, page_name, refuse, stored};
use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::{kinetic_handler, tenant_handler::require_existing_workspace};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

/// The page's address on the workspace's own name, the way every funnel link is addressed: a
/// verified custom domain first, then its FunnelSwift subdomain, then the shared host.
pub async fn public_url(state: &AppState, tenant_id: Uuid, slug: &str) -> (String, &'static str) {
    if let Some(d) = kinetic_handler::verified_custom_domain(state, tenant_id).await {
        return (format!("https://{d}/funnel/{slug}"), "custom_domain");
    }
    if let Some(label) = kinetic_handler::live_subdomain(state, tenant_id).await {
        let host = kinetic_handler::address_host(&label);
        return (format!("https://{host}/funnel/{slug}"), "subdomain");
    }
    (format!("https://funnelswift.net/funnel/{slug}"), "shared")
}

/// Is this workspace still on the shared host, with no name of its own?
pub async fn on_shared_host(state: &AppState, tenant_id: Uuid) -> bool {
    public_url(state, tenant_id, "").await.1 == "shared"
}

async fn one(state: &AppState, tenant_id: Uuid, id: Uuid) -> AppResult<Value> {
    let r = sqlx::query(
        "SELECT f.name, COALESCE(f.slug,'') AS slug, f.is_active, f.views, f.reward_campaign_slug, \
                f.reward_campaign_name, p.draft, p.live, p.had_simple_page, p.published_at, p.updated_at, \
                (SELECT count(*) FROM leads l WHERE l.tenant_id = f.tenant_id \
                    AND l.custom_fields->>'funnel_id' = f.id::text) AS leads \
         FROM landing_pages p JOIN funnels f ON f.id = p.funnel_id \
         WHERE p.funnel_id = $1 AND f.tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Page not found".into()))?;
    let draft: Value = r.try_get("draft")?;
    let live: Option<Value> = r.try_get("live")?;
    let slug: String = r.try_get("slug")?;
    let (url, url_kind) = public_url(state, tenant_id, &slug).await;
    let problems = stored(draft.clone())?.problems();
    Ok(json!({
        "id": id,
        "name": r.try_get::<String, _>("name")?,
        "slug": slug,
        "is_active": r.try_get::<bool, _>("is_active")?,
        "views": r.try_get::<i64, _>("views")?,
        "leads": r.try_get::<i64, _>("leads")?,
        "reward_campaign_slug": r.try_get::<Option<String>, _>("reward_campaign_slug")?,
        "reward_campaign_name": r.try_get::<Option<String>, _>("reward_campaign_name")?,
        "published": live.is_some(),
        "unpublished_changes": live.as_ref().is_some_and(|l| *l != draft),
        "had_simple_page": r.try_get::<bool, _>("had_simple_page")?,
        "published_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("published_at")?,
        "updated_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")?,
        "url": url,
        "url_kind": url_kind,
        "problems": problems,
        "draft": draft,
    }))
}

/// `GET /api/v1/landing-pages/:id`
pub async fn get_page(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    Ok(Json(one(&state, tenant_id, id).await?))
}

/// What the workspace has already told us about itself, for the words and colours of a new page.
async fn workspace_brand(state: &AppState, tenant_id: Uuid) -> AppResult<Personal> {
    let brand = crate::branding::load(&state.pool, tenant_id).await;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?;
    let mut p = Personal {
        name: name.unwrap_or_default(),
        ..Default::default()
    };
    if let Some(b) = brand {
        if !b.brand_name.trim().is_empty() {
            p.name = b.brand_name.clone();
        }
        p.logo = b
            .resolve_logo_url(crate::email::APP_URL)
            .unwrap_or_default();
        p.primary = b.brand_color.clone();
    }
    Ok(p)
}

/// `POST /api/v1/landing-pages` `{name, template_id?}` starts a page, or `{funnel_id, template_id?}`
/// adds blocks to a funnel that has the simple page. Nothing is public until Publish.
pub async fn create_page(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    need_landing_pages(&state).await?;
    let uuid = |k: &str| match body.get(k).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(Some)
            .ok_or_else(|| AppError::BadRequest(format!("{k} is not valid"))),
    };
    let mut doc = match uuid("template_id")? {
        Some(t) => library::readable(&state, tenant_id, t).await?.1,
        None => library::blank(),
    };
    doc.personalise(&workspace_brand(&state, tenant_id).await?);
    // Brand values come from settings that other screens wrote; an odd one must not block the page.
    if doc.clean().is_err() {
        doc.brand.logo.clear();
        doc.theme = Default::default();
        doc.clean().map_err(refuse)?;
    }
    let shared = on_shared_host(&state, tenant_id).await;
    let mut tx = state.pool.begin().await?;
    let id = match uuid("funnel_id")? {
        Some(id) => {
            let own: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM funnels WHERE id = $1 AND tenant_id = $2)",
            )
            .bind(id)
            .bind(tenant_id)
            .fetch_one(&mut *tx)
            .await?;
            if !own {
                return Err(AppError::NotFound("Funnel not found".into()));
            }
            id
        }
        // Closed until the first publish, so the old simple form cannot take a lead meanwhile.
        None => {
            add_funnel(
                shared,
                &mut tx,
                tenant_id,
                &page_name(body["name"].as_str())?,
                false,
            )
            .await?
            .0
        }
    };
    let added = sqlx::query(
        "INSERT INTO landing_pages (funnel_id, tenant_id, draft, had_simple_page) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (funnel_id) DO NOTHING",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(json!(doc))
    .bind(body.get("funnel_id").is_some_and(|v| !v.is_null()))
    .execute(&mut *tx)
    .await?;
    if added.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "That page already has blocks. Open it to edit them.".into(),
        ));
    }
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(one(&state, tenant_id, id).await?)))
}

/// `PUT /api/v1/landing-pages/:id` `{doc}` saves the draft. Visitors see no change until Publish.
pub async fn save_page(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    need_landing_pages(&state).await?;
    let doc = PageDoc::parse(&body["doc"]).map_err(refuse)?;
    let done = sqlx::query(
        "UPDATE landing_pages SET draft = $3, updated_at = now() WHERE funnel_id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(json!(doc))
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("Page not found".into()));
    }
    Ok(Json(one(&state, tenant_id, id).await?))
}

/// `POST /api/v1/landing-pages/:id/publish` puts the draft on the page's address. A page with
/// something unfinished is refused, and the sentence says what.
pub async fn publish_page(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    need_landing_pages(&state).await?;
    let mut tx = state.pool.begin().await?;
    let row: Option<(Value, bool)> = sqlx::query_as(
        "SELECT draft, published_at IS NULL AND NOT had_simple_page FROM landing_pages \
         WHERE funnel_id = $1 AND tenant_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((draft, first_time)) = row else {
        return Err(AppError::NotFound("Page not found".into()));
    };
    let problems = stored(draft)?.problems();
    if !problems.is_empty() {
        return Err(refuse(problems.join(" ")));
    }
    sqlx::query(
        "UPDATE landing_pages SET live = draft, published_at = now() WHERE funnel_id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .execute(&mut *tx)
    .await?;
    // Only the FIRST publish opens the page. A page its owner paused later stays paused.
    if first_time {
        sqlx::query("UPDATE funnels SET is_active = true WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(one(&state, tenant_id, id).await?))
}

/// `POST /api/v1/landing-pages/:id/unpublish` takes the blocks off the page's address. The draft
/// stays. A funnel that had the simple page goes back to it.
pub async fn unpublish_page(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    let done =
        sqlx::query("UPDATE landing_pages SET live = NULL WHERE funnel_id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .execute(&state.pool)
            .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("Page not found".into()));
    }
    Ok(Json(one(&state, tenant_id, id).await?))
}

/// `POST /api/v1/landing-pages/preview` `{doc}` or `{template_id}` answers the page as HTML, with
/// what is still unfinished. Nothing is stored and the HTML carries no script.
pub async fn preview(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let doc = match body["template_id"].as_str() {
        Some(t) => {
            let tenant_id = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
            let id = Uuid::parse_str(t)
                .map_err(|_| AppError::BadRequest("template_id is not valid".into()))?;
            let mut doc = library::readable(&state, tenant_id, id).await?.1;
            doc.personalise(&Personal {
                name: "Your business".into(),
                ..Default::default()
            });
            doc
        }
        None => PageDoc::parse(&body["doc"]).map_err(refuse)?,
    };
    let html = render::page(
        &doc,
        &Ctx {
            mode: Mode::Preview,
            canonical: None,
            origin: crate::email::APP_URL,
            noindex: true,
            head: "",
        },
    );
    Ok(Json(json!({ "html": html, "problems": doc.problems() })))
}

/// What the public funnel door should do with a funnel that may have blocks.
pub enum Public {
    /// No blocks to show: render the simple funnel page.
    Simple,
    /// The page exists but was never published: nothing is public at this link yet.
    NotPublished,
    Page(Box<PageDoc>),
}

/// Read by `funnel_handler::render_funnel` after its gates have passed, and by the submit arm.
pub async fn public_page(state: &AppState, funnel_id: Uuid) -> Public {
    let row: Result<Option<(Option<Value>, bool)>, _> =
        sqlx::query_as("SELECT live, had_simple_page FROM landing_pages WHERE funnel_id = $1")
            .bind(funnel_id)
            .fetch_optional(&state.pool)
            .await;
    match row {
        Ok(None) => Public::Simple,
        Ok(Some((None, true))) => Public::Simple,
        Ok(Some((None, false))) => Public::NotPublished,
        Ok(Some((Some(live), _))) => match stored(live) {
            Ok(doc) => Public::Page(Box::new(doc)),
            Err(e) => {
                tracing::error!(funnel = %funnel_id, "landing page falls back to the simple page: {e}");
                Public::Simple
            }
        },
        // A database without migration 205 still serves every funnel it served before.
        Err(e) => {
            tracing::error!(funnel = %funnel_id, "landing page lookup failed: {e}");
            Public::Simple
        }
    }
}

pub struct Served<'a> {
    pub tenant_id: Uuid,
    pub slug: &'a str,
    pub paused: bool,
    pub gated: bool,
    pub head: &'a str,
}

/// The published page as HTML.
pub async fn serve(state: &AppState, doc: &PageDoc, s: &Served<'_>) -> String {
    let (url, _) = public_url(state, s.tenant_id, s.slug).await;
    render::page(
        doc,
        &Ctx {
            mode: Mode::Live {
                slug: s.slug,
                paused: s.paused,
            },
            canonical: Some(&url),
            origin: crate::email::APP_URL,
            noindex: s.gated,
            head: s.head,
        },
    )
}
