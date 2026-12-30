//! `GET /api/v1/public/card-preview/<slug>.png` — the auto-generated link-preview picture.
//!
//! ## What it is
//!
//! The picture a shared card link shows when the owner has set NO image of their own (kanban
//! t_94bee226, David 2026-12-30). It is drawn from the card's own content — title, one supporting
//! line, its accent colours and its profile picture (or its title's first letter) — by
//! [`crate::card_preview`], and never from anything belonging to FunnelSwift.
//!
//! The og:image chain in `kinetic_handler::render_card_inner` puts this URL LAST, so a "Share
//! image" (`seo_image`), a photo block, the profile picture, the account logo or the site's
//! social image always wins; this is the fallback that means a card with no picture at all still
//! previews as itself.
//!
//! ## Why it is public, and why the URL carries `?t=`
//!
//! Public for the same reason the image-block picture and the profile picture are: a social
//! crawler fetches an `og:image` with no credential, and the only bytes this route can return are
//! drawn from a card that is already published (archived cards are 404, exactly like the page).
//!
//! A card's slug is unique inside its WORKSPACE, not across the install — measured 2026-12-30:
//! `david` exists in five workspaces and `services` in two. So the og:image URL names the
//! workspace as `?t=<tenant_id>`, and a request for the same slug in another workspace can never
//! be served the wrong card. Without `?t=` the workspace that CLAIMS the request's host decides
//! (the same rule the page itself uses), so a hand-typed URL on the card's own host still works.
//!
//! `?v=` is the card's `updated_at` stamp, written into the URL the page emits: its presence is
//! what allows the long `Cache-Control`, and a saved change to the card is a NEW URL, so the
//! social networks re-scrape a changed picture instead of keeping the old one.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use sqlx::Row;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

use crate::card_preview::{self, CardPreview};
use crate::state::AppState;

/// Bytes of rendered previews, keyed by the fingerprint of everything the picture is drawn from.
/// Capped and cleared when full: a crawler storm on a handful of cards must not re-draw the same
/// 1200x630 picture for every fetch, and one popular card must not grow this without bound.
static PREVIEW_CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
const PREVIEW_CACHE_MAX: usize = 128;

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    /// The workspace that owns the card (the unambiguous scope when two workspaces share a slug).
    pub t: Option<String>,
    /// The card's `updated_at` stamp — present ⇒ the URL is content-stamped, so cache it long.
    pub v: Option<String>,
}

fn plain(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

/// FNV-1a over the fingerprint string — a short, stable ETag / cache key (no crypto needed: it
/// names a picture, it is not a secret).
fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Which of the app's two picture stores a card's stored `avatar_url` names, if any: the profile
/// picture (`/api/v1/auth/avatar/<user_id>`) or an uploaded image-block picture
/// (`/api/v1/public/block-image/<id>`). An external URL is `None` — the renderer never fetches a
/// URL over the network to draw a preview.
#[derive(Debug, PartialEq)]
enum AvatarStore {
    User(Uuid),
    BlockImage(Uuid),
}

fn avatar_store_ref(avatar_url: &str) -> Option<AvatarStore> {
    let path = avatar_url.trim().split('?').next().unwrap_or("").trim();
    if let Some(id) = path.strip_prefix("/api/v1/auth/avatar/") {
        return Uuid::parse_str(id.trim_matches('/'))
            .ok()
            .map(AvatarStore::User);
    }
    if let Some(id) = path.strip_prefix("/api/v1/public/block-image/") {
        return Uuid::parse_str(id.trim_matches('/'))
            .ok()
            .map(AvatarStore::BlockImage);
    }
    None
}

/// The picture behind a card's `avatar_url`, when it is one this app stores. Anything else (an
/// external URL, a missing row) is `None` and the picture is drawn with the card's initial instead.
async fn stored_avatar(state: &AppState, avatar_url: &str) -> Option<Vec<u8>> {
    match avatar_store_ref(avatar_url)? {
        AvatarStore::User(user_id) => {
            sqlx::query_scalar("SELECT bytes FROM user_avatars WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten()
        }
        AvatarStore::BlockImage(image_id) => sqlx::query_scalar(
            "SELECT bytes FROM kinetic_block_images WHERE id = $1 AND variant_w = 0",
        )
        .bind(image_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten(),
    }
}

/// `GET /api/v1/public/card-preview/<slug>.png?t=<tenant>&v=<updated_at>` — the card's own
/// auto-generated preview picture, 1200x630 PNG.
pub async fn serve(
    Path(file): Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    headers: HeaderMap,
    Query(q): Query<PreviewQuery>,
    State(state): State<AppState>,
) -> Response {
    // The suffix IS the format: only `<slug>.png` is served.
    let Some(slug) = file.strip_suffix(".png") else {
        return plain(StatusCode::NOT_FOUND, "Not found");
    };
    let slug = slug.trim().to_string();
    if slug.is_empty() {
        return plain(StatusCode::NOT_FOUND, "Not found");
    }

    // The workspace: `?t=` when the page wrote it (always, for the og:image URL), otherwise the
    // workspace that claims this request's host — the same scoping the public page itself uses.
    let scope = match q
        .t
        .as_deref()
        .map(str::trim)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        Some(t) => Some(t),
        None => crate::handlers::kinetic_handler::request_scope(&state, &host, &headers).await,
    };

    let row = sqlx::query(
        "SELECT k.id, k.tenant_id, k.title, k.bio, k.tagline, k.meta_description, \
                k.accent_color, k.bg_color, k.text_color, k.gradient_from, k.gradient_to, \
                k.avatar_url, k.updated_at \
           FROM kinetic_cards k \
          WHERE k.slug = $1 AND k.is_active AND ($2::uuid IS NULL OR k.tenant_id = $2) \
          ORDER BY (k.tenant_id = $2) DESC NULLS LAST, k.created_at ASC, k.id \
          LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => return plain(StatusCode::NOT_FOUND, "Not found"),
        Err(e) => {
            tracing::error!("card-preview lookup failed for slug '{}': {}", slug, e);
            return plain(StatusCode::INTERNAL_SERVER_ERROR, "Could not load the card");
        }
    };

    let card_id: Uuid = row.try_get("id").unwrap_or_default();
    let Some(tenant_id) = row.try_get::<Option<Uuid>, _>("tenant_id").ok().flatten() else {
        return plain(StatusCode::NOT_FOUND, "Not found");
    };
    let text_of = |col: &str| -> String {
        row.try_get::<Option<String>, _>(col)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let title = text_of("title");
    let tagline = text_of("tagline");
    let bio = text_of("bio");
    let meta_description = text_of("meta_description");
    let accent = text_of("accent_color");
    let bg = text_of("bg_color");
    let text_color = text_of("text_color");
    let gradient_from = text_of("gradient_from");
    let gradient_to = text_of("gradient_to");
    let avatar_url = text_of("avatar_url");
    let updated_ts: i64 = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at")
        .ok()
        .flatten()
        .map(|d| d.timestamp())
        .unwrap_or(0);

    // One supporting line: the tagline, else the first non-empty line of the bio, else the meta
    // description. Trimmed to a length the 1200px card actually shows.
    let first_bio_line = bio
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    let subtitle = [
        tagline.trim(),
        first_bio_line.as_str(),
        meta_description.trim(),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or("")
    .chars()
    .take(120)
    .collect::<String>();

    // The card's OWN address line — its username's kntcrd.com link when the workspace has claimed
    // one (that address always resolves to this workspace). Never FunnelSwift's own domain advert.
    let username = crate::handlers::kinetic_handler::tenant_username(&state, tenant_id).await;
    let footer = match username.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => format!("kntcrd.com/{u}"),
        None => String::new(),
    };

    let avatar = if avatar_url.trim().is_empty() {
        None
    } else {
        stored_avatar(&state, &avatar_url).await
    };

    // The fingerprint of everything the picture is drawn from: the card id, the save stamp, the
    // words, the colours, the avatar pointer and the avatar's byte length, and the address line.
    let fingerprint = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        card_id,
        updated_ts,
        title,
        subtitle,
        accent,
        bg,
        text_color,
        gradient_from,
        gradient_to,
        avatar_url,
        avatar.as_ref().map(|b| b.len()).unwrap_or(0),
        footer
    );
    let etag = format!("\"{:016x}\"", fnv1a(&fingerprint));

    // A crawler re-fetching the same card gets 304 while nothing changed.
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if inm.trim() == etag {
            return Response::builder()
                .status(StatusCode::NOT_MODIFIED)
                .header(header::ETAG, etag)
                .header(
                    header::CACHE_CONTROL,
                    "public, max-age=86400, stale-while-revalidate=604800",
                )
                .body(axum::body::Body::empty())
                .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, "Could not answer"));
        }
    }

    // Cache hit → the same bytes, no re-draw.
    let cache = PREVIEW_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&etag) {
            return png_response(hit.clone(), &etag, q.v.is_some());
        }
    }

    // Draw off the reactor: this is CPU work (pixel loops + PNG encode).
    let owned = (
        title,
        subtitle,
        accent,
        bg,
        text_color,
        gradient_from,
        gradient_to,
        avatar,
        footer,
    );
    let drawn = tokio::task::spawn_blocking(move || {
        let (title, subtitle, accent, bg, text_color, gradient_from, gradient_to, avatar, footer) =
            owned;
        let card = CardPreview {
            title: &title,
            subtitle: &subtitle,
            accent: &accent,
            bg: &bg,
            text: &text_color,
            gradient_from: &gradient_from,
            gradient_to: &gradient_to,
            avatar: avatar.as_deref(),
            footer: &footer,
        };
        card_preview::render(&card)
    })
    .await;
    let png = match drawn {
        Ok(Ok(b)) => Arc::new(b),
        Ok(Err(e)) => {
            tracing::error!("card-preview render failed for card {}: {}", card_id, e);
            return plain(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not make the preview picture",
            );
        }
        Err(e) => {
            tracing::error!(
                "card-preview render task failed for card {}: {}",
                card_id,
                e
            );
            return plain(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not make the preview picture",
            );
        }
    };

    if let Ok(mut map) = cache.lock() {
        if map.len() >= PREVIEW_CACHE_MAX {
            map.clear();
        }
        map.insert(etag.clone(), png.clone());
    }
    png_response(png, &etag, q.v.is_some())
}

fn png_response(bytes: Arc<Vec<u8>>, etag: &str, stamped: bool) -> Response {
    let cache_control = if stamped {
        "public, max-age=86400, stale-while-revalidate=604800"
    } else {
        "public, max-age=300"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::ETAG, etag)
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(axum::body::Body::from(bytes.as_ref().clone()))
        .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, "Could not answer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_is_stable_and_short() {
        assert_eq!(fnv1a("abc"), fnv1a("abc"));
        assert_ne!(fnv1a("abc"), fnv1a("abd"));
        assert_eq!(format!("\"{:016x}\"", fnv1a("abc")).len(), 18);
    }

    #[test]
    fn stored_avatar_paths_are_only_the_two_in_app_stores() {
        // Pure path recognition (no DB): the two shapes the app stores are recognised, and a
        // foreign or external URL is not — so the renderer never fetches anything.
        let uid = Uuid::new_v4();
        assert_eq!(
            avatar_store_ref(&format!("/api/v1/auth/avatar/{uid}?v=123")),
            Some(AvatarStore::User(uid))
        );
        assert_eq!(
            avatar_store_ref(&format!("/api/v1/public/block-image/{uid}")),
            Some(AvatarStore::BlockImage(uid))
        );
        assert_eq!(avatar_store_ref("https://cdn.example.com/a.png"), None);
        assert_eq!(avatar_store_ref("/api/v1/auth/avatar/not-a-uuid"), None);
        assert_eq!(avatar_store_ref(""), None);
    }
}
