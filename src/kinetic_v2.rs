//! Kinetic Cards v2 host: the one `KineticHost` implementation for FunnelSwift, wired to the
//! real `kinetic_cards` / `leads` tables and the app's own session decode (session JWT first,
//! then a durable API key). The crate is in `crates/kinetic-cards` and ships its own routes;
//! this module owns the host, the one shared `Kinetic` handle, and the two dispatch points that
//! keep the existing `/k/:slug` page and `/k/:slug/lead` handlers serving BOTH legacy cards
//! (layout_version 1) and migrated v2 cards (layout_version 2 with `content_v2`).

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::body::Bytes;
use axum::extract::{Host, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use kinetic_cards::http::{
    editor_router, Config, Editor, IncentiveCampaign, IncentiveStatus, Kinetic, KineticHost, Lead,
    StoredCard,
};
use kinetic_cards::model::{CardContent, Utm};
use kinetic_cards::render_page;
use kinetic_cards::validate::CardSummary;
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

use crate::auth::models::Claims;
use crate::state::AppState;

/// The host: a thin wrapper over the app state. Cheap to clone.
#[derive(Clone)]
pub struct Cards {
    state: AppState,
}

/// The one `Kinetic` handle, built at router construction and shared by the dispatch points
/// (the v2 card page and lead form run on the app's own `/k/:slug` handlers, not the crate's
/// `router()`).
static KINETIC: OnceLock<Kinetic<Cards>> = OnceLock::new();

fn kinetic() -> Kinetic<Cards> {
    KINETIC
        .get()
        .expect("kinetic v2 host not initialised")
        .clone()
}

fn config() -> Config {
    Config {
        // No product-domain origin: cards never live on funnelswift.net (David, 2026-12-30).
        // The caller passes the page's own canonical address instead.
        public_origin: None,
        incentive_signup_url: "https://app.incentiveswift.com/signup.html".to_string(),
        integration_center_url: "/integrations".to_string(),
        ..Default::default()
    }
}

/// Mount the crate's assets + editor/agent API routes (and the non-conflicting public routes:
/// Save contact, calendar, QR, tap). The public card page and lead form stay on the app's own
/// `/k/:slug` handlers, which dispatch to v2 via [`render_v2`] and [`lead_route`] so a
/// pre-backfill install keeps serving every legacy card. The returned router is re-typed to
/// `Router<()>` (the state the app's `api_router` uses) — the `Kinetic` state is already baked
/// into the routes by `editor_router`.
pub fn router(state: AppState) -> axum::Router {
    let host = Cards { state };
    let k = Kinetic::new(host, config());
    let _ = KINETIC.set(k.clone());
    editor_router(k.clone()).with_state(k)
}

// ── Session decode ────────────────────────────────────────────────────────────────────────────

fn decode_session(state: &AppState, token: &str) -> Option<Claims> {
    let mut validation = jsonwebtoken::Validation::default();
    validation.set_issuer(&["funnelswift"]);
    validation.set_audience(&["funnelswift-api"]);
    validation.validate_exp = true;
    validation.required_spec_claims.clear();
    validation.required_spec_claims.insert("exp".to_string());
    jsonwebtoken::decode::<Claims>(
        token,
        &jsonwebtoken::DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &validation,
    )
    .ok()
    .map(|d| d.claims)
}

/// The user's tenant, resolved from the user id (the `users` row). The crate's `Editor` carries
/// only a `user_id`, so tenant scoping is derived from it per call.
async fn tenant_of_user(pool: &sqlx::PgPool, user_id: &str) -> Result<Uuid, String> {
    let uid = Uuid::parse_str(user_id).map_err(|_| "invalid user id".to_string())?;
    sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM users WHERE id = $1")
        .bind(uid)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "unknown user".to_string())
}

// ── IncentiveSwift ─────────────────────────────────────────────────────────────────────────────

async fn incentive_status(state: &AppState, tenant: Uuid) -> IncentiveStatus {
    match crate::handlers::incentiveswift_handler::campaigns_for_tenant(state, tenant).await {
        Ok(Some(list)) => IncentiveStatus::Connected(
            list.into_iter()
                .filter_map(|c| {
                    let name = c
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let slug = c.get("slug").and_then(|v| v.as_str()).unwrap_or("");
                    let url = c
                        .get("link")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    // The campaign's stable id: prefer its slug; fall back to the raw id.
                    let id = if !slug.is_empty() {
                        slug.to_string()
                    } else {
                        c.get("id")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .unwrap_or_default()
                    };
                    if id.is_empty() || url.is_empty() {
                        None
                    } else {
                        Some(IncentiveCampaign { id, name, url })
                    }
                })
                .collect(),
        ),
        _ => IncentiveStatus::NotConnected,
    }
}

// ── KineticHost ────────────────────────────────────────────────────────────────────────────────

impl KineticHost for Cards {
    fn card_by_slug(
        &self,
        slug: &str,
    ) -> impl std::future::Future<Output = Option<StoredCard>> + Send {
        let pool = self.state.pool.clone();
        let slug = slug.to_string();
        async move {
            let row = sqlx::query(
                "SELECT id, slug, content_v2 FROM kinetic_cards \
                 WHERE slug = $1 AND is_active AND layout_version >= 2 AND content_v2 IS NOT NULL \
                 ORDER BY created_at ASC, id LIMIT 1",
            )
            .bind(&slug)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()?;
            let id: Uuid = row.try_get("id").ok()?;
            let slug: String = row.try_get("slug").ok()?;
            let content: Value = row.try_get("content_v2").ok()?;
            let content: CardContent = serde_json::from_value(content).ok()?;
            Some(StoredCard {
                id: id.to_string(),
                slug,
                content,
                show_powered_by: true,
            })
        }
    }

    fn editor(
        &self,
        headers: &HeaderMap,
    ) -> impl std::future::Future<Output = Option<Editor>> + Send {
        let state = self.state.clone();
        let headers = headers.clone();
        async move {
            let token = headers
                .get(header::AUTHORIZATION)?
                .to_str()
                .ok()?
                .strip_prefix("Bearer ")?
                .trim();
            if token.is_empty() {
                return None;
            }
            if let Some(claims) = decode_session(&state, token) {
                return Some(Editor {
                    user_id: claims.sub,
                    premium_themes: true,
                    calling_code: "1".to_string(),
                });
            }
            let claims = crate::db::service_scope(crate::handlers::api_keys::resolve_api_key(
                &state.pool,
                token,
            ))
            .await?;
            Some(Editor {
                user_id: claims.sub,
                premium_themes: true,
                calling_code: "1".to_string(),
            })
        }
    }

    fn card_for_editor(
        &self,
        editor: &Editor,
        card_id: &str,
    ) -> impl std::future::Future<Output = Option<StoredCard>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let card_id = card_id.to_string();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await.ok()?;
            let id = Uuid::parse_str(&card_id).ok()?;
            let row = sqlx::query(
                "SELECT id, slug, content_v2, template_type FROM kinetic_cards \
                 WHERE id = $1 AND tenant_id = $2",
            )
            .bind(id)
            .bind(tenant)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()?;
            let slug: String = row.try_get("slug").ok()?;
            let content: CardContent =
                match row.try_get::<Option<Value>, _>("content_v2").ok().flatten() {
                    Some(v) => serde_json::from_value(v).ok()?,
                    // A brand-new card (created with the v2 default) has no content yet: hand back
                    // an empty card on its mapped template so the editor can fill it in.
                    None => {
                        let tt: Option<String> = row.try_get("template_type").unwrap_or(None);
                        CardContent {
                            template: legacy_template_id(tt.as_deref()).to_string(),
                            ..CardContent::default()
                        }
                    }
                };
            Some(StoredCard {
                id: id.to_string(),
                slug,
                content,
                show_powered_by: true,
            })
        }
    }

    fn save_content(
        &self,
        editor: &Editor,
        card_id: &str,
        content: &CardContent,
        links_to: &[String],
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let card_id = card_id.to_string();
        let content = serde_json::to_value(content).unwrap_or(Value::Null);
        let links = serde_json::to_value(links_to).unwrap_or_else(|_| Value::Array(vec![]));
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let id = Uuid::parse_str(&card_id).map_err(|_| "invalid card id".to_string())?;
            let res = sqlx::query(
                "UPDATE kinetic_cards SET content_v2 = $1, links_to = $2, layout_version = 2, \
                 updated_at = now() WHERE id = $3 AND tenant_id = $4",
            )
            .bind(content)
            .bind(links)
            .bind(id)
            .bind(tenant)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if res.rows_affected() == 1 {
                Ok(())
            } else {
                Err("Card not found".to_string())
            }
        }
    }

    fn account_cards(
        &self,
        editor: &Editor,
    ) -> impl std::future::Future<Output = Vec<CardSummary>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        async move {
            let Ok(tenant) = tenant_of_user(&pool, &uid).await else {
                return vec![];
            };
            let rows = sqlx::query(
                "SELECT id, slug, title, content_v2, COALESCE(links_to, '{}') AS links_to \
                 FROM kinetic_cards WHERE tenant_id = $1 AND is_active ORDER BY created_at DESC",
            )
            .bind(tenant)
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
            rows.iter()
                .filter_map(|r| {
                    let id: Uuid = r.try_get("id").ok()?;
                    let slug: String = r.try_get("slug").ok()?;
                    let links_to: Vec<String> = r.try_get("links_to").unwrap_or_default();
                    let name = r
                        .try_get::<Option<Value>, _>("content_v2")
                        .ok()
                        .flatten()
                        .and_then(|v| serde_json::from_value::<CardContent>(v).ok())
                        .map(|c| c.header.name)
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| r.try_get::<Option<String>, _>("title").ok().flatten())
                        .unwrap_or_else(|| slug.clone());
                    Some(CardSummary {
                        id: id.to_string(),
                        slug,
                        name,
                        links_to,
                    })
                })
                .collect()
        }
    }

    fn linked_slugs(
        &self,
        card: &StoredCard,
        ids: &[String],
    ) -> impl std::future::Future<Output = Vec<(String, String)>> + Send {
        let pool = self.state.pool.clone();
        let cid = card.id.clone();
        let ids: Vec<Uuid> = ids.iter().filter_map(|s| Uuid::parse_str(s).ok()).collect();
        async move {
            if ids.is_empty() {
                return vec![];
            }
            let Ok(owner) = Uuid::parse_str(&cid) else {
                return vec![];
            };
            let rows = sqlx::query(
                "SELECT id, slug FROM kinetic_cards \
                 WHERE id = ANY($1) AND tenant_id = (SELECT tenant_id FROM kinetic_cards WHERE id = $2)",
            )
            .bind(&ids)
            .bind(owner)
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
            rows.iter()
                .filter_map(|r| {
                    let id: Uuid = r.try_get("id").ok()?;
                    let slug: String = r.try_get("slug").ok()?;
                    Some((id.to_string(), slug))
                })
                .collect()
        }
    }

    fn save_lead(
        &self,
        card: &StoredCard,
        lead: Lead,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let pool = self.state.pool.clone();
        let card_id = card.id.clone();
        async move {
            let card_uuid = Uuid::parse_str(&card_id).map_err(|_| "bad card id".to_string())?;
            let custom = if lead.consent {
                Some(serde_json::json!({ "consent": true }))
            } else {
                None
            };
            // SPAM HOLD (kanban t_78dcb220): a scored lead is still saved, flagged for the Spam
            // view. This save path has no alert, no webhook and no CoreSwift push, so the hold is
            // only the two columns.
            let text: Vec<&str> = [
                lead.name.as_deref(),
                lead.message.as_deref(),
                lead.topic.as_deref(),
                lead.link.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect();
            let held = crate::form_guard::spam_reason(&text, lead.email.as_deref());
            let res = sqlx::query(
                "INSERT INTO leads (id, tenant_id, name, email, phone, company, source, status, \
                    notes, guests, topic, link, consent_text, rating, utm_source, utm_medium, \
                    utm_campaign, utm_term, utm_content, custom_fields, spam_held, spam_reason) \
                 VALUES ($1, (SELECT tenant_id FROM kinetic_cards WHERE id = $2), $3, $4, $5, $6, \
                    'kinetic_card', 'new', $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, \
                    $19, $20)",
            )
            .bind(Uuid::new_v4())
            .bind(card_uuid)
            .bind(lead.name)
            .bind(lead.email)
            .bind(lead.phone)
            .bind(lead.company)
            .bind(lead.message)
            .bind(lead.guests.map(i16::from))
            .bind(lead.topic)
            .bind(lead.link)
            .bind(lead.consent_text)
            .bind(lead.rating.map(i16::from))
            .bind(lead.utm.source)
            .bind(lead.utm.medium)
            .bind(lead.utm.campaign)
            .bind(lead.utm.term)
            .bind(lead.utm.content)
            .bind(custom)
            .bind(held.is_some())
            .bind(&held)
            .execute(&pool)
            .await;
            match res {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("Couldn't save the lead: {e}")),
            }
        }
    }

    fn incentive_for_editor(
        &self,
        editor: &Editor,
    ) -> impl std::future::Future<Output = IncentiveStatus> + Send {
        let state = self.state.clone();
        let uid = editor.user_id.clone();
        async move {
            let Ok(tenant) = tenant_of_user(&state.pool, &uid).await else {
                return IncentiveStatus::NotConnected;
            };
            incentive_status(&state, tenant).await
        }
    }

    fn incentive_for_card(
        &self,
        card: &StoredCard,
    ) -> impl std::future::Future<Output = IncentiveStatus> + Send {
        let state = self.state.clone();
        let cid = card.id.clone();
        async move {
            let Ok(card_uuid) = Uuid::parse_str(&cid) else {
                return IncentiveStatus::NotConnected;
            };
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&state.pool)
                    .await
                    .ok()
                    .flatten();
            match tenant {
                Some(t) => incentive_status(&state, t).await,
                None => IncentiveStatus::NotConnected,
            }
        }
    }

    fn card_tapped(
        &self,
        card: &StoredCard,
        key: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        let pool = self.state.pool.clone();
        let cid = card.id.clone();
        let key = key.to_string();
        async move {
            let Ok(card_uuid) = Uuid::parse_str(&cid) else {
                return;
            };
            let _ = sqlx::query(
                "INSERT INTO kinetic_card_taps (card_id, tenant_id, tap_key, day, taps) \
                 VALUES ($1, (SELECT tenant_id FROM kinetic_cards WHERE id = $1), $2, CURRENT_DATE, 1) \
                 ON CONFLICT (card_id, tap_key, day) DO UPDATE SET taps = kinetic_card_taps.taps + 1",
            )
            .bind(card_uuid)
            .bind(&key)
            .execute(&pool)
            .await;
        }
    }

    fn card_visited(
        &self,
        card: &StoredCard,
        utm: &Utm,
    ) -> impl std::future::Future<Output = ()> + Send {
        let pool = self.state.pool.clone();
        let cid = card.id.clone();
        let utm = utm.clone();
        async move {
            let Ok(card_uuid) = Uuid::parse_str(&cid) else {
                return;
            };
            let _ = sqlx::query(
                "INSERT INTO kinetic_card_visits \
                    (card_id, tenant_id, utm_source, utm_medium, utm_campaign, utm_term, utm_content) \
                 VALUES ($1, (SELECT tenant_id FROM kinetic_cards WHERE id = $1), $2, $3, $4, $5, $6)",
            )
            .bind(card_uuid)
            .bind(utm.source)
            .bind(utm.medium)
            .bind(utm.campaign)
            .bind(utm.term)
            .bind(utm.content)
            .execute(&pool)
            .await;
        }
    }

    fn tap_counts(
        &self,
        editor: &Editor,
        card_id: &str,
    ) -> impl std::future::Future<Output = HashMap<String, u64>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let cid = card_id.to_string();
        async move {
            let (Ok(tenant), Ok(card_uuid)) =
                (tenant_of_user(&pool, &uid).await, Uuid::parse_str(&cid))
            else {
                return HashMap::new();
            };
            let rows = sqlx::query(
                "SELECT tap_key, SUM(taps) AS total FROM kinetic_card_taps \
                 WHERE card_id = $1 AND tenant_id = $2 GROUP BY tap_key",
            )
            .bind(card_uuid)
            .bind(tenant)
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
            let mut m = HashMap::new();
            for r in rows {
                if let (Ok(k), Ok(v)) = (
                    r.try_get::<String, _>("tap_key"),
                    r.try_get::<i64, _>("total"),
                ) {
                    m.insert(k, v as u64);
                }
            }
            m
        }
    }

    fn load_draft(
        &self,
        editor: &Editor,
        card_id: &str,
    ) -> impl std::future::Future<Output = Option<CardContent>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let cid = card_id.to_string();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await.ok()?;
            let id = Uuid::parse_str(&cid).ok()?;
            let draft: Option<Value> = sqlx::query_scalar(
                "SELECT content_draft FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
            )
            .bind(id)
            .bind(tenant)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()?;
            draft.and_then(|v| serde_json::from_value::<CardContent>(v).ok())
        }
    }

    fn save_draft(
        &self,
        editor: &Editor,
        card_id: &str,
        draft: &CardContent,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let cid = card_id.to_string();
        let draft = serde_json::to_value(draft).unwrap_or(Value::Null);
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let id = Uuid::parse_str(&cid).map_err(|_| "invalid card id".to_string())?;
            let res = sqlx::query(
                "UPDATE kinetic_cards SET content_draft = $1, draft_saved_at = now() \
                 WHERE id = $2 AND tenant_id = $3",
            )
            .bind(draft)
            .bind(id)
            .bind(tenant)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if res.rows_affected() == 1 {
                Ok(())
            } else {
                Err("Card not found".to_string())
            }
        }
    }

    fn draft_published(
        &self,
        editor: &Editor,
        card_id: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let cid = card_id.to_string();
        async move {
            let (Ok(tenant), Ok(id)) = (tenant_of_user(&pool, &uid).await, Uuid::parse_str(&cid))
            else {
                return;
            };
            let _ = sqlx::query(
                "UPDATE kinetic_cards SET content_draft = NULL, draft_saved_at = NULL, \
                 published_at = now() WHERE id = $1 AND tenant_id = $2",
            )
            .bind(id)
            .bind(tenant)
            .execute(&pool)
            .await;
        }
    }

    fn set_slug(
        &self,
        editor: &Editor,
        card_id: &str,
        slug: &str,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let cid = card_id.to_string();
        let slug = slug.to_string();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let id = Uuid::parse_str(&cid).map_err(|_| "invalid card id".to_string())?;
            // Slug uniqueness is PER TENANT (kinetic_cards_tenant_slug_key), not global.
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE lower(slug) = lower($1) \
                 AND tenant_id = $2 AND id <> $3)",
            )
            .bind(&slug)
            .bind(tenant)
            .bind(id)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if taken {
                return Err("That link name is taken.".to_string());
            }
            let res = sqlx::query(
                "UPDATE kinetic_cards SET slug = $1, updated_at = now() \
                 WHERE id = $2 AND tenant_id = $3",
            )
            .bind(&slug)
            .bind(id)
            .bind(tenant)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if res.rows_affected() == 1 {
                Ok(())
            } else {
                Err("Card not found".to_string())
            }
        }
    }
}

/// Map a legacy `template_type` (the column value) to a catalog template id the crate knows.
/// `default` / `bio_link` / `business_card` aren't in the 54-template catalog, so the backfill
/// and new cards map them here (INSTALL step 5's suggestion: Default → starter_biz_card).
fn legacy_template_id(tt: Option<&str>) -> &'static str {
    match tt.unwrap_or("") {
        "business_card" => "biz_executive",
        "bio_link" => "starter_bio_link",
        "biz_executive" => "biz_executive",
        "default" => "starter_biz_card",
        _ => "starter_biz_card",
    }
}

// ── Public page / lead dispatch (v2 vs legacy) ────────────────────────────────────────────────

/// Build a `StoredCard` from an already-fetched `kinetic_cards` row (used by the render dispatch,
/// which has already scoped the query). `None` when the row has no valid v2 content.
fn stored_from_row(r: &PgRow) -> Option<StoredCard> {
    let id: Uuid = r.try_get("id").ok()?;
    let slug: String = r.try_get("slug").ok()?;
    let content: Value = r.try_get("content_v2").ok()?;
    let content: CardContent = serde_json::from_value(content).ok()?;
    let white_label: Option<String> = r.try_get("white_label").unwrap_or(None);
    Some(StoredCard {
        id: id.to_string(),
        slug,
        content,
        show_powered_by: !white_label.as_deref().map(|v| v == "true").unwrap_or(false),
    })
}

fn utm_struct(pairs: &[(String, String)]) -> Utm {
    let g = |k: &str| {
        pairs
            .iter()
            .find(|(x, _)| x == k)
            .map(|(_, y)| y.clone())
            .filter(|v| !v.is_empty())
    };
    Utm {
        source: g("utm_source"),
        medium: g("utm_medium"),
        campaign: g("utm_campaign"),
        term: g("utm_term"),
        content: g("utm_content"),
    }
}

/// Render a migrated (v2) card inside the existing `/k/:slug` handler. Returns `None` if the row
/// has no parseable v2 content (the caller falls back to the legacy renderer).
pub async fn render_v2(
    r: &PgRow,
    q: &HashMap<String, String>,
    headers: &HeaderMap,
    canonical: &str,
) -> Option<Response> {
    let k = kinetic();
    let card = stored_from_row(r)?;
    let embed = q.get("embed").map(|v| v == "1").unwrap_or(false);
    if !embed {
        k.host().card_viewed(&card, headers).await;
    }
    let mut opts = k
        .options(
            &card,
            q.get("sent").map(|v| v == "1").unwrap_or(false),
            embed,
        )
        .await;
    if !canonical.trim().is_empty() {
        opts.page_url = Some(canonical.to_string());
    }
    // Link-preview image (kanban t_94bee226 + t_d8d5aa4b): the crate builds the card's own part of
    // the chain (share image → first photo block → cover → avatar → logo) and resolves every
    // candidate, including a root-relative path, on `opts.page_url`'s origin. The host adds the two
    // values the crate cannot know: the workspace's site social image, then the AUTO-GENERATED
    // card-preview picture — drawn from the card's own title, colours and profile picture, so a v2
    // card with no image anywhere still previews as itself (never FunnelSwift's marketing art).
    let v2_tenant: Option<Uuid> = r.try_get("tenant_id").ok();
    let v2_site_og: String = match v2_tenant {
        Some(tid) => sqlx::query_scalar::<_, Value>(
            "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'site_meta'",
        )
        .bind(tid)
        .fetch_optional(&k.host().state.pool)
        .await
        .ok()
        .flatten()
        .and_then(|v| {
            v.get("og_image")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default(),
        None => String::new(),
    };
    let v2_stamp = r
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at")
        .ok()
        .flatten()
        .map(|d| d.timestamp())
        .unwrap_or(0);
    let v2_preview = match v2_tenant {
        Some(tid) => format!(
            "/api/v1/public/card-preview/{}.png?t={}&v={}",
            card.slug, tid, v2_stamp
        ),
        None => String::new(),
    };
    let v2_has_logo: bool = r.try_get::<bool, _>("has_logo").unwrap_or(false);
    let v2_account_logo = match v2_tenant {
        Some(tid) if v2_has_logo => format!("/api/v1/branding/logo/{tid}"),
        _ => String::new(),
    };
    opts.og_image_fallbacks = vec![v2_account_logo, v2_site_og, v2_preview];
    opts.incoming_utm = kinetic_cards::http::utm_from(q);
    opts.age_ok = q.get("age_ok").map(|v| v == "1").unwrap_or(false);
    if !embed {
        let u = utm_struct(&opts.incoming_utm);
        k.host().card_visited(&card, &u).await;
    }
    opts.review_rating = q
        .get("rate")
        .and_then(|v| v.parse::<u8>().ok())
        .filter(|v| (1..=5).contains(v));
    opts.notice = match q.get("n").map(String::as_str) {
        Some("checked") => Some("You're checked in. Enjoy the event.".to_string()),
        Some("walkin") => Some("You're checked in as a walk-in. Welcome!".to_string()),
        _ => None,
    };
    let mut html = render_page(&card.content, &opts);
    // TURNSTILE (kanban t_78dcb220): the widget renders on a first-party host only (the sitekey's
    // own allowed domains). It sits INSIDE the lead form so its hidden `cf-turnstile-response`
    // input is posted with the form; a custom-domain card carries none and relies on the honeypot,
    // the submit timer and the per-IP limit.
    if crate::form_guard::host_is_first_party(&host_header(headers))
        && html.contains("data-kc-form")
    {
        let widget = crate::form_guard::turnstile_widget_html();
        let marker = "<button class=\"kc-btn kc-btn--primary\" type=\"submit\">";
        if !widget.is_empty() {
            if let Some(pos) = html.find(marker) {
                html.insert_str(pos, &widget);
            }
        }
    }
    let mut resp = (
        [
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=60"),
            ),
            (
                header::HeaderName::from_static("x-kinetic-layout"),
                HeaderValue::from_static("2"),
            ),
        ],
        Html(html),
    )
        .into_response();
    if embed {
        resp.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("frame-ancestors 'self'"),
        );
    }
    Some(resp)
}

/// The lead-form route for BOTH card generations, mounted at `/k/:slug/lead`. A v2 card posts
/// `application/x-www-form-urlencoded` (the crate's own form); a legacy card posts JSON (the
/// existing `submit_lead`). Dispatch on the stored `layout_version`.
/// `POST /u/:username/:slug/lead` — the nested card address's lead form (David, 2026-12-30).
pub async fn lead_route_nested(
    State(state): State<AppState>,
    Path((_username, slug)): Path<(String, String)>,
    Host(host): Host,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    lead_route(State(state), Path(slug), Host(host), headers, body).await
}

pub async fn lead_route(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Host(host): Host,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // BOT GUARDS (kanban t_78dcb220), checked BEFORE any database work:
    // 1. per-IP per-door rate limit — 5 submissions an hour per address on the card lead door.
    if let Err(retry_after) = crate::form_guard::allow("kinetic_lead", &headers) {
        return crate::form_guard::limit_error(retry_after).into_response();
    }
    // 2. Turnstile — verified when the caller sent a token from a first-party card page. A
    //    legacy card (no widget) or a custom-domain card sends no token and passes here; the
    //    honeypot, the submit timer and the limit still guard it.
    if crate::form_guard::host_is_first_party(&host) {
        let token = lead_token(&headers, &body);
        let ip = crate::form_guard::client_ip(&headers);
        if !crate::form_guard::turnstile_ok(token.as_deref(), &ip).await {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "ok": false,
                    "error": crate::form_guard::TURNSTILE_SENTENCE,
                })),
            )
                .into_response();
        }
    }
    let scope = crate::handlers::kinetic_handler::request_scope(&state, &host, &headers).await;
    let row = sqlx::query(
        "SELECT layout_version, content_v2 FROM kinetic_cards \
         WHERE slug = $1 AND is_active \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await;

    let is_v2 = match &row {
        Ok(Some(r)) => r
            .try_get::<Option<i16>, _>("layout_version")
            .ok()
            .flatten()
            .map(|v| v >= 2)
            .unwrap_or(false),
        _ => false,
    };

    if is_v2 {
        match serde_urlencoded::from_bytes::<HashMap<String, String>>(&body) {
            Ok(form) => {
                kinetic_cards::http::lead_handler(
                    State(kinetic()),
                    Path(slug),
                    headers,
                    axum::Form(form),
                )
                .await
            }
            Err(_) => (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "status": "bad_request" })),
            )
                .into_response(),
        }
    } else {
        let value: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => Value::Null,
        };
        crate::handlers::kinetic_handler::submit_lead(
            Path(slug),
            Host(host),
            headers,
            State(state),
            Json(value),
        )
        .await
        .into_response()
    }
}

/// The request's host, from the `Host` header (falls back to the canonical URL's host).
fn host_header(headers: &HeaderMap) -> String {
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

/// Pull a Turnstile token out of a card lead body — `cf-turnstile-response` (the widget's own
/// hidden input, posted urlencoded with the v2 form) or `turnstile_token` (legacy JSON callers).
fn lead_token(headers: &HeaderMap, body: &Bytes) -> Option<String> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.contains("json"))
        .unwrap_or(false);
    if is_json {
        let v: Value = serde_json::from_slice(body).ok()?;
        v.get("turnstile_token")
            .or_else(|| v.get("cf-turnstile-response"))
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    } else {
        let f: HashMap<String, String> = serde_urlencoded::from_bytes(body).ok()?;
        f.get("cf-turnstile-response")
            .or_else(|| f.get("turnstile_token"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}
