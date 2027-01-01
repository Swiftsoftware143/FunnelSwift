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
    editor_router, CheckInResult, Config, Editor, ImageKind, IncentiveCampaign, IncentiveStatus,
    Kinetic, KineticHost, Lead, StoredCard,
};
use kinetic_cards::legal::LegalTexts;
use kinetic_cards::model::{CardContent, Utm};
use kinetic_cards::render::{BookingSlot, BookingView};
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
        // The crate's editor assets (kinetic-editor.js/.css, kinetic-preview.js/.wasm, kinetic.css/js)
        // are served from the API surface, not /k/_kc: the console runs on app.funnelswift.net,
        // where nginx redirects every /k/* address to kntcrd.com (kanban t_c491ba07). /api/kinetic
        // is proxied to this service on both hosts, so the Kinetic 2 editor loads the crate's own
        // assets same-origin.
        assets_base: "/api/kinetic/assets".to_string(),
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

// ── Create a Kinetic 2 card from a catalogue template ──────────────────────────────────────────

/// The `kinetic_cards.template_type` value written for a Kinetic 2 card, in the canonical
/// underscore space of `src/card_types.rs` (the classic card's type, kept for the list, the badge
/// and the plan gate; the v2 card itself renders from `content_v2` and its own `template`).
fn v2_template_type(
    t: kinetic_cards::catalog::CardType,
    layout: kinetic_cards::catalog::Layout,
) -> &'static str {
    use kinetic_cards::catalog::{CardType, Layout};
    match t {
        CardType::BusinessCard => "business_card",
        CardType::BioLink => "bio_link",
        CardType::MicroPage => crate::card_types::MICRO_PAGE,
        CardType::Starter | CardType::BlankCanvas => match layout {
            Layout::BusinessCard => "business_card",
            Layout::BioLink => "bio_link",
            Layout::MicroPage | Layout::Offer => crate::card_types::MICRO_PAGE,
            Layout::FormPage => "default",
        },
        CardType::Events | CardType::FormsBooking | CardType::OffersReviews => "default",
    }
}

/// `POST /api/kinetic/cards` — the console's Kinetic 2 template picker (kanban t_c491ba07).
///
/// Body: `{ "template": "<catalogue id>", "title"?: "...", "slug"?: "..." }`. A brand-new
/// `kinetic_cards` row is written at `layout_version = 2` with the template's own sample content
/// (the posted title replaces the sample's `header.name`), checked by the crate's validator — the
/// same check `PUT /api/kinetic/cards/{id}/content` runs — so the card renders on its public link
/// as soon as the workspace has a username. The plan's `max_cards` limit and the micro-page flag
/// gate it exactly as the classic create does. The template picker and the editor screens that
/// call this live in `www-app/modules/kinetic2.js` (`/app#kinetic2`).
pub async fn create_v2_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response, crate::error::AppError> {
    use crate::error::AppError;
    let host = Cards {
        state: state.clone(),
    };
    let editor = <Cards as kinetic_cards::http::KineticHost>::editor(&host, &headers)
        .await
        .ok_or_else(|| AppError::Auth("Sign in first".into()))?;
    let tenant = tenant_of_user(&state.pool, &editor.user_id)
        .await
        .map_err(|_| AppError::Auth("Sign in first".into()))?;

    let template_id = body
        .get("template")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let Some(tpl) = kinetic_cards::catalog::template(template_id) else {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "problems": [{ "path": "template", "code": "unknown_template", "message": "Pick a template from the card library." }]
            })),
        )
            .into_response());
    };

    // Start from the template's own sample; the posted title becomes the card's name.
    let mut content_val =
        serde_json::to_value(&tpl.sample).map_err(|e| AppError::Internal(e.to_string()))?;
    let posted_title: String = body
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.chars().filter(|c| !c.is_control()).collect::<String>())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if !posted_title.is_empty() {
        content_val["header"]["name"] = Value::String(posted_title);
    }
    let title: String = content_val["header"]["name"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Err(AppError::BadRequest("A card needs a title.".into()));
    }

    // Same two gates as `handlers::kinetic_handler::create_card`: the card count limit and the
    // plan flag a Micro Page needs.
    let stored_type = v2_template_type(tpl.card_type, tpl.layout);
    if stored_type == crate::card_types::MICRO_PAGE {
        crate::features::enforce_feature_flag(&state, tenant, "has_mini_funnels", "Micro Pages")
            .await?;
    }
    crate::features::enforce_feature_limit(&state, tenant, "max_cards", "Cards").await?;

    // The crate's own checker — the same one PUT content runs — before a row is written.
    let ctx = kinetic().ctx_for(&editor, None).await;
    let checked = match kinetic_cards::validate::validate_json(&content_val, &ctx) {
        Ok(ok) => ok,
        Err(problems) => {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({ "ok": false, "problems": problems })),
            )
                .into_response())
        }
    };
    let content_json =
        serde_json::to_value(&checked.content).map_err(|e| AppError::Internal(e.to_string()))?;

    // Address: the posted slug, else the title, normalised the same way the classic create does.
    let id = Uuid::new_v4();
    let user_uuid =
        Uuid::parse_str(&editor.user_id).map_err(|_| AppError::Auth("Sign in first".into()))?;
    let id8: String = id.simple().to_string().chars().take(8).collect();
    let requested = body
        .get("slug")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| title.clone());
    let base = crate::handlers::kinetic_handler::normalise_card_slug(&requested);
    let base = if base.len() < 3 {
        format!("card-{id8}")
    } else {
        base.chars()
            .take(41)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    };
    let mut slug = base.clone();
    for attempt in 2..=25u32 {
        let taken: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM kinetic_cards WHERE tenant_id = $1 AND slug = $2")
                .bind(tenant)
                .bind(&slug)
                .fetch_optional(&state.pool)
                .await?;
        if taken.is_none() {
            break;
        }
        let stem: String = base.chars().take(41).collect();
        let stem = stem.trim_end_matches('-');
        slug = format!(
            "{stem}-{}",
            if attempt == 25 {
                id8.as_str().to_string()
            } else {
                attempt.to_string()
            }
        )
        .chars()
        .take(50)
        .collect();
    }

    // A workspace with a username publishes at once; without one the classic create keeps the
    // card inactive too (it has no address to be reachable at).
    let username = crate::handlers::kinetic_handler::live_subdomain(&state, tenant).await;
    let publish_ready = username.is_some();
    let inserted = sqlx::query(
        "INSERT INTO kinetic_cards (id, tenant_id, user_id, title, slug, template_type, content_v2, layout_version, is_active) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 2, $8)",
    )
    .bind(id)
    .bind(tenant)
    .bind(user_uuid)
    .bind(&title)
    .bind(&slug)
    .bind(stored_type)
    .bind(&content_json)
    .bind(publish_ready)
    .execute(&state.pool)
    .await;
    if let Err(e) = inserted {
        if let sqlx::Error::Database(db) = &e {
            if db.code().as_deref() == Some("23505") {
                return Ok((
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({
                        "ok": false,
                        "problems": [{ "path": "slug", "code": "slug_taken", "message": "That address is already used in this workspace. Pick another." }]
                    })),
                )
                    .into_response());
            }
        }
        return Err(e.into());
    }

    let url = match (&username, publish_ready) {
        (Some(u), true) => format!("https://kntcrd.com/{u}/{slug}"),
        _ => String::new(),
    };
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "ok": true,
            "id": id.to_string(),
            "slug": slug,
            "url": url,
            "title": title,
            "template": tpl.id,
            "layout_version": 2,
            "published": publish_ready,
            "notice": if publish_ready { Value::Null } else {
                Value::String("Choose your username (Your username & link) to publish this card on kntcrd.com.".into())
            },
            "warnings": checked.warnings,
        })),
    )
        .into_response())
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
        let title: String = content
            .get("header")
            .and_then(|h| h.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .chars()
            .take(100)
            .collect();
        // `kinetic_cards.links_to` is TEXT[] (the cards this one links to, for the link graph);
        // binding a JSON value here made every PUT /api/kinetic/cards/{id}/content fail with
        // "column links_to is of type text[] but expression is of type jsonb" (kanban t_c491ba07).
        let links: Vec<String> = links_to.to_vec();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let id = Uuid::parse_str(&card_id).map_err(|_| "invalid card id".to_string())?;
            // `title` mirrors the saved header name so the console lists (GET /api/v1/kinetic/cards,
            // the admin table) read the same name the card shows.
            let res = sqlx::query(
                "UPDATE kinetic_cards SET content_v2 = $1, links_to = $2, layout_version = 2, \
                 title = COALESCE(NULLIF($5, ''), title), updated_at = now() \
                 WHERE id = $3 AND tenant_id = $4",
            )
            .bind(content)
            .bind(links)
            .bind(id)
            .bind(tenant)
            .bind(&title)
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
            // Tag the lead with the card it came from (and the consent tick when given) so the
            // event check-in block can find this person's RSVP on the card (t_84e209f1).
            let mut custom_map = serde_json::Map::new();
            custom_map.insert("card_id".to_string(), serde_json::json!(card_id));
            if lead.consent {
                custom_map.insert("consent".to_string(), serde_json::json!(true));
            }
            let custom = Some(Value::Object(custom_map));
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

    // ── The rest of the host hooks (audit 2027-01-01, t_84e209f1) ─────────────────────────────

    /// Event check-in: find the person's RSVP lead (submitted through the RSVP card named by
    /// `rsvp_card_id` in the same account) by email or phone and mark it attended.
    fn check_in(
        &self,
        card: &StoredCard,
        rsvp_card_id: &str,
        lead: &Lead,
        allow_walk_in: bool,
    ) -> impl std::future::Future<Output = Result<CheckInResult, String>> + Send {
        let pool = self.state.pool.clone();
        let card_id = card.id.clone();
        let rsvp = rsvp_card_id.trim().to_string();
        let lead = lead.clone();
        async move {
            let card_uuid = Uuid::parse_str(&card_id).map_err(|_| "Card not found".to_string())?;
            let rsvp_uuid = Uuid::parse_str(&rsvp).map_err(|_| {
                "This card isn't linked to an RSVP card yet. Pick one in the editor.".to_string()
            })?;
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&pool)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Card not found".to_string())?;
            // The RSVP card has to be one of this account's own cards.
            let linked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2)",
            )
            .bind(rsvp_uuid)
            .bind(tenant)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if !linked {
                return Err(
                    "This card isn't linked to an RSVP card in this account yet.".to_string(),
                );
            }
            let email: Option<String> = lead
                .email
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());
            let phone: Option<String> = lead
                .phone
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if email.is_none() && phone.is_none() {
                return Ok(CheckInResult::NotFound);
            }
            // A lead saved through this RSVP card carries its id in custom_fields.card_id; a lead
            // from before that tag (NULL) still matches so old RSVPs check in.
            let row = sqlx::query(
                "SELECT id, name, guests FROM leads \
                 WHERE tenant_id = $1 AND source = 'kinetic_card' AND NOT spam_held \
                   AND COALESCE(custom_fields->>'card_id', $2) = $2 \
                   AND ((email IS NOT NULL AND lower(email) = $3) \
                        OR ($4::text IS NOT NULL AND phone = $4)) \
                 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(tenant)
            .bind(&rsvp)
            .bind(&email)
            .bind(&phone)
            .fetch_optional(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(r) = row {
                let id: Uuid = r.try_get("id").map_err(|e| e.to_string())?;
                let name: Option<String> = r.try_get("name").unwrap_or(None);
                let guests: Option<i16> = r.try_get("guests").unwrap_or(None);
                let updated = sqlx::query(
                    "UPDATE leads SET attended_at = COALESCE(attended_at, now()), \
                     status = 'attended', updated_at = now() WHERE id = $1 AND tenant_id = $2",
                )
                .bind(id)
                .bind(tenant)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
                if updated.rows_affected() == 1 {
                    return Ok(CheckInResult::CheckedIn {
                        name,
                        guests: guests.and_then(|g| u8::try_from(g).ok()),
                    });
                }
            }
            if !allow_walk_in {
                return Ok(CheckInResult::NotFound);
            }
            // Walk-in at the door: record a lead so the door count is real.
            let _ = sqlx::query(
                "INSERT INTO leads (id, tenant_id, name, email, phone, source, status, \
                    attended_at, custom_fields) \
                 VALUES (gen_random_uuid(), $1, $2, $3, $4, 'kinetic_card', 'attended', now(), $5)",
            )
            .bind(tenant)
            .bind(
                lead.name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "Walk-in".to_string()),
            )
            .bind(&email)
            .bind(&phone)
            .bind(serde_json::json!({ "card_id": rsvp, "walk_in": true }))
            .execute(&pool)
            .await;
            Ok(CheckInResult::WalkIn)
        }
    }

    /// The `booking` block: the calendar's booking page plus its next open times from CoreSwift
    /// (the account's own CoreSwift connection). `None` hides the block (not connected, calendar
    /// not found, or CoreSwift unreachable) — never a made-up time.
    fn booking(
        &self,
        card: &StoredCard,
        calendar_id: &str,
    ) -> impl std::future::Future<Output = Option<BookingView>> + Send {
        let pool = self.state.pool.clone();
        let card_id = card.id.clone();
        let calendar_id = calendar_id.trim().to_string();
        async move {
            if calendar_id.is_empty() {
                return None;
            }
            let card_uuid = Uuid::parse_str(&card_id).ok()?;
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&pool)
                    .await
                    .ok()
                    .flatten()?;
            let conn = crate::coreswift::resolve_conn(&pool, tenant)
                .await
                .ok()
                .flatten()?;
            let cats = crate::coreswift::hub_calendars(&conn).await.ok()?;
            let cal = cats
                .get("calendars")?
                .as_array()?
                .iter()
                .find(|c| {
                    c.get("id").and_then(|v| v.as_str()) == Some(calendar_id.as_str())
                        || c.get("slug").and_then(|v| v.as_str()) == Some(calendar_id.as_str())
                })?
                .clone();
            let slug = cal.get("slug").and_then(|v| v.as_str())?.to_string();
            let booking_url = cal
                .get("booking_url")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("https://booking.coreswiftcrm.com/book/{slug}"));
            let tz = cal
                .get("timezone")
                .and_then(|v| v.as_str())
                .unwrap_or("America/New_York")
                .to_string();
            let workspace = cats
                .get("workspace")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let today = chrono::Utc::now().date_naive();
            let to = today + chrono::Duration::days(14);
            let avail = crate::coreswift::public_booking_availability(
                &conn.base_url,
                &slug,
                &workspace,
                &today.to_string(),
                &to.to_string(),
            )
            .await
            .ok()?;
            let openings: Vec<Value> = avail
                .get("availability")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let starts: Vec<chrono::DateTime<chrono::Utc>> = openings
                .iter()
                .filter_map(|o| {
                    o.get("starts_at")
                        .and_then(|v| v.as_str())
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .map(|d| d.with_timezone(&chrono::Utc))
                })
                .take(6)
                .collect();
            // Times shown in the calendar's own time zone, formatted by Postgres (no tz crate).
            let labels: Vec<String> = if starts.is_empty() {
                Vec::new()
            } else {
                sqlx::query_scalar::<_, String>(
                    "SELECT to_char(u.t AT TIME ZONE $1, 'Dy, Mon FMDD · FMHH12:MI AM') \
                     FROM unnest($2::timestamptz[]) WITH ORDINALITY AS u(t, ord) ORDER BY u.ord",
                )
                .bind(&tz)
                .bind(&starts)
                .fetch_all(&pool)
                .await
                .unwrap_or_default()
            };
            let slots: Vec<BookingSlot> = starts
                .iter()
                .enumerate()
                .map(|(i, _)| BookingSlot {
                    label: labels
                        .get(i)
                        .cloned()
                        .filter(|l| !l.trim().is_empty())
                        .or_else(|| {
                            openings
                                .get(i)
                                .and_then(|o| o.get("label"))
                                .and_then(|v| v.as_str())
                                .map(|l| l.trim().to_string())
                                .filter(|l| !l.is_empty())
                        })
                        .unwrap_or_else(|| "Open time".to_string()),
                    url: booking_url.clone(),
                })
                .collect();
            Some(BookingView {
                url: booking_url,
                slots,
            })
        }
    }

    /// The account's own Privacy Policy and Terms of Service (legal library, account default),
    /// shown as pop-ups on the card. `None` when the account hasn't written them — the card then
    /// keeps its plain links.
    fn legal_texts(
        &self,
        card: &StoredCard,
    ) -> impl std::future::Future<Output = Option<LegalTexts>> + Send {
        let pool = self.state.pool.clone();
        let card_id = card.id.clone();
        async move {
            let card_uuid = Uuid::parse_str(&card_id).ok()?;
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&pool)
                    .await
                    .ok()
                    .flatten()?;
            let rows = sqlx::query(
                "SELECT doc_key, body FROM legal_documents \
                 WHERE tenant_id = $1 AND user_id IS NULL \
                   AND doc_key IN ('privacy_policy', 'terms_of_service')",
            )
            .bind(tenant)
            .fetch_all(&pool)
            .await
            .ok()?;
            let (mut privacy, mut terms) = (None, None);
            for r in rows {
                let key: String = r.try_get("doc_key").unwrap_or_default();
                let body: String = r.try_get("body").unwrap_or_default();
                let body = body.trim().to_string();
                if body.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "privacy_policy" => privacy = Some(body),
                    "terms_of_service" => terms = Some(body),
                    _ => {}
                }
            }
            if privacy.is_none() && terms.is_none() {
                return None;
            }
            Some(LegalTexts { privacy, terms })
        }
    }

    /// The Legal settings the editor loads: the account's own Privacy / Terms text.
    fn account_legal(
        &self,
        editor: &Editor,
    ) -> impl std::future::Future<Output = LegalTexts> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        async move {
            let Ok(tenant) = tenant_of_user(&pool, &uid).await else {
                return LegalTexts::default();
            };
            let rows = sqlx::query(
                "SELECT doc_key, body FROM legal_documents \
                 WHERE tenant_id = $1 AND user_id IS NULL \
                   AND doc_key IN ('privacy_policy', 'terms_of_service')",
            )
            .bind(tenant)
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
            let mut out = LegalTexts::default();
            for r in rows {
                let key: String = r.try_get("doc_key").unwrap_or_default();
                let body: String = r.try_get("body").unwrap_or_default();
                let body = body.trim().to_string();
                if body.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "privacy_policy" => out.privacy = Some(body),
                    "terms_of_service" => out.terms = Some(body),
                    _ => {}
                }
            }
            out
        }
    }

    /// Save the editor's Privacy / Terms text into the account's legal library (account default,
    /// user_id NULL). A cleared field removes that doc so the card falls back to its own text or
    /// the built-in default.
    fn save_account_legal(
        &self,
        editor: &Editor,
        texts: &LegalTexts,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let texts = texts.clone();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let updated_by = Uuid::parse_str(&uid).ok();
            let docs: [(&str, &str, Option<String>); 2] = [
                ("privacy_policy", "Privacy Policy", texts.privacy),
                ("terms_of_service", "Terms of Service", texts.terms),
            ];
            for (doc_key, title, body) in docs {
                let clean = body.map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
                match clean {
                    Some(b) => {
                        sqlx::query(
                            "INSERT INTO legal_documents \
                                (id, tenant_id, user_id, doc_key, title, body, ack_line, version, \
                                 updated_by, created_at, updated_at) \
                             VALUES (gen_random_uuid(), $1, NULL, $2, $3, $4, NULL, 1, $5, now(), now()) \
                             ON CONFLICT (tenant_id, doc_key) WHERE user_id IS NULL \
                             DO UPDATE SET title = EXCLUDED.title, body = EXCLUDED.body, \
                                ack_line = EXCLUDED.ack_line, \
                                version = legal_documents.version + 1, \
                                updated_by = EXCLUDED.updated_by, updated_at = now()",
                        )
                        .bind(tenant)
                        .bind(doc_key)
                        .bind(title)
                        .bind(&b)
                        .bind(updated_by)
                        .execute(&pool)
                        .await
                        .map_err(|e| {
                            tracing::warn!(error = %e, doc_key, "Kinetic 2 legal save failed");
                            "Could not save your legal text. Try again.".to_string()
                        })?;
                    }
                    None => {
                        sqlx::query(
                            "DELETE FROM legal_documents \
                             WHERE tenant_id = $1 AND user_id IS NULL AND doc_key = $2",
                        )
                        .bind(tenant)
                        .bind(doc_key)
                        .execute(&pool)
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                }
            }
            Ok(())
        }
    }

    /// The account's saved brand palette (the editor's Colours panel).
    fn brand_palette(
        &self,
        editor: &Editor,
    ) -> impl std::future::Future<Output = Option<Vec<String>>> + Send {
        let state = self.state.clone();
        let uid = editor.user_id.clone();
        async move {
            let tenant = tenant_of_user(&state.pool, &uid).await.ok()?;
            Some(crate::handlers::kinetic_handler::brand_palette_for(&state, tenant).await)
        }
    }

    /// The account's brand palette for a live card — `None` when this card keeps its theme
    /// colours (`ignore_palette`) or the account has no palette saved.
    fn brand_palette_for_card(
        &self,
        card: &StoredCard,
    ) -> impl std::future::Future<Output = Option<Vec<String>>> + Send {
        let state = self.state.clone();
        let cid = card.id.clone();
        let ignore = card.content.ignore_palette;
        async move {
            if ignore {
                return None;
            }
            let card_uuid = Uuid::parse_str(&cid).ok()?;
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&state.pool)
                    .await
                    .ok()
                    .flatten()?;
            let palette = crate::handlers::kinetic_handler::brand_palette_for(&state, tenant).await;
            if palette.is_empty() {
                None
            } else {
                Some(palette)
            }
        }
    }

    /// Save the account's brand palette (the same tenant_settings row the console writes).
    fn save_brand_palette(
        &self,
        editor: &Editor,
        palette: &[String],
    ) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let state = self.state.clone();
        let uid = editor.user_id.clone();
        let palette = palette.to_vec();
        async move {
            let tenant = tenant_of_user(&state.pool, &uid).await?;
            let clean: Vec<String> = palette
                .iter()
                .map(|h| h.trim().to_string())
                .filter(|h| crate::color_scheme::valid_hex(h))
                .collect();
            crate::handlers::kinetic_handler::save_brand_palette_for(&state, tenant, &clean).await
        }
    }

    /// Copy a card into a new slug (same account), keeping its content and colours.
    fn duplicate_card(
        &self,
        editor: &Editor,
        from: &StoredCard,
        slug: &str,
    ) -> impl std::future::Future<Output = Result<StoredCard, String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let from_id = from.id.clone();
        let slug = slug.trim().to_ascii_lowercase();
        let content = from.content.clone();
        let show_powered_by = from.show_powered_by;
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let from_uuid = Uuid::parse_str(&from_id).map_err(|_| "Card not found".to_string())?;
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE lower(slug) = lower($1) \
                 AND tenant_id = $2)",
            )
            .bind(&slug)
            .bind(tenant)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if taken {
                return Err("That link name is taken.".to_string());
            }
            let new_id = Uuid::new_v4();
            let res = sqlx::query(
                "INSERT INTO kinetic_cards \
                    (id, user_id, tenant_id, slug, title, bio, avatar_url, template_type, \
                     video_provider, video_id, bg_color, text_color, accent_color, \
                     button_bg_color, button_text_color, instagram_url, facebook_url, twitter_url, \
                     youtube_url, linkedin_url, tiktok_url, is_active, layout_blocks, \
                     meta_description, logo_url, tagline, consent_required, cookie_policy_url, \
                     age_gate_type, age_gate_message, consent_decline_redirect, theme, scheme, \
                     base_color, gradient_type, gradient_from, gradient_to, pattern, motion, \
                     seo_title, seo_description, seo_image, seo_noindex, seo_keywords, \
                     legal_overrides, header_code, footer_code, body_code, \
                     cookie_banner_enabled, cookie_banner_privacy_url, reward_campaign_slug, \
                     reward_campaign_name, content_v2, layout_version, links_to, \
                     migration_notes, ada_toolbar, ada_badge, glow_a, glow_b, button_2_color, \
                     border_color, panel_opacity, shadow, ignore_palette) \
                 SELECT $1, user_id, tenant_id, $2, title, bio, avatar_url, template_type, \
                     video_provider, video_id, bg_color, text_color, accent_color, \
                     button_bg_color, button_text_color, instagram_url, facebook_url, twitter_url, \
                     youtube_url, linkedin_url, tiktok_url, is_active, layout_blocks, \
                     meta_description, logo_url, tagline, consent_required, cookie_policy_url, \
                     age_gate_type, age_gate_message, consent_decline_redirect, theme, scheme, \
                     base_color, gradient_type, gradient_from, gradient_to, pattern, motion, \
                     seo_title, seo_description, seo_image, seo_noindex, seo_keywords, \
                     legal_overrides, header_code, footer_code, body_code, \
                     cookie_banner_enabled, cookie_banner_privacy_url, reward_campaign_slug, \
                     reward_campaign_name, content_v2, layout_version, links_to, \
                     migration_notes, ada_toolbar, ada_badge, glow_a, glow_b, button_2_color, \
                     border_color, panel_opacity, shadow, ignore_palette \
                 FROM kinetic_cards WHERE id = $3 AND tenant_id = $4",
            )
            .bind(new_id)
            .bind(&slug)
            .bind(from_uuid)
            .bind(tenant)
            .execute(&pool)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "Kinetic 2 duplicate insert failed");
                "Could not duplicate this card. Try again.".to_string()
            })?;
            if res.rows_affected() != 1 {
                return Err("Card not found".to_string());
            }
            Ok(StoredCard {
                id: new_id.to_string(),
                slug,
                content,
                show_powered_by,
            })
        }
    }

    /// Store a picture the editor uploaded into the app's block image store and return its
    /// public address (the same /api/v1/public/block-image/<id> the v1 editor uses).
    fn store_image(
        &self,
        editor: &Editor,
        card_id: &str,
        _kind: ImageKind,
        mime: &str,
        bytes: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send {
        let pool = self.state.pool.clone();
        let uid = editor.user_id.clone();
        let card_id = card_id.to_string();
        let mime = mime.to_string();
        async move {
            let tenant = tenant_of_user(&pool, &uid).await?;
            let card_uuid = Uuid::parse_str(&card_id).map_err(|_| "Card not found".to_string())?;
            let owned: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2)",
            )
            .bind(card_uuid)
            .bind(tenant)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            if !owned {
                return Err("Card not found".to_string());
            }
            let id = Uuid::new_v4();
            sqlx::query(
                r#"INSERT INTO kinetic_block_images
                      (id, variant_w, tenant_id, content_type, bytes, width, height)
                   VALUES ($1, 0, $2, $3, $4, 0, 0)"#,
            )
            .bind(id)
            .bind(tenant)
            .bind(&mime)
            .bind(&bytes)
            .execute(&pool)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "Kinetic 2 image store failed");
                "Could not save the picture. Try again.".to_string()
            })?;
            Ok(format!("/api/v1/public/block-image/{id}"))
        }
    }

    /// A v2 card page view: counted in the same analytics tables the v1 card page writes
    /// (kinetic_card_events / kinetic_card_daily_stats / kinetic_card_locations), so the console's
    /// card analytics see v2 cards. Also fills the per-card analytics head HTML the sync
    /// `extra_head_html` hook reads for this render.
    fn card_viewed(
        &self,
        card: &StoredCard,
        headers: &HeaderMap,
    ) -> impl std::future::Future<Output = ()> + Send {
        let pool = self.state.pool.clone();
        let cid = card.id.clone();
        let headers = headers.clone();
        async move {
            let Ok(card_uuid) = Uuid::parse_str(&cid) else {
                return;
            };
            let tenant =
                sqlx::query_scalar::<_, Uuid>("SELECT tenant_id FROM kinetic_cards WHERE id = $1")
                    .bind(card_uuid)
                    .fetch_optional(&pool)
                    .await
                    .ok()
                    .flatten();
            let Some(tenant) = tenant else {
                return;
            };
            // Analytics head HTML for this card's account (GA4 / Meta pixel), cached for the
            // sync hook that runs later in this same render.
            let site_meta: Option<Value> = sqlx::query_scalar(
                "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'site_meta'",
            )
            .bind(tenant)
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten();
            let head = site_meta
                .as_ref()
                .and_then(analytics_head_html)
                .unwrap_or_default();
            {
                let mut cache = head_cache().lock().unwrap_or_else(|e| e.into_inner());
                if cache.len() > 5000 {
                    cache.clear();
                }
                if head.is_empty() {
                    cache.remove(&cid);
                } else {
                    cache.insert(cid.clone(), head);
                }
            }
            let ua: Option<String> = headers
                .get(header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.chars().filter(|c| !c.is_control()).take(500).collect())
                .filter(|s: &String| !s.trim().is_empty());
            let (browser, os) = crate::handlers::card_analytics_handler::parse_user_agent(
                ua.as_deref().unwrap_or(""),
            );
            let country = crate::handlers::card_analytics_handler::edge_country(&headers);
            let inserted = sqlx::query(
                "INSERT INTO kinetic_card_events \
                    (id, card_id, tenant_id, event_type, user_agent, browser_family, os_family, country) \
                 VALUES (gen_random_uuid(), $1, $2, 'view', $3, $4, $5, $6)",
            )
            .bind(card_uuid)
            .bind(tenant)
            .bind(&ua)
            .bind(&browser)
            .bind(&os)
            .bind(&country)
            .execute(&pool)
            .await;
            if inserted.is_err() {
                return;
            }
            let _ = sqlx::query(
                "INSERT INTO kinetic_card_daily_stats \
                    (id, card_id, tenant_id, stat_date, views, clicks, shares) \
                 VALUES (gen_random_uuid(), $1, $2, CURRENT_DATE, 1, 0, 0) \
                 ON CONFLICT (card_id, stat_date, (COALESCE(utm_source, '')), \
                              (COALESCE(utm_medium, '')), (COALESCE(utm_campaign, ''))) \
                 DO UPDATE SET views = kinetic_card_daily_stats.views + 1",
            )
            .bind(card_uuid)
            .bind(tenant)
            .execute(&pool)
            .await;
            if let Some(cc) = country.as_deref() {
                let _ = sqlx::query(
                    "INSERT INTO kinetic_card_locations \
                        (id, card_id, tenant_id, country, region, city, view_count, last_seen) \
                     VALUES (gen_random_uuid(), $1, $2, $3, NULL, NULL, 1, now()) \
                     ON CONFLICT (card_id, country, COALESCE(region, ''), COALESCE(city, '')) \
                     DO UPDATE SET view_count = kinetic_card_locations.view_count + 1, \
                        last_seen = now()",
                )
                .bind(card_uuid)
                .bind(tenant)
                .bind(cc)
                .execute(&pool)
                .await;
            }
        }
    }

    /// The account's analytics head HTML (GA4 measurement id / Meta pixel id from site_meta),
    /// filled by `card_viewed` earlier in the same render.
    fn extra_head_html(&self, card: &StoredCard) -> Option<String> {
        let cache = head_cache().lock().ok()?;
        cache.get(&card.id).cloned().filter(|s| !s.is_empty())
    }
}

/// Per-card analytics head HTML, filled by the async `card_viewed` hook and read by the sync
/// `extra_head_html` hook in the same page render.
fn head_cache() -> &'static std::sync::Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// GA4 + Meta pixel tags from the account's `site_meta` (the same tags the v1 card page adds).
/// Each id is checked to a safe alphabet before it goes into the page.
fn analytics_head_html(site_meta: &Value) -> Option<String> {
    let ga = site_meta
        .get("google_analytics_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 40
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        });
    let fb = site_meta
        .get("facebook_pixel_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_digit()));
    let mut out = String::new();
    if let Some(s) = &ga {
        out.push_str(&format!(
            "<script async src=\"https://www.googletagmanager.com/gtag/js?id={0}\"></script><script>window.dataLayer=window.dataLayer||[];function gtag(){{dataLayer.push(arguments);}}gtag('js',new Date());gtag('config','{0}');</script>\n",
            s
        ));
    }
    if let Some(s) = &fb {
        out.push_str(&format!(
            "<script>!function(f,b,e,v,n,t,s){{if(f.fbq)return;n=f.fbq=function(){{n.callMethod?n.callMethod.apply(n,arguments):n.queue.push(arguments)}};if(!f._fbq)f._fbq=n;n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}}(window,document,'script','https://connect.facebook.net/en_US/fbevents.js');fbq('init','{}');fbq('track','PageView');</script><noscript><img height=\"1\" width=\"1\" src=\"https://www.facebook.com/tr?id={}&ev=PageView&noscript=1\"/></noscript>\n",
            s, s
        ));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytics_head_uses_safe_ids_only() {
        let v =
            serde_json::json!({ "google_analytics_id": "G-ABC123", "facebook_pixel_id": "123456" });
        let h = analytics_head_html(&v).expect("tags for valid ids");
        assert!(h.contains("gtag/js?id=G-ABC123"));
        assert!(h.contains("fbq('init','123456')"));
        // An id that could break out of the script is refused, and nothing is emitted.
        let bad = serde_json::json!({ "google_analytics_id": "G-1\"><script>alert(1)</script>" });
        assert!(analytics_head_html(&bad).is_none());
        assert!(analytics_head_html(&serde_json::json!({})).is_none());
    }
}
