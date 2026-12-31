//! Landing pages built from blocks, the template library, and private demo sites for prospects
//! (audit gaps 3.10 and 4.7).
//!
//! * [`model`]    the page document and its rules
//! * [`render`]   document → HTML
//! * [`palette`]  colours that stay readable
//! * [`starters`] the built-in templates, three per business type
//! * [`pages`]    a workspace's own pages: create, edit, publish
//! * [`library`]  templates: the platform's and a workspace's own
//! * [`demos`]    demo sites: made by an admin key, private, expiring
//!
//! A landing page IS a funnel with blocks. The link, own-domain address, pause switch, password /
//! consent / age gates, view count, reward and lead capture are the funnel's, unchanged; this
//! module replaces only what the visitor sees.

pub mod demos;
pub mod library;
pub mod model;
pub mod pages;
pub mod palette;
pub mod render;
pub mod starters;

#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod tests;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The two switches, one `system_settings` row. Both ship ON: neither sends a message, spends
/// money or contacts anyone. Off hides the screens and refuses the writes; pages that are already
/// published keep working, so a switch can never take a customer's live page down.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    pub landing_pages: bool,
    pub prospect_demos: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            landing_pages: true,
            prospect_demos: true,
        }
    }
}

const SETTINGS_KEY: &str = "funnelswift_page_features";

pub async fn switches(pool: &PgPool) -> Switches {
    sqlx::query_scalar::<_, Value>("SELECT value FROM system_settings WHERE key = $1")
        .bind(SETTINGS_KEY)
        .fetch_optional(pool)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "page features: read failed, using the shipped defaults");
            None
        })
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub(crate) fn require_admin(auth: &AuthUser) -> AppResult<()> {
    if auth.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden("Admin access required".into()))
    }
}

/// `GET /api/v1/admin/page-features`
pub async fn get_switches(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    Ok(Json(json!(switches(&state.pool).await)))
}

/// `PUT /api/v1/admin/page-features` — send only the switch that changes.
pub async fn put_switches(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_admin(&auth)?;
    let mut s = switches(&state.pool).await;
    for (key, slot) in [
        ("landing_pages", &mut s.landing_pages),
        ("prospect_demos", &mut s.prospect_demos),
    ] {
        if let Some(v) = body.get(key) {
            *slot = v
                .as_bool()
                .ok_or_else(|| AppError::BadRequest(format!("{key} must be true or false")))?;
        }
    }
    sqlx::query(
        "INSERT INTO system_settings (id, key, value) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(SETTINGS_KEY)
    .bind(json!(s))
    .execute(&state.pool)
    .await?;
    Ok(Json(json!(s)))
}

pub(crate) async fn need_landing_pages(state: &AppState) -> AppResult<()> {
    if switches(&state.pool).await.landing_pages {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Landing pages are switched off.".into(),
        ))
    }
}

pub(crate) fn refuse(sentence: String) -> AppError {
    AppError::UnprocessableEntity(sentence)
}

/// A stored document. It was cleaned on the way in, so a row that no longer parses means the shape
/// changed under it; say so in the log instead of showing a blank page silently.
pub(crate) fn stored(v: Value) -> AppResult<model::PageDoc> {
    serde_json::from_value(v)
        .map_err(|e| AppError::Internal(format!("landing page document could not be read: {e}")))
}

/// Adds a funnel row with a free link, like `funnel_handler::create_funnel` does. The unique index
/// on (tenant_id, slug) decides a race.
///
/// A workspace with no address of its own is served from the shared host, where one name can only
/// open ONE page across every workspace (the oldest). `shared` therefore adds a few random letters,
/// so a new page can never open another business's page, or send it this one's leads.
pub(crate) async fn add_funnel(
    shared: bool,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    name: &str,
    active: bool,
) -> AppResult<(Uuid, String)> {
    let base = match crate::security::display_name::slugify(name) {
        s if s.is_empty() => "page".to_string(),
        s => s,
    };
    let base = if shared {
        format!("{base}-{}", hex::encode(rand::random::<[u8; 3]>()))
    } else {
        base
    };
    let id = Uuid::new_v4();
    for n in 1..=50u32 {
        let slug = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let added = sqlx::query(
            "INSERT INTO funnels (id, tenant_id, name, slug, is_active) VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant_id, slug) DO NOTHING",
        )
        .bind(id)
        .bind(tenant_id)
        .bind(name)
        .bind(&slug)
        .bind(active)
        .execute(&mut **tx)
        .await?;
        if added.rows_affected() == 1 {
            return Ok((id, slug));
        }
    }
    Err(AppError::BadRequest(
        "Could not find a free link for that name. Try a different name.".into(),
    ))
}

pub(crate) fn page_name(raw: Option<&str>) -> AppResult<String> {
    let raw = raw.unwrap_or("").trim();
    if raw.is_empty() {
        return Err(AppError::BadRequest("Give the page a name".into()));
    }
    crate::security::display_name::normalize_capped(raw, 255, "page name")
        .map_err(AppError::BadRequest)
}
