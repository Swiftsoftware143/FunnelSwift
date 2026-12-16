//! Media Library — the account's MEDIA tab (David 2026-12-16, bus seq 6361/6366).
//!
//! Every asset the account uploads is stored in Cloudflare R2 (never a local file): the upload
//! PUTs the bytes into the bucket under `funnelswift/<tenant_id>/<asset_uuid>.<ext>`, then writes a
//! `media_assets` row carrying that `r2_key` and METADATA only (kind, mime, filename, byte size).
//! The console lists the store and every asset resolves to a URL — the public base when
//! `R2_PUBLIC_BASE`/`R2_PUBLIC_DEV` is configured, else a presigned (signed) URL the browser
//! fetches directly from the bucket.
//!
//! Account-level and SHARED: one row per asset keyed by tenant, referenced by items by id (never
//! copied per item). Delete removes the row AND the bucket object, leaving no local file anywhere.

use axum::{
    body::to_bytes,
    extract::{FromRequest, Multipart, Path, Request, State},
    http::{header, HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// The upload route path — named here so `body_deadline` raises its read limit for this path
/// (a body over axum's 2 MB default is refused by that middleware BEFORE the handler runs).
pub const PATH: &str = "/api/v1/media";

/// Largest image an upload may carry (PNG/JPEG/WebP/GIF).
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// Largest video an upload may carry (MP4/WebM) — a short clip, no transcode.
pub const MAX_VIDEO_BYTES: usize = 25 * 1024 * 1024;
/// The body ceiling the deadline middleware buffers for this path (largest video + multipart
/// framing headroom). The per-kind caps above are the authoritative refusal inside the handler.
pub const MAX_BODY_BYTES: usize = MAX_VIDEO_BYTES + 1024 * 1024;

/// SigV4 presigned URL lifetime — 7 days, the S3 maximum. The console list mints a fresh URL on
/// every load, so a stale one is never shown.
const SIGNED_URL_TTL_SECS: u32 = 7 * 24 * 3600;

fn ext_of(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        _ => "bin",
    }
}

/// `funnelswift/<account_id>/<asset_uuid>.<ext>` — the bucket object key, account-namespaced.
fn key_for(tenant_id: Uuid, asset_id: Uuid, mime: &str) -> String {
    format!("funnelswift/{tenant_id}/{asset_id}.{}", ext_of(mime))
}

/// Recognise a video by its bytes (never the caller's label): MP4 is ISO-BMFF (an `ftyp` box at
/// offset 4); WebM is EBML (the `0x1A45DFA3` magic). Images go through the shared magic-byte sniff.
fn sniff_video(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return Some("video/mp4");
    }
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("video/webm");
    }
    None
}

/// `(mime, kind)` recognised from the bytes. Images first (the shared sniff), then video.
fn sniff_media(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if let Some(m) = crate::image_store::sniff(bytes) {
        return Some((m, "image"));
    }
    if let Some(m) = sniff_video(bytes) {
        return Some((m, "video"));
    }
    None
}

/// Read an uploaded asset from EITHER a `multipart/form-data` form OR a raw body — the same split
/// the avatar/logo/block-image uploaders use, so one client works against every door. The format
/// is chosen by the `Content-Type` header; the asset is recognised by its BYTES in either arm.
/// Returns `(mime, kind, filename, bytes)`.
async fn read_request_media<S>(
    state: &S,
    headers: &HeaderMap,
    request: Request,
) -> AppResult<(String, String, Option<String>, Vec<u8>)>
where
    S: Send + Sync,
{
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = Multipart::from_request(request, state)
            .await
            .map_err(|e| AppError::BadRequest(format!("Invalid multipart body: {e}")))?;
        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|e| AppError::BadRequest(format!("Multipart error: {e}")))?
        {
            // Only a part that carries a filename is the asset; extra text parts are skipped.
            if field.file_name().is_none() {
                continue;
            }
            let filename = field.file_name().map(sanitize_filename);
            let data = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed to read the asset: {e}")))?;
            return finish_read(data.to_vec(), filename);
        }
        return Err(AppError::BadRequest("No file was uploaded".into()));
    }

    // Raw body.
    let data = to_bytes(request.into_body(), MAX_BODY_BYTES)
        .await
        .map_err(|_| {
            AppError::PayloadTooLarge(format!(
                "The asset is over {} MB",
                MAX_BODY_BYTES / 1024 / 1024
            ))
        })?;
    finish_read(data.to_vec(), None)
}

fn finish_read(
    data: Vec<u8>,
    filename: Option<String>,
) -> AppResult<(String, String, Option<String>, Vec<u8>)> {
    if data.is_empty() {
        return Err(AppError::BadRequest("The file is empty".into()));
    }
    let (mime, kind) = sniff_media(&data).ok_or_else(|| {
        AppError::BadRequest("Upload a PNG, JPEG, WebP or GIF image, or an MP4/WebM video".into())
    })?;
    let cap = if kind == "video" {
        MAX_VIDEO_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    if data.len() > cap {
        return Err(AppError::PayloadTooLarge(format!(
            "The {kind} must be {} MB or smaller",
            cap / 1024 / 1024
        )));
    }
    Ok((mime.to_string(), kind.to_string(), filename, data))
}

fn sanitize_filename(name: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = leaf
        .chars()
        .map(|c| if c.is_control() { '_' } else { c })
        .collect();
    let mut out: String = cleaned.chars().take(180).collect();
    if out.is_empty() {
        out = "asset".to_string();
    }
    out
}

fn tenant_of(auth: &AuthUser) -> AppResult<Uuid> {
    auth.tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))
}

fn user_of(auth: &AuthUser) -> AppResult<Uuid> {
    auth.user_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid user".into()))
}

/// The account's media store is managed by the owner/admin, the same gate as the account-default
/// legal text. Any member may view the list.
fn is_account_editor(auth: &AuthUser) -> bool {
    auth.is_admin
        || matches!(
            auth.role.as_str(),
            "admin" | "company_admin" | "owner" | "super_admin"
        )
}

/// The URL an asset serves as: the public base when configured, else a presigned URL. `None` when
/// this deployment has no R2 bucket wired (uploads then refuse with an honest message).
fn asset_url(state: &AppState, r2_key: &str) -> Option<String> {
    let r2 = state.r2.as_ref()?;
    match r2.public_url(r2_key) {
        Some(url) => Some(url),
        None => Some(r2.presign_get(r2_key, SIGNED_URL_TTL_SECS)),
    }
}

/// The asset metadata carried on a row (never the bytes). Grouped so `asset_json` stays small.
struct AssetMeta {
    kind: String,
    mime: String,
    filename: Option<String>,
    r2_key: String,
    byte_size: i64,
    created_at: String,
}

/// The shape the console and the MCP door both read.
fn asset_json(state: &AppState, id: Uuid, meta: &AssetMeta) -> Value {
    json!({
        "id": id.to_string(),
        "kind": meta.kind,
        "mime": meta.mime,
        "filename": meta.filename,
        "r2_key": meta.r2_key,
        "byte_size": meta.byte_size,
        "url": asset_url(state, &meta.r2_key),
        "created_at": meta.created_at,
    })
}

async fn fetch_asset(state: &AppState, tenant_id: Uuid, id: Uuid) -> AppResult<(Uuid, AssetMeta)> {
    let row = sqlx::query_as::<_, (Uuid, String, String, Option<String>, String, i64, String)>(
        "SELECT id, kind, mime, filename, r2_key, byte_size, created_at::text \
               FROM media_assets WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant_id)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Media asset not found".into()))?;
    let (id, kind, mime, filename, r2_key, byte_size, created_at) = row;
    Ok((
        id,
        AssetMeta {
            kind,
            mime,
            filename,
            r2_key,
            byte_size,
            created_at,
        },
    ))
}

/// `GET /api/v1/media` — the account's media store, newest first, each with a fresh URL.
pub async fn list_media(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let rows = sqlx::query_as::<_, (Uuid, String, String, Option<String>, String, i64, String)>(
        "SELECT id, kind, mime, filename, r2_key, byte_size, created_at::text \
           FROM media_assets WHERE tenant_id = $1 ORDER BY created_at DESC, id DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    let items = rows
        .into_iter()
        .map(
            |(id, kind, mime, filename, r2_key, byte_size, created_at)| {
                asset_json(
                    &state,
                    id,
                    &AssetMeta {
                        kind,
                        mime,
                        filename,
                        r2_key,
                        byte_size,
                        created_at,
                    },
                )
            },
        )
        .collect::<Vec<_>>();

    Ok(Json(json!({
        "items": items,
        "store": "cloudflare-r2",
        "r2_configured": state.r2.is_some(),
    })))
}

/// `GET /api/v1/media/:id` — one asset with a fresh URL (the console re-fetches this for a
/// stale presigned URL rather than reloading the whole list).
pub async fn get_media(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let (id, meta) = fetch_asset(&state, tenant_id, id).await?;
    Ok(Json(asset_json(&state, id, &meta)))
}

/// `POST /api/v1/media` — upload (multipart or raw body). Bytes go to R2; the row carries the key.
pub async fn upload_media(
    auth: AuthUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> AppResult<(StatusCode, Json<Value>)> {
    if !is_account_editor(&auth) {
        return Err(AppError::Forbidden(
            "only the account owner or an admin can add media".into(),
        ));
    }
    let tenant_id = tenant_of(&auth)?;
    let user_id = user_of(&auth)?;

    let r2 = state.r2.as_ref().ok_or_else(|| {
        AppError::Internal("Cloud storage is not configured for this install".into())
    })?;

    let (mime, kind, filename, bytes) = read_request_media(&state, &headers, request).await?;
    let byte_size = bytes.len() as i64;
    let asset_id = Uuid::new_v4();
    let r2_key = key_for(tenant_id, asset_id, &mime);

    // Bytes first: a row only exists once the bucket has the object.
    r2.put(&r2_key, bytes, &mime, true)
        .await
        .map_err(|e| AppError::Internal(format!("Cloud storage upload failed: {e}")))?;

    let insert = sqlx::query(
        "INSERT INTO media_assets (id, tenant_id, kind, mime, filename, r2_key, byte_size, created_by, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now(), now())",
    )
    .bind(asset_id)
    .bind(tenant_id)
    .bind(&kind)
    .bind(&mime)
    .bind(&filename)
    .bind(&r2_key)
    .bind(byte_size)
    .bind(user_id)
    .execute(&state.pool)
    .await;

    if let Err(e) = insert {
        // No orphaned object: the row is the record of the upload; without it, drop the bytes.
        let _ = r2.delete(&r2_key).await;
        return Err(AppError::Database(e));
    }

    Ok((
        StatusCode::CREATED,
        Json(asset_json(
            &state,
            asset_id,
            &AssetMeta {
                kind,
                mime,
                filename,
                r2_key,
                byte_size,
                created_at: chrono::Utc::now().to_rfc3339(),
            },
        )),
    ))
}

/// `DELETE /api/v1/media/:id` — remove the row AND the bucket object; nothing local is left.
pub async fn delete_media(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    if !is_account_editor(&auth) {
        return Err(AppError::Forbidden(
            "only the account owner or an admin can delete media".into(),
        ));
    }
    let tenant_id = tenant_of(&auth)?;

    let (_, meta) = fetch_asset(&state, tenant_id, id).await?;
    let r2_key = meta.r2_key;

    let r2 = state.r2.as_ref().ok_or_else(|| {
        AppError::Internal("Cloud storage is not configured for this install".into())
    })?;

    // Row first (the delete is the record); then the bucket object. If the object delete fails the
    // row is still gone, and the object is unreachable by the app (its key is no longer referenced).
    let deleted = sqlx::query("DELETE FROM media_assets WHERE tenant_id = $1 AND id = $2")
        .bind(tenant_id)
        .bind(id)
        .execute(&state.pool)
        .await?;

    if deleted.rows_affected() == 0 {
        return Err(AppError::NotFound("Media asset not found".into()));
    }

    r2.delete(&r2_key)
        .await
        .map_err(|e| AppError::Internal(format!("Cloud storage delete failed: {e}")))?;

    Ok(Json(json!({ "deleted": id.to_string(), "r2_key": r2_key })))
}
