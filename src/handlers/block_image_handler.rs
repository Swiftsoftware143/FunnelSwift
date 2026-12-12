//! `block_image_handler` — the pictures a card's IMAGE block shows (David, 2026-12-12).
//!
//! ## Why a new store and not a webroot
//!
//! This container binds only its release binary and `migrations/` (`docker inspect funnelswift`),
//! so a file written at run time dies with the next restart and no host webroot can serve it. The
//! bytes therefore live in the database and are streamed back — the SAME accept-store-serve path
//! the profile picture and the email logo already use ([`crate::image_store`]): one read (multipart
//! OR raw body), the 2 MB envelope, a MAGIC-BYTE sniff, and the sniffed content type pinned on the
//! way back out. No second uploader.
//!
//! ## Sizes
//!
//! One upload carries ONE image (the shared reader's contract). The editor uploads the original,
//! gets an id, then uploads each smaller width the browser can actually use as a separate call
//! (`?w=480`, `?w=960`, …) — each one is itself sniffed and stored, so a `srcset` only ever lists
//! bytes the server really holds. The console makes those small copies with a canvas, which keeps
//! image resizing out of the server's request path entirely (no CPU on the reactor, no new crate).
//!
//! ## Tenancy
//!
//! Uploads are authenticated and write the caller's own tenant. The READ is public on purpose: an
//! `<img src>` on a public card page cannot carry a bearer token, the id is an unguessable uuid,
//! and the only thing the route can ever return is a picture its owner already published on a page.
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::image_store;
use crate::state::AppState;

/// The original plus at most this many smaller widths. Four is what the editor offers (480/960/
/// 1440/1920); anything beyond it is a caller looping a resizer, not a picture on a card.
pub const MAX_VARIANTS: i64 = 4;

/// Upload-side query: the intrinsic size of the picture being sent (`width`/`height`, the ORIGINAL
/// call only) or, for a SMALLER copy, the image it belongs to (`of`) and the width it is (`w`).
#[derive(Debug, Deserialize)]
pub struct UploadQuery {
    /// Intrinsic width in pixels (the ORIGINAL call only).
    pub width: Option<u32>,
    /// Intrinsic height in pixels (the ORIGINAL call only).
    pub height: Option<u32>,
    /// The image a smaller copy belongs to (the VARIANT call only).
    pub of: Option<Uuid>,
    /// Which width this copy is (the VARIANT call only).
    pub w: Option<u32>,
}

/// Read-side query: which stored width to serve. Absent = the original.
#[derive(Debug, Deserialize)]
pub struct ReadQuery {
    pub w: Option<u32>,
}

fn tenant_of(auth: &AuthUser) -> AppResult<Uuid> {
    Uuid::parse_str(&auth.tenant_id).map_err(|_| AppError::BadRequest("Invalid tenant".into()))
}

/// A pixel count that is worth storing: 1..=8000. Anything else becomes 0 ("unknown"), which the
/// renderer simply omits — it never guesses an aspect ratio.
fn px(v: Option<u32>) -> i32 {
    match v {
        Some(n) if (1..=8000).contains(&n) => n as i32,
        _ => 0,
    }
}

/// `POST /api/v1/kinetic/block-images` — store a picture.
///
/// Two arms on ONE route (so the console has one upload address and the route census sees one):
/// with no `of` a NEW picture is stored (an id is minted, `width`/`height` recorded, and the
/// response carries the public URL the card will use); with `of=<id>&w=480` a SMALLER copy of an
/// existing picture is stored on the same id, so the public `srcset` only lists widths the server
/// really holds. A foreign id is a 404, exactly like every other scoped write in this app.
pub async fn upload(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Query(q): Query<UploadQuery>,
    request: axum::extract::Request,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    // The ONE shared image read: multipart or raw body, 2 MB envelope, magic-byte sniff.
    let (content_type, bytes) = image_store::read_request_image(&state, &headers, request).await?;

    if let Some(id) = q.of {
        let Some(w) = q.w.filter(|w| (16..=8000).contains(w)) else {
            return Err(AppError::BadRequest(
                "Say which width this copy is, for example &w=480".into(),
            ));
        };
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM kinetic_block_images WHERE id = $1 AND tenant_id = $2",
        )
        .bind(id)
        .bind(tenant_id)
        .fetch_one(&state.pool)
        .await?;
        if count == 0 {
            return Err(AppError::NotFound("Image not found".into()));
        }
        if count > MAX_VARIANTS {
            return Err(AppError::UnprocessableEntity(
                "That image already has every size this page needs.".into(),
            ));
        }
        // Upsert on the composite key: re-uploading the same width REPLACES that copy (a re-picked
        // picture at the same size must not leave two rows competing for the same srcset slot).
        let res = sqlx::query(
            r#"INSERT INTO kinetic_block_images
                  (id, variant_w, tenant_id, content_type, bytes)
               SELECT $1, $2, $3, $4, $5
                WHERE EXISTS (SELECT 1 FROM kinetic_block_images WHERE id = $1 AND tenant_id = $3)
               ON CONFLICT (id, variant_w) DO UPDATE
                  SET content_type = EXCLUDED.content_type, bytes = EXCLUDED.bytes"#,
        )
        .bind(id)
        .bind(w as i32)
        .bind(tenant_id)
        .bind(content_type)
        .bind(&bytes)
        .execute(&state.pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound("Image not found".into()));
        }
        return Ok(Json(json!({
            "id": id,
            "w": w,
            "url": format!("/api/v1/public/block-image/{id}?w={w}"),
        })));
    }

    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO kinetic_block_images
              (id, variant_w, tenant_id, content_type, bytes, width, height)
           VALUES ($1, 0, $2, $3, $4, $5, $6)"#,
    )
    .bind(id)
    .bind(tenant_id)
    .bind(content_type)
    .bind(&bytes)
    .bind(px(q.width))
    .bind(px(q.height))
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({
        "id": id,
        "url": format!("/api/v1/public/block-image/{id}"),
        "width": px(q.width),
        "height": px(q.height),
    })))
}

/// `GET /api/v1/public/block-image/:id?w=480` — stream a stored picture (public, like the avatar).
///
/// `Cache-Control` is long and immutable: the id names bytes that never change (a re-upload makes a
/// NEW id), so the edge and the browser may keep it. If a variant is missing the ORIGINAL is
/// served — a srcset candidate must never 404 into a broken picture.
pub async fn serve(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<ReadQuery>,
) -> AppResult<Response> {
    let wanted = q.w.map(|w| w as i32).unwrap_or(0);
    let row: Option<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT content_type, bytes FROM kinetic_block_images
          WHERE id = $1 AND variant_w = $2",
    )
    .bind(id)
    .bind(wanted)
    .fetch_optional(&state.pool)
    .await?;
    let row = match row {
        Some(r) => Some(r),
        None if wanted != 0 => {
            sqlx::query_as(
                "SELECT content_type, bytes FROM kinetic_block_images
                  WHERE id = $1 AND variant_w = 0",
            )
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
        }
        None => None,
    };
    let Some((content_type, bytes)) = row else {
        return Err(AppError::NotFound("Image not found".into()));
    };
    Response::builder()
        .status(200)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .header("X-Content-Type-Options", "nosniff")
        .body(axum::body::Body::from(bytes))
        .map_err(|_| AppError::Internal("Could not build the image response".into()))
}
