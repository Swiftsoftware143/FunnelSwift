use crate::error::{AppError, AppResult};
use crate::features;
use crate::models::affiliate::*;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::json;
use uuid::Uuid;

/// Stored form of an affiliate's address, or a sentence naming the field.
///
/// `affiliates.email` is not a detail: it is the KEY this person is found by. The portal resolves
/// the signed-in user's affiliate row with `WHERE email = $1` (`affiliate_portal_handler`), and a
/// commission is credited by matching the referring customer's login against it
/// (`affiliate_tracking_handler`). So a value that is not an address, or one stored with capitals
/// no lookup will ever produce, is an affiliate who can never sign in to their portal and can never
/// be credited. Measured live 2026-10-29 before this guard: `POST /api/v1/affiliates` with
/// `{"name":"…","email":"not-an-email"}` answered **201** and stored the row, and the console's own
/// `<input type=email>` is the only thing that ever refused it — an API caller was not refused at
/// all. Same class and same module as the leads door (`email_addr::check_lead_address`, 2026-10-29).
///
/// An EMPTY address stays legal: the console's Email field is optional, and an affiliate record with
/// no address is a separate (visible) state, not a typo. Anything non-empty is trimmed and
/// lowercased, because every read of this column is an exact match.
fn affiliate_email_for_storage(raw: &str) -> AppResult<String> {
    if raw.trim().is_empty() {
        return Ok(String::new());
    }
    crate::security::email_addr::normalize(raw).map_err(AppError::UnprocessableEntity)
}

/// `affiliates.name` and `affiliates.industry` are `varchar(255)` — the cap and the storability
/// check are the live column width, so nothing that used to fit is refused.
const AFFILIATE_TEXT_CHARS: usize = 255;

/// Refuse or scrub the affiliate form's free text before ANY write.
///
/// MEASURED LIVE 2026-11-26: `POST /api/v1/affiliates` with a pasted NUL byte (U+0000 — what a
/// copy out of a PDF or another CRM carries) answered a raw `500 {"error":"Database error"}` and
/// LOST the affiliate. Three fields did it: `name` and `industry` are `varchar(255)`, where
/// Postgres refuses the byte outright (`invalid byte sequence for encoding "UTF8": 0x00`), and
/// `override_note`/`tax_docs`/`tags` are text/jsonb, where the same byte fails one layer down
/// (`unsupported Unicode escape sequence`).
///
/// The split is the house one: a FIELD THE OPERATOR CAN SEE AND FIX (`name`, `industry`) is
/// refused and named, so the console can highlight it; an invisible byte inside a note or a blob
/// is scrubbed, because there is nothing to point at and the rest of what they typed is still
/// what they meant. The same guard runs on the edit door (`PUT /api/v1/affiliates/:id`), which
/// takes the same fields.
fn check_affiliate_text(name: Option<&str>, industry: Option<&str>) -> AppResult<()> {
    crate::security::lead_fields::check("name", name, AFFILIATE_TEXT_CHARS)
        .map_err(AppError::UnprocessableEntity)?;
    crate::security::lead_fields::check("industry", industry, AFFILIATE_TEXT_CHARS)
        .map_err(AppError::UnprocessableEntity)?;
    Ok(())
}

fn generate_affiliate_id() -> String {
    let now = chrono::Utc::now();
    let date_part = now.format("%m%d%Y").to_string();
    let random_part: String = (0..5)
        .map(|_| {
            let n = rand::random::<u8>() % 36;
            if n < 10 {
                (b'0' + n) as char
            } else {
                (b'A' + n - 10) as char
            }
        })
        .collect();
    format!("AFF-{}-{}", date_part, random_part)
}

/// Explicit column list for `affiliates`.
///
/// The money columns (`commission_rate`, `override_commission_rate`) are selected WITHOUT a
/// `::float8` cast so they decode straight into `Affiliate`'s `Decimal` fields (the migration that
/// widens these columns to `numeric(14,4)`). The columns must be listed explicitly: `SELECT *` dies
/// at runtime the moment a real row is decoded (kanban t_4385aa2c).
///
/// A MACRO, not a `const`, since the widened gate rule 5d (2026-10-02) reports a statement BUILT at
/// run time: `format!("SELECT {} FROM …", COLS)` assembles SQL in the binary. The sanctioned shape
/// (gate-pre-build.sh rule 5d, and what WorkflowSwift's handlers already do) is compile-time
/// assembly — `cols!()` expands to a string LITERAL, so every `concat!` below is ONE literal to the
/// compiler and `concat!` is blind to it, deliberately. The SQL text is byte-identical to what the
/// `format!` produced.
macro_rules! affiliate_cols {
    () => {
        "id, tenant_id, name, email, industry, \
    commission_rate, tax_docs, is_active, is_visible, tags, \
    created_at, updated_at, override_commission_rate, \
    override_note, rate_reason, rate_band_id, rate_updated_at, user_id, \
    approval_status, application_notes, reviewed_by, approved_at, attribution_window_months, \
    traffic_source, application_alert_sent_at, \
    coreswift_sync_status, coreswift_sync_error, coreswift_synced_at, coreswift_list_id"
    };
}

/// `affiliate_commissions.amount` is NUMERIC and decodes into `AffiliateCommission`'s `Decimal`
/// field without a cast.
macro_rules! affiliate_commission_cols {
    () => {
        "id, affiliate_id, lead_id, \
    amount, status, paid_at, created_at"
    };
}

/// The three statements these columns are read by, assembled at COMPILE time (see `affiliate_cols!`).
const SQL_LIST_AFFILIATES: &str = concat!(
    "SELECT ",
    affiliate_cols!(),
    " FROM affiliates WHERE tenant_id = $1 ORDER BY created_at DESC"
);

const SQL_AFFILIATE_BY_ID: &str = concat!(
    "SELECT ",
    affiliate_cols!(),
    " FROM affiliates WHERE id = $1 AND tenant_id = $2"
);

const SQL_COMMISSIONS_BY_AFFILIATE: &str = concat!(
    "SELECT ",
    affiliate_commission_cols!(),
    " FROM affiliate_commissions WHERE affiliate_id = $1 ORDER BY created_at DESC"
);

pub async fn list_affiliates(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<Affiliate>>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let affiliates = sqlx::query_as::<_, Affiliate>(SQL_LIST_AFFILIATES)
        .bind(tenant_id)
        .fetch_all(&state.pool)
        .await?;

    Ok(Json(affiliates))
}

pub async fn create_affiliate(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Json(req): Json<CreateAffiliateRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    features::enforce_feature_limit(&state, tenant_id, "max_affiliates", "Affiliates").await?;

    // Storability first: a control character or an over-long name/industry must be a named 422,
    // never the raw 500 this door answered before (measured 2026-11-26).
    check_affiliate_text(Some(req.name.as_str()), req.industry.as_deref())?;

    // Refuse a value that is not an address BEFORE the duplicate check, so the caller is told
    // about the typo itself instead of being told a malformed string "already exists".
    let email = affiliate_email_for_storage(&req.email)?;

    // A TEAM MEMBER IS NOT AN AFFILIATE (David, 2026-12-11). An affiliate earns commission from the
    // business, so an address that already belongs to someone working inside this workspace cannot
    // also be paid by it — that is a person paying themselves, and it makes the commission ledger lie
    // about what the affiliate programme costs. The rule is deliberately simple: an affiliate is its
    // OWN account with its OWN email. Nothing to reconcile, nothing to exempt.
    if !email.is_empty() {
        let is_teammate: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM users WHERE lower(btrim(email)) = lower(btrim($1)) AND tenant_id = $2)",
        )
        .bind(&email)
        .bind(tenant_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(false);

        if is_teammate {
            return Err(AppError::BadRequest(
                "That address already belongs to someone on your team. An affiliate has to be its own account with its own email — a team member cannot earn commission from the business they work for."
                    .to_string(),
            ));
        }
    }

    // ONE AFFILIATE PER EMAIL (kanban t_e54fd761, rule 3). The same address is the same affiliate
    // EVERYWHERE — not per workspace — so a person who is already an affiliate is never minted a
    // second row (and a second code). The global unique index `uniq_affiliates_normalized_email`
    // backs this; the pre-check answers a clean 400 instead of a raw sqlx unique violation.
    if !email.is_empty() {
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT id FROM affiliates WHERE lower(btrim(email)) = lower(btrim($1)) LIMIT 1",
        )
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;

        if existing.is_some() {
            return Err(AppError::BadRequest(format!(
                "An affiliate with email '{}' already exists. One email is one affiliate — the same person keeps one account and one code.",
                email
            )));
        }
    }

    let aff_id = generate_affiliate_id();

    // ATTRIBUTION WINDOW (kanban t_e76597e1): a manually added affiliate is active immediately, so
    // it carries the value in force NOW — the same snapshot an approval writes. NULL = lifetime.
    let window = crate::commission::load_attribution_window_months(&state.pool).await;

    sqlx::query(
        "INSERT INTO affiliates (id, tenant_id, name, email, industry, commission_rate, override_commission_rate, override_note, tax_docs, tags, is_visible, attribution_window_months) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(&aff_id)
    .bind(tenant_id)
    .bind(&req.name)
    .bind(&email)
    .bind(&req.industry)
    .bind(req.commission_rate)
    .bind(req.override_commission_rate)
    // The note and the two jsonb blobs: an invisible NUL is scrubbed rather than refused
    // (see `check_affiliate_text`) — a jsonb string cannot hold one either.
    .bind(
        req.override_note
            .as_deref()
            .map(crate::security::lead_fields::strip_nul),
    )
    .bind(
        req.tax_docs
            .as_ref()
            .map(crate::security::lead_fields::strip_nul_json),
    )
    .bind(
        req.tags
            .as_ref()
            .map(crate::security::lead_fields::strip_nul_json),
    )
    .bind(req.is_visible)
    .bind(window)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": aff_id, "message": "Affiliate created"})),
    ))
}

pub async fn get_affiliate(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Affiliate>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let affiliate = sqlx::query_as::<_, Affiliate>(SQL_AFFILIATE_BY_ID)
        .bind(&id)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    Ok(Json(affiliate))
}

pub async fn update_affiliate(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateAffiliateRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let existing = sqlx::query_as::<_, Affiliate>(SQL_AFFILIATE_BY_ID)
        .bind(&id)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    // The same rule at the edit door: a typo, or capitals the portal lookup can never produce,
    // is the same dead affiliate. An ABSENT email still means "leave the stored one alone".
    let email_val = match req.email.as_deref() {
        Some(raw) => affiliate_email_for_storage(raw)?,
        None => existing.email.clone(),
    };

    let tags_val = req
        .tags
        .as_ref()
        .map(crate::security::lead_fields::strip_nul_json)
        .or(existing.tags.clone());
    let visible_val = req.is_visible.or(existing.is_visible);

    // The edit door takes the same fields as the create door, so it takes the same guard:
    // measured 2026-11-26, a NUL in the pasted name/industry/note answered a raw 500 and the
    // edit was lost. Named 422 for the visible fields, scrub for the note and the blobs.
    check_affiliate_text(req.name.as_deref(), req.industry.as_deref())?;
    let note_val = req
        .override_note
        .as_deref()
        .map(crate::security::lead_fields::strip_nul);
    let tax_val = req
        .tax_docs
        .as_ref()
        .map(crate::security::lead_fields::strip_nul_json)
        .or(existing.tax_docs.clone());

    let result = sqlx::query(
        "UPDATE affiliates SET name=$1, email=$2, industry=$3, commission_rate=$4, tax_docs=$5, is_active=$6, tags=$7, is_visible=$8, override_commission_rate=CASE WHEN $9 THEN NULL ELSE COALESCE($10, override_commission_rate) END, override_note=CASE WHEN $9 THEN NULL ELSE COALESCE($11, override_note) END, updated_at=NOW() WHERE id=$12 AND tenant_id=$13",
    )
    .bind(req.name.unwrap_or(existing.name))
    .bind(&email_val)
    .bind(req.industry.or(existing.industry))
    .bind(req.commission_rate.or(existing.commission_rate))
    .bind(&tax_val)
    .bind(req.is_active.unwrap_or(existing.is_active))
    .bind(tags_val)
    .bind(visible_val)
    .bind(req.clear_override.unwrap_or(false))
    .bind(req.override_commission_rate)
    .bind(&note_val)
    .bind(&id)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Affiliate not found".into()));
    }

    Ok(Json(json!({"message": "Affiliate updated"})))
}

pub async fn get_affiliate_commissions(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<AffiliateCommission>>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // Verify affiliate exists and belongs to tenant
    let _ = sqlx::query_as::<_, Affiliate>(SQL_AFFILIATE_BY_ID)
        .bind(&id)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    let commissions = sqlx::query_as::<_, AffiliateCommission>(SQL_COMMISSIONS_BY_AFFILIATE)
        .bind(&id)
        .fetch_all(&state.pool)
        .await?;

    Ok(Json(commissions))
}
pub async fn delete_affiliate(
    auth: crate::auth::middleware::OwnerAuth,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let _existing = sqlx::query_as::<_, Affiliate>(SQL_AFFILIATE_BY_ID)
        .bind(&id)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Affiliate not found".into()))?;

    sqlx::query("DELETE FROM affiliates WHERE id = $1 AND tenant_id = $2")
        .bind(&id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({"message": "Affiliate deleted"})))
}
