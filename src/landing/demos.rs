//! Prospect demo sites. Agent Hub (or the admin console) sends a business's public brand; this
//! builds a page from a template with it and answers a private link.
//!
//! * The link is unguessable, `noindex` in the page AND in a header, and stops at `expires_at`.
//! * The page says "Demo prepared for {business}" and its form sends and stores nothing.
//! * FunnelSwift never contacts the prospect. The link goes back to the caller, and a person
//!   decides what to do with it.
//!
//! The door is `/api/v1/admin/demo-sites`: the auth boundary admits a platform-admin session or an
//! API key minted by a platform admin, and refuses every other key with 403.

use super::model::{image, PageDoc, Personal};
use super::render::{self, Ctx, Mode};
use super::{add_funnel, library, pages, refuse, require_admin, stored, switches};
use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::tenant_handler::require_existing_workspace;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

pub const DEFAULT_DAYS: i64 = 30;
const MAX_DAYS: i64 = 180;

/// Under `/funnel/`, which the web server already sends to this app. No customer page can be
/// reached or shadowed here: a funnel link has one segment, and `/submit`, `/reward` and `/unlock`
/// are never 32 hex characters.
fn link(token: &str) -> String {
    format!("https://funnelswift.net/funnel/_demo/{token}")
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewDemo {
    pub business: String,
    pub logo: Option<String>,
    pub primary_color: Option<String>,
    pub accent_color: Option<String>,
    pub services: Vec<String>,
    pub phone: Option<String>,
    pub city: Option<String>,
    pub template_id: Option<Uuid>,
    /// Used when no template is named: that type's full page.
    pub business_type: Option<String>,
    pub days: Option<i64>,
    /// The caller's id for this prospect. The same id refreshes the demo and keeps its link.
    pub external_ref: Option<String>,
}

fn days(raw: Option<i64>) -> AppResult<i64> {
    let d = raw.unwrap_or(DEFAULT_DAYS);
    if (1..=MAX_DAYS).contains(&d) {
        Ok(d)
    } else {
        Err(AppError::BadRequest(format!(
            "days must be between 1 and {MAX_DAYS}"
        )))
    }
}

/// The brand as the page will use it. It was read off someone's website, so a value we can't use
/// is left out and reported instead of failing the demo.
fn brand(b: &NewDemo) -> (Personal, Vec<String>) {
    let mut notes = vec![];
    let clip = |s: &str, n: usize| {
        crate::security::lead_capture::clean_text(s)
            .chars()
            .take(n)
            .collect::<String>()
    };
    let opt = |s: &Option<String>| s.as_deref().unwrap_or("").trim().to_string();
    let mut logo = opt(&b.logo);
    if image(&mut logo, "The logo").is_err() {
        logo.clear();
        notes.push("The logo could not be used, so the page shows the business name.".into());
    }
    let mut colour = |raw: String, which: &str| {
        let mut c = raw;
        if super::model::colour(&mut c, "", which).is_err() {
            notes.push(format!(
                "The {which} colour could not be used, so the template's was kept."
            ));
            c.clear();
        }
        c
    };
    let primary = colour(opt(&b.primary_color), "main");
    let accent = colour(opt(&b.accent_color), "accent");
    let p = Personal {
        name: clip(&b.business, 120),
        city: clip(&opt(&b.city), 80),
        phone: clip(&opt(&b.phone), 40),
        logo,
        primary,
        accent,
        services: b
            .services
            .iter()
            .map(|s| clip(s, 80))
            .filter(|s| !s.is_empty())
            .collect(),
    };
    (p, notes)
}

async fn template(
    state: &AppState,
    tenant_id: Uuid,
    b: &NewDemo,
) -> AppResult<(Uuid, String, PageDoc)> {
    let id = match b.template_id {
        Some(id) => id,
        None => {
            let wanted = b.business_type.as_deref().unwrap_or("general");
            sqlx::query_scalar(
                "SELECT id FROM page_templates WHERE tenant_id IS NULL AND is_published \
                   AND starter_key IN ($1, 'general/website') ORDER BY starter_key = $1 DESC LIMIT 1",
            )
            .bind(format!("{wanted}/website"))
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("No template is published for that business type".into()))?
        }
    };
    let (name, doc) = library::readable(state, tenant_id, id).await?;
    Ok((id, name, doc))
}

type Row = (
    Uuid,
    String,
    Option<String>,
    String,
    String,
    DateTime<Utc>,
    i64,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<Uuid>,
    Option<Uuid>,
    DateTime<Utc>,
);

const ONE_SQL: &str = "SELECT id, token, external_ref, business, template_name, expires_at, views, first_viewed_at, last_viewed_at, live_tenant_id, live_funnel_id, created_at FROM demo_sites WHERE id = $1";
const LIST_SQL: &str = "SELECT id, token, external_ref, business, template_name, expires_at, views, first_viewed_at, last_viewed_at, live_tenant_id, live_funnel_id, created_at FROM demo_sites ORDER BY created_at DESC LIMIT 500";

fn to_json(r: Row) -> Value {
    let status = if r.10.is_some() {
        "live"
    } else if r.5 <= Utc::now() {
        "expired"
    } else {
        "active"
    };
    json!({
        "id": r.0, "url": link(&r.1), "external_ref": r.2, "business": r.3, "template": r.4,
        "expires_at": r.5, "views": r.6, "first_viewed_at": r.7, "last_viewed_at": r.8,
        "live_workspace_id": r.9, "live_page_id": r.10, "created_at": r.11, "status": status,
    })
}

async fn one(state: &AppState, id: Uuid) -> AppResult<Value> {
    sqlx::query_as::<_, Row>(ONE_SQL)
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .map(to_json)
        .ok_or_else(|| AppError::NotFound("Demo not found".into()))
}

async fn ready(auth: &AuthUser, state: &AppState) -> AppResult<Uuid> {
    require_admin(auth)?;
    if !switches(&state.pool).await.prospect_demos {
        return Err(AppError::Forbidden(
            "Prospect demo sites are switched off.".into(),
        ));
    }
    require_existing_workspace(&state.pool, &auth.tenant_id).await
}

/// `POST /api/v1/admin/demo-sites` — build (or refresh) a demo and answer its link.
pub async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<NewDemo>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id = ready(&auth, &state).await?;
    let days = days(body.days)?;
    let (who, notes) = brand(&body);
    if who.name.is_empty() {
        return Err(AppError::BadRequest("business is required".into()));
    }
    let (template_id, template_name, mut doc) = template(&state, tenant_id, &body).await?;
    doc.personalise(&who);
    doc.drop_unfinished();
    doc.seo.noindex = true;
    doc.clean().map_err(refuse)?;
    if doc.blocks.is_empty() {
        return Err(refuse(
            "That template has nothing finished to show. Pick another one.".into(),
        ));
    }
    let external_ref = body
        .external_ref
        .as_deref()
        .map(|r| r.trim().chars().take(200).collect::<String>())
        .filter(|r| !r.is_empty());

    let mut tx = state.pool.begin().await?;
    let mut again: Option<Uuid> = None;
    if let Some(r) = &external_ref {
        // Two presses at once must not make two links for one prospect.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("demo_sites:{tenant_id}:{r}"))
            .execute(&mut *tx)
            .await?;
        again = sqlx::query_scalar(
            "SELECT id FROM demo_sites WHERE tenant_id = $1 AND external_ref = $2 AND live_at IS NULL \
               AND expires_at > now() ORDER BY created_at DESC LIMIT 1",
        )
        .bind(tenant_id)
        .bind(r)
        .fetch_optional(&mut *tx)
        .await?;
    }
    let id = match again {
        Some(id) => {
            sqlx::query(
                "UPDATE demo_sites SET business = $2, template_id = $3, template_name = $4, doc = $5, \
                        expires_at = now() + make_interval(days => $6), updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(&who.name)
            .bind(template_id)
            .bind(&template_name)
            .bind(json!(doc))
            .bind(days as i32)
            .execute(&mut *tx)
            .await?;
            id
        }
        None => {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO demo_sites (id, tenant_id, token, external_ref, business, template_id, template_name, doc, expires_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(days => $9))",
            )
            .bind(id)
            .bind(tenant_id)
            .bind(hex::encode(rand::random::<[u8; 16]>()))
            .bind(&external_ref)
            .bind(&who.name)
            .bind(template_id)
            .bind(&template_name)
            .bind(json!(doc))
            .bind(days as i32)
            .execute(&mut *tx)
            .await?;
            id
        }
    };
    tx.commit().await?;
    let mut out = one(&state, id).await?;
    out["notes"] = json!(notes);
    let code = if again.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((code, Json(out)))
}

/// `GET /api/v1/admin/demo-sites` — newest first.
pub async fn list(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let rows: Vec<Row> = sqlx::query_as(LIST_SQL).fetch_all(&state.pool).await?;
    Ok(Json(json!({
        "demos": rows.into_iter().map(to_json).collect::<Vec<_>>(),
        "default_days": DEFAULT_DAYS,
    })))
}

/// `GET /api/v1/admin/demo-sites/:id` — views and first view, for the caller's own screen.
pub async fn get(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(one(&state, id).await?))
}

/// `DELETE /api/v1/admin/demo-sites/:id` — the link stops working and the brand data is gone. A
/// page already made live is a page of its own and is not touched.
pub async fn delete(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let done = sqlx::query("DELETE FROM demo_sites WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("Demo not found".into()));
    }
    Ok(Json(json!({ "deleted": true })))
}

/// `POST /api/v1/admin/demo-sites/:id/extend` `{days}` — counts from today, and revives an expired one.
pub async fn extend(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    ready(&auth, &state).await?;
    let d = match body.get("days") {
        None => DEFAULT_DAYS,
        Some(v) => {
            days(Some(v.as_i64().ok_or_else(|| {
                AppError::BadRequest("days must be a number".into())
            })?))?
        }
    };
    let done = sqlx::query(
        "UPDATE demo_sites SET expires_at = now() + make_interval(days => $2), updated_at = now() \
         WHERE id = $1 AND live_at IS NULL",
    )
    .bind(id)
    .bind(d as i32)
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        one(&state, id).await?;
        return Err(AppError::Conflict(
            "That demo is already a live page.".into(),
        ));
    }
    Ok(Json(one(&state, id).await?))
}

/// `POST /api/v1/admin/demo-sites/:id/make-live` `{workspace_id, name?}` — the business signed up:
/// put the page in their workspace, published, with a form that captures leads for them. The demo
/// link then opens the live page.
pub async fn make_live(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    ready(&auth, &state).await?;
    let target = body["workspace_id"]
        .as_str()
        .ok_or_else(|| AppError::BadRequest("Pick the workspace this page belongs to".into()))?;
    let target = require_existing_workspace(&state.pool, target).await?;
    let shared = pages::on_shared_host(&state, target).await;
    let mut tx = state.pool.begin().await?;
    let row: Option<(String, Value, bool)> = sqlx::query_as(
        "SELECT business, doc, live_at IS NOT NULL FROM demo_sites WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (business, doc, already) =
        row.ok_or_else(|| AppError::NotFound("Demo not found".into()))?;
    if already {
        return Err(AppError::Conflict(
            "That demo is already a live page.".into(),
        ));
    }
    let mut doc = stored(doc)?;
    doc.seo.noindex = false;
    let name = super::page_name(
        body["name"]
            .as_str()
            .filter(|n| !n.trim().is_empty())
            .or(Some(&business)),
    )?;
    let (page_id, slug) = add_funnel(shared, &mut tx, target, &name, true).await?;
    sqlx::query(
        "INSERT INTO landing_pages (funnel_id, tenant_id, draft, live, published_at) VALUES ($1, $2, $3, $3, now())",
    )
    .bind(page_id)
    .bind(target)
    .bind(json!(doc))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE demo_sites SET live_tenant_id = $2, live_funnel_id = $3, live_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(target)
    .bind(page_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut out = one(&state, id).await?;
    out["page_url"] = json!(pages::public_url(&state, target, &slug).await.0);
    Ok(Json(out))
}

fn private(status: StatusCode, html: String) -> Response {
    (
        status,
        [
            (
                header::HeaderName::from_static("x-robots-tag"),
                "noindex, nofollow, noarchive",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        Html(html),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct ViewQuery {
    /// Set by the console's own Open button, so our looks are not counted as the prospect's.
    preview: Option<String>,
}

type Viewed = (
    Uuid,
    String,
    Value,
    DateTime<Utc>,
    Option<Uuid>,
    Option<Uuid>,
);

/// `GET /funnel/_demo/:token` — what the prospect sees.
pub async fn view(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(q): Query<ViewQuery>,
    headers: HeaderMap,
) -> Response {
    let gone = |code, title: &str, text: &str| private(code, render::message(title, text));
    let row: Result<Option<Viewed>, _> = sqlx::query_as(
        "SELECT id, business, doc, expires_at, live_tenant_id, live_funnel_id FROM demo_sites WHERE token = $1",
    )
    .bind(&token)
    .fetch_optional(&state.pool)
    .await;
    let (id, business, doc, expires_at, live_tenant, live_page) =
        match row {
            Ok(Some(r)) => r,
            Ok(None) => return gone(
                StatusCode::NOT_FOUND,
                "This page isn't here",
                "The link may be incomplete. Try opening it again from the message you received.",
            ),
            Err(e) => {
                tracing::error!("demo lookup failed: {e}");
                return gone(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong",
                    "Please try again in a minute.",
                );
            }
        };
    if let (Some(t), Some(p)) = (live_tenant, live_page) {
        let slug: Option<Option<String>> =
            sqlx::query_scalar("SELECT slug FROM funnels WHERE id = $1")
                .bind(p)
                .fetch_optional(&state.pool)
                .await
                .unwrap_or(None);
        if let Some(slug) = slug.flatten() {
            return Redirect::to(&pages::public_url(&state, t, &slug).await.0).into_response();
        }
    }
    let on = switches(&state.pool).await.prospect_demos;
    let Ok(doc) = stored(doc) else {
        return gone(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong",
            "Please try again in a minute.",
        );
    };
    if live_page.is_some() || expires_at <= Utc::now() || !on {
        return gone(
            StatusCode::GONE,
            "This demo has ended",
            "Reply to the message it came with if you'd like to see it again.",
        );
    }
    if q.preview.is_none() && !crate::handlers::funnel_handler::looks_like_link_preview(&headers) {
        if let Err(e) = sqlx::query(
            "UPDATE demo_sites SET views = views + 1, first_viewed_at = COALESCE(first_viewed_at, now()), \
                    last_viewed_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&state.pool)
        .await
        {
            tracing::warn!(demo = %id, "demo view could not be counted: {e}");
        }
    }
    let html = render::page(
        &doc,
        &Ctx {
            mode: Mode::Demo {
                business: &business,
            },
            canonical: None,
            origin: crate::email::APP_URL,
            noindex: true,
            head: "",
        },
    );
    private(StatusCode::OK, html)
}
