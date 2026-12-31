//! The template library. Platform templates (`tenant_id` NULL) are written by the super admin and
//! published to every workspace; a workspace saves its own beside them.

use super::model::{Block, BlockKind, Button, Form, Hero, PageDoc};
use super::{need_landing_pages, refuse, require_admin, starters, stored};
use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::tenant_handler::require_existing_workspace;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

const FETCH_SQL: &str = "SELECT id, tenant_id IS NULL AS platform, starter_key IS NOT NULL AS starter, name, description, business_type, is_published, updated_at, doc FROM page_templates WHERE id = $1 AND tenant_id IS NOT DISTINCT FROM $2";
const LIST_SQL: &str = "SELECT id, tenant_id IS NULL AS platform, starter_key IS NOT NULL AS starter, name, description, business_type, is_published, updated_at FROM page_templates WHERE tenant_id = $1 OR (tenant_id IS NULL AND is_published) ORDER BY tenant_id IS NULL, business_type, created_at, name";
const ADMIN_LIST_SQL: &str = "SELECT id, tenant_id IS NULL AS platform, starter_key IS NOT NULL AS starter, name, description, business_type, is_published, updated_at FROM page_templates WHERE tenant_id IS NULL ORDER BY business_type, created_at, name";

/// Whose shelf a request works on: the platform's (super admin) or one workspace's.
#[derive(Clone, Copy)]
enum Shelf {
    Platform,
    Own(Uuid),
}

impl Shelf {
    fn tenant(self) -> Option<Uuid> {
        match self {
            Shelf::Platform => None,
            Shelf::Own(t) => Some(t),
        }
    }
}

fn to_json(r: &sqlx::postgres::PgRow) -> AppResult<Value> {
    Ok(json!({
        "id": r.try_get::<Uuid, _>("id")?,
        "platform": r.try_get::<bool, _>("platform")?,
        "starter": r.try_get::<bool, _>("starter")?,
        "name": r.try_get::<String, _>("name")?,
        "description": r.try_get::<String, _>("description")?,
        "business_type": r.try_get::<String, _>("business_type")?,
        "is_published": r.try_get::<bool, _>("is_published")?,
        "updated_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")?,
    }))
}

fn business_types() -> Vec<Value> {
    starters::verticals()
        .iter()
        .map(|v| json!({ "slug": v.slug, "label": v.label }))
        .collect()
}

/// The page a "start blank" press gives: a headline and a form, ready to fill in.
pub fn blank() -> PageDoc {
    let block = |id: &str, kind| Block {
        id: id.into(),
        hidden: false,
        background: String::new(),
        color: String::new(),
        kind,
    };
    PageDoc {
        blocks: vec![
            block(
                "hero",
                BlockKind::Hero(Hero {
                    heading: "[Say what you do in one line]".into(),
                    text: "[Add a sentence about who it's for]".into(),
                    layout: "split".into(),
                    button: Button {
                        label: "Get in touch".into(),
                        action: "form".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            ),
            block(
                "form",
                BlockKind::Form(Form {
                    heading: "Get in touch".into(),
                    text: "Leave your details and we'll come back to you.".into(),
                    button_label: "Send".into(),
                    thank_you: "Thanks. We'll be in touch soon.".into(),
                    ask_phone: true,
                    ..Default::default()
                }),
            ),
        ],
        ..Default::default()
    }
}

/// A template this workspace may build from: its own, or a published platform one.
pub async fn readable(state: &AppState, tenant_id: Uuid, id: Uuid) -> AppResult<(String, PageDoc)> {
    let row: Option<(String, Value)> = sqlx::query_as(
        "SELECT name, doc FROM page_templates \
         WHERE id = $1 AND (tenant_id = $2 OR (tenant_id IS NULL AND is_published))",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let (name, doc) = row.ok_or_else(|| AppError::NotFound("Template not found".into()))?;
    Ok((name, stored(doc)?))
}

struct Fields {
    name: Option<String>,
    description: Option<String>,
    business_type: Option<String>,
    doc: Option<PageDoc>,
}

fn fields(body: &Value) -> AppResult<Fields> {
    let business_type = body["business_type"].as_str().map(str::to_string);
    if business_type
        .as_deref()
        .is_some_and(|b| !starters::is_business_type(b))
    {
        return Err(AppError::BadRequest(
            "Pick a business type from the list".into(),
        ));
    }
    Ok(Fields {
        name: match body.get("name") {
            Some(v) => Some(super::page_name(v.as_str())?),
            None => None,
        },
        description: body["description"]
            .as_str()
            .map(|d| d.trim().chars().take(300).collect()),
        business_type,
        doc: match body.get("doc") {
            Some(d) => Some(PageDoc::parse(d).map_err(refuse)?),
            None => None,
        },
    })
}

async fn fetch(state: &AppState, shelf: Shelf, id: Uuid) -> AppResult<Value> {
    let r = sqlx::query(FETCH_SQL)
        .bind(id)
        .bind(shelf.tenant())
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Template not found".into()))?;
    let mut v = to_json(&r)?;
    v["doc"] = r.try_get::<Value, _>("doc")?;
    Ok(v)
}

async fn add(state: &AppState, shelf: Shelf, body: &Value) -> AppResult<Value> {
    let f = fields(body)?;
    let name = f
        .name
        .ok_or_else(|| AppError::BadRequest("Give the template a name".into()))?;
    let doc = match (
        f.doc,
        body["from_page"]
            .as_str()
            .or(body["from_template"].as_str()),
    ) {
        (Some(d), _) => d,
        (None, Some(id)) => {
            let id = Uuid::parse_str(id)
                .map_err(|_| AppError::BadRequest("That id is not valid".into()))?;
            // `from_page` copies the caller's own page; `from_template` copies any template on or
            // off the platform shelf, which only the admin route can reach.
            let copied: Option<Value> =
                match shelf {
                    Shelf::Own(t) => sqlx::query_scalar(
                        "SELECT draft FROM landing_pages WHERE funnel_id = $1 AND tenant_id = $2",
                    )
                    .bind(id)
                    .bind(t)
                    .fetch_optional(&state.pool)
                    .await?,
                    Shelf::Platform => {
                        sqlx::query_scalar(
                            "SELECT doc FROM page_templates WHERE id = $1 AND tenant_id IS NULL",
                        )
                        .bind(id)
                        .fetch_optional(&state.pool)
                        .await?
                    }
                };
            stored(
                copied
                    .ok_or_else(|| AppError::NotFound("There is nothing to copy there".into()))?,
            )?
        }
        (None, None) => blank(),
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO page_templates (id, tenant_id, name, description, business_type, doc, is_published) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(shelf.tenant())
    .bind(name)
    .bind(f.description.unwrap_or_default())
    .bind(f.business_type.unwrap_or_else(|| "general".into()))
    .bind(json!(doc))
    // A platform template reaches every workspace, so it starts hidden until the admin publishes it.
    .bind(matches!(shelf, Shelf::Own(_)))
    .execute(&state.pool)
    .await?;
    fetch(state, shelf, id).await
}

async fn change(state: &AppState, shelf: Shelf, id: Uuid, body: &Value) -> AppResult<Value> {
    let f = fields(body)?;
    let publish = match (shelf, body.get("is_published")) {
        (Shelf::Platform, Some(v)) => Some(
            v.as_bool()
                .ok_or_else(|| AppError::BadRequest("is_published must be true or false".into()))?,
        ),
        _ => None,
    };
    let done = sqlx::query(
        "UPDATE page_templates SET name = COALESCE($3, name), description = COALESCE($4, description), \
                business_type = COALESCE($5, business_type), doc = COALESCE($6, doc), \
                is_published = COALESCE($7, is_published), updated_at = now() \
         WHERE id = $1 AND tenant_id IS NOT DISTINCT FROM $2",
    )
    .bind(id)
    .bind(shelf.tenant())
    .bind(f.name)
    .bind(f.description)
    .bind(f.business_type)
    .bind(f.doc.map(|d| json!(d)))
    .bind(publish)
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("Template not found".into()));
    }
    fetch(state, shelf, id).await
}

async fn remove(state: &AppState, shelf: Shelf, id: Uuid) -> AppResult<Json<Value>> {
    let t = fetch(state, shelf, id).await?;
    if t["starter"] == json!(true) {
        // A deleted starter would come back at the next start-up.
        return Err(AppError::Conflict(
            "Built-in templates can't be deleted. Hide it instead.".into(),
        ));
    }
    sqlx::query("DELETE FROM page_templates WHERE id = $1 AND tenant_id IS NOT DISTINCT FROM $2")
        .bind(id)
        .bind(shelf.tenant())
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "deleted": true })))
}

// ── the workspace's side ─────────────────────────────────────────────────────────────────────

async fn own(state: &AppState, auth: &AuthUser) -> AppResult<Shelf> {
    let t = require_existing_workspace(&state.pool, &auth.tenant_id).await?;
    need_landing_pages(state).await?;
    Ok(Shelf::Own(t))
}

/// `GET /api/v1/page-templates` — published platform templates plus the workspace's own.
pub async fn list(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let t = own(&state, &auth).await?.tenant();
    let rows = sqlx::query(LIST_SQL).bind(t).fetch_all(&state.pool).await?;
    let list = rows.iter().map(to_json).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(
        json!({ "templates": list, "business_types": business_types() }),
    ))
}

/// `POST /api/v1/page-templates` `{name, business_type?, from_page | doc}` — save as my template.
pub async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let shelf = own(&state, &auth).await?;
    Ok((StatusCode::CREATED, Json(add(&state, shelf, &body).await?)))
}

/// `GET /api/v1/page-templates/:id` — one of the workspace's own, with its blocks.
pub async fn get(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let shelf = own(&state, &auth).await?;
    Ok(Json(fetch(&state, shelf, id).await?))
}

pub async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let shelf = own(&state, &auth).await?;
    Ok(Json(change(&state, shelf, id, &body).await?))
}

pub async fn delete(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let shelf = own(&state, &auth).await?;
    remove(&state, shelf, id).await
}

// ── the super admin's side ───────────────────────────────────────────────────────────────────

/// `GET /api/v1/admin/page-templates` — the whole platform shelf, hidden ones included.
pub async fn admin_list(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let rows = sqlx::query(ADMIN_LIST_SQL).fetch_all(&state.pool).await?;
    let list = rows.iter().map(to_json).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(
        json!({ "templates": list, "business_types": business_types() }),
    ))
}

pub async fn admin_create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    require_admin(&auth)?;
    Ok((
        StatusCode::CREATED,
        Json(add(&state, Shelf::Platform, &body).await?),
    ))
}

pub async fn admin_get(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(fetch(&state, Shelf::Platform, id).await?))
}

pub async fn admin_update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(change(&state, Shelf::Platform, id, &body).await?))
}

pub async fn admin_delete(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    remove(&state, Shelf::Platform, id).await
}
