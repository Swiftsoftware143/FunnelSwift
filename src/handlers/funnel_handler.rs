use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::security::display_name::slugify;
use crate::state::AppState;
use crate::templates::html_escape;
use axum::{
    extract::{Path, State},
    http::{header::USER_AGENT, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

fn tenant_of(auth: &AuthUser) -> Uuid {
    Uuid::parse_str(&auth.tenant_id).unwrap_or_default()
}

/// The software products a lead-capture page may let a prospect choose (David, 2026-12-04).
///
/// The value stored is the product's NAME, because that is what the CoreSwift campaign triggers
/// are named after (`<Product> Prospect`). The picker accepts the canonical name or the lowercase
/// slug, and anything else falls back to the funnel's own product — never a made-up tag.
const PRODUCT_CHOICES: [(&str, &str); 5] = [
    ("CoreSwift", "CoreSwift — the CRM"),
    (
        "FunnelSwift",
        "FunnelSwift — landing pages and lead capture",
    ),
    ("IncentiveSwift", "IncentiveSwift — loyalty and rewards"),
    ("WorkflowSwift", "WorkflowSwift — automations"),
    ("MissedCall", "MissedCall — the AI receptionist"),
];

/// Canonical product name for a value typed into a link or posted by the picker.
fn canonical_product(raw: &str) -> Option<&'static str> {
    let wanted = raw.trim().to_ascii_lowercase().replace([' ', '-', '_'], "");
    PRODUCT_CHOICES
        .iter()
        .map(|(name, _)| *name)
        .find(|name| name.to_ascii_lowercase() == wanted)
}

/// The CoreSwift tag a product pick applies. No pick = no tag = no campaign enrolment.
fn product_tag(product: &str) -> String {
    format!("{product} Prospect")
}

pub async fn list_funnels(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth);
    // The four page strings ship with the LIST because the console's page editor prefills from the
    // row it already holds: one request, and the form cannot disagree with the row the customer
    // clicked. The gate columns ship as `password_protected` (a BOOLEAN — the hash never leaves the
    // database) plus the consent/age settings, so the same editor opens on the customer's own
    // choices (kanban t_78c342b5).
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT f.id, f.name, COALESCE(f.slug,'') AS slug, f.created_at, f.headline, f.subheadline, \
                f.cta_label, f.thank_you, f.is_active, f.ask_phone, \
                (f.password_hash IS NOT NULL) AS password_protected, \
                f.consent_required, f.age_gate_type, f.age_gate_message, f.consent_decline_redirect, \
                (SELECT count(*) FROM leads l \
                  WHERE l.tenant_id = f.tenant_id \
                    AND l.custom_fields->>'funnel_id' = f.id::text) AS lead_count, \
                f.views, \
                (p.funnel_id IS NOT NULL) AS has_blocks, (p.live IS NOT NULL) AS blocks_published \
         FROM funnels f LEFT JOIN landing_pages p ON p.funnel_id = f.id \
         WHERE f.tenant_id = $1 ORDER BY f.created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("list_funnels query failed: {:?}", e))
    .unwrap_or_default();
    // NAMED fields, not positional columns: one added column in the SELECT must never shift every
    // cell of the Funnels screen by one. (`rows` was a tuple until 2026-10-17; nothing consumed it,
    // so this is a shape fix, not a breaking change.)
    let funnels: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let id: Uuid = r.try_get("id").unwrap_or_default();
            let slug: String = r.try_get("slug").unwrap_or_default();
            let name: String = r.try_get("name").unwrap_or_default();
            json!({
                "id": id.to_string(),
                "name": name,
                "slug": slug,
                "created_at": r.try_get::<chrono::NaiveDateTime, _>("created_at").ok(),
                // The pause switch (migration 116): false means the public page shows a closed
                // notice and refuses submissions, while the row and its link stay exactly where
                // they are. Shipped in the LIST so the row's own button can say Pause or Resume
                // without a second request.
                "is_active": r.try_get::<bool, _>("is_active").unwrap_or(true),
                // Does the shared page ask for a phone number (migration 117)? Shipped so the
                // page editor opens on the customer's own choice instead of a blank checkbox.
                "ask_phone": r.try_get::<bool, _>("ask_phone").unwrap_or(false),
                // THE GATES (migration 175, kanban t_78c342b5) — the same settings a card carries.
                // Only whether a password EXISTS is projected; the hash itself never leaves the DB.
                "password_protected": r.try_get::<bool, _>("password_protected").unwrap_or(false),
                "consent_required": r.try_get::<bool, _>("consent_required").unwrap_or(false),
                "age_gate_type": r.try_get::<Option<String>, _>("age_gate_type").unwrap_or(None),
                "age_gate_message": r.try_get::<Option<String>, _>("age_gate_message").unwrap_or(None),
                "consent_decline_redirect": r.try_get::<Option<String>, _>("consent_decline_redirect").unwrap_or(None),
                // How many leads this funnel's public page has captured. A lead written by
                // `submit_funnel_lead` carries the funnel's id in `custom_fields.funnel_id`,
                // so the count is derived from the leads table rather than a second counter
                // that could drift from the rows it claims to count. The row is the proof.
                "lead_count": r.try_get::<i64, _>("lead_count").unwrap_or(0),
                // How many people have OPENED this page. The lead count above is the
                // numerator and this is the denominator, so the screen can show a conversion
                // rate instead of a bare number. Counted by `render_funnel` (link-preview
                // fetchers and crawlers are skipped); a paused page still counts views.
                "views": r.try_get::<i64, _>("views").unwrap_or(0),
                // What the shared page says, so the editor opens on the CUSTOMER's words rather
                // than empty boxes. NULL means "not set" and the renderer falls back.
                "headline": r.try_get::<Option<String>, _>("headline").unwrap_or(None),
                "subheadline": r.try_get::<Option<String>, _>("subheadline").unwrap_or(None),
                "cta_label": r.try_get::<Option<String>, _>("cta_label").unwrap_or(None),
                "thank_you": r.try_get::<Option<String>, _>("thank_you").unwrap_or(None),
                // Built from blocks (migration 205)? The console opens the block editor for these.
                "has_blocks": r.try_get::<bool, _>("has_blocks").unwrap_or(false),
                "blocks_published": r.try_get::<bool, _>("blocks_published").unwrap_or(false),
                // The page a customer shares: slug-only, no tenant in the path (see render_funnel).
                "public_path": format!("/funnel/{slug}"),
            })
        })
        .collect();
    Ok(Json(json!(funnels)))
}
pub async fn create_funnel(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let id = Uuid::new_v4();
    // The name is customer text that reaches an HTML <title> and a public URL, so it is normalised
    // (trimmed, non-empty, no control characters) BEFORE the slug is derived from it.
    // A funnel needs a NAME. This used to default a missing one to "New Funnel", so any client
    // (a scanner, a double-submit, a mistyped script) could mint a LIVE public page at
    // `/funnel/new-funnel` from an empty body — measured live 2026-10-28: `POST /api/v1/funnels {}`
    // answered 201 and wrote a real row. The console already refuses a blank name, so this only
    // closes the API hole: refuse BEFORE the write instead of inventing a customer's page.
    let raw_name = payload["name"].as_str().unwrap_or("").trim().to_string();
    if raw_name.is_empty() {
        return Err(AppError::BadRequest("A funnel needs a name".into()));
    }
    let name = crate::security::display_name::normalize_capped(&raw_name, 255, "funnel name")
        .map_err(AppError::BadRequest)?;
    // `funnels.tenant_id` REFERENCES `tenants(id)`. The reads above may take the nil-UUID fallback
    // (they return no rows), but a CREATE must not: an admin session whose workspace row is gone is
    // exempt from `global_auth`'s existence gate, so the INSERT used to answer the foreign-key
    // violation as `500 {"error":"Database error"}` and write nothing — measured live 2026-10-15
    // (`POST /api/v1/funnels` on an admin token for a deleted workspace: 500; the same request on a
    // `user` token: 403 "Workspace no longer exists"). Refuse before the write.
    let tenant_id =
        crate::handlers::tenant_handler::require_existing_workspace(&state.pool, &auth.tenant_id)
            .await?;
    // THE PAGE COPY ON A CREATE (2026-11-15). `headline` / `subheadline` / `cta_label` /
    // `thank_you` / `ask_phone` are writable through `update_funnel` and carried by the list and
    // GET routes — but this route only ever inserted `(id, tenant_id, name, slug)` and answered
    // 201, so a client that sent its page copy in the SAME create call had every field silently
    // dropped. Measured live 2026-11-15 on the origin: `POST /api/v1/funnels
    // {"name":…,"headline":"Probe headline","cta_label":"Get it"}` answered 201, the row carried
    // NULL for both, and the public page rendered the renderer's default text instead of the
    // customer's words. The four fields are validated by the SAME `field_edit` rules the update
    // path uses, so a value the column cannot hold is a 400 naming the field and never a 500, and
    // an empty string means "not set" exactly as it does on an edit.
    let mut page_copy: [Option<String>; 4] = [None, None, None, None];
    for (i, (key, max_chars, label)) in PAGE_FIELDS.iter().enumerate() {
        if let FieldEdit::Set(v) = field_edit(&payload, key, *max_chars, label)? {
            page_copy[i] = Some(v);
        }
    }
    // A NON-boolean `ask_phone` is refused rather than defaulted: answering 201 for a page that
    // silently will not ask for a phone number is the same lie the update path refuses.
    let ask_phone = match payload.get("ask_phone") {
        None => false,
        Some(raw) => raw
            .as_bool()
            .ok_or_else(|| AppError::BadRequest("ask_phone must be true or false".into()))?,
    };
    // The public page is addressed by SLUG ALONE (`/funnel/<slug>`, no tenant in the path), so the
    // slug must be (a) URL-safe and (b) unique WITHIN THIS WORKSPACE: the old transform was
    // `name.to_lowercase().replace(' ', "-")`, which put an apostrophe ("Sam's Funnel"),
    // or a SLASH ("Q3 / Q4 Promo" -> `q3-/-q4-promo`, a path that splits and does not route) into a
    // live URL. `slugify` is the app's ONE slug transform; a name of only punctuation slugifies to
    // "", so that falls back to a stable word. A collision inside the workspace gets `-2`, `-3`, …
    // and the (tenant_id, slug) unique index (migration 151) decides a race. A collision with
    // ANOTHER workspace is not a collision at all: the host decides which page a visitor gets
    // (kanban t_c50db970), so two businesses may both own `/spring-promo`.
    let base = {
        let s = slugify(&name);
        if s.is_empty() {
            "funnel".to_string()
        } else {
            s
        }
    };
    let mut slug = base.clone();
    let mut attempt = 1u32;
    loop {
        let res = sqlx::query(
            "INSERT INTO funnels (id, tenant_id, name, slug, headline, subheadline, cta_label, \
             thank_you, ask_phone) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (tenant_id, slug) DO NOTHING",
        )
        .bind(id)
        .bind(tenant_id)
        .bind(&name)
        .bind(&slug)
        .bind(&page_copy[0])
        .bind(&page_copy[1])
        .bind(&page_copy[2])
        .bind(&page_copy[3])
        .bind(ask_phone)
        .execute(&state.pool)
        .await?;
        if res.rows_affected() == 1 {
            break;
        }
        attempt += 1;
        if attempt > 50 {
            return Err(AppError::BadRequest(
                "Could not allocate a public link for that name: try a different name".into(),
            ));
        }
        slug = format!("{base}-{attempt}");
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id.to_string(),
            "name": name,
            "slug": slug,
            // The copy this create actually persisted, in the SAME shape the list and GET routes
            // ship, so a client that sends its page copy on create reads back what it wrote
            // instead of a three-field stub.
            "headline": page_copy[0],
            "subheadline": page_copy[1],
            "cta_label": page_copy[2],
            "thank_you": page_copy[3],
            "ask_phone": ask_phone,
            "is_active": true,
            // A brand-new page has no views yet; the key is shipped anyway so a client reads ONE
            // funnel shape from every route (create, list, get) instead of special-casing this one.
            "views": 0,
            "public_path": format!("/funnel/{slug}"),
            "message": "Funnel created"
        })),
    ))
}

/// `POST /api/v1/funnels/:id/duplicate` — fork one of this workspace's own funnels.
///
/// WHY THIS EXISTS (2026-11-27): a customer with a page that works has no way to build the next one
/// except retyping every field, and the page they rebuilt by hand is a different link. The fork
/// keeps the words and the settings and leaves the ORIGINAL untouched.
///
/// Three deliberate rules:
/// * **The copy starts PAUSED** (`is_active = false`). A duplicate that went live immediately would
///   publish a second page, at a link nobody chose, carrying the same offer — the customer opens
///   it, edits it, and resumes it when it is ready.
/// * **The source is the caller's row or nothing.** The read is scoped by `tenant_id`; a row that
///   belongs to another workspace answers 404 (never 403 — a 403 would confirm the row exists).
/// * **A fresh link from the same allocator the create path uses**, so the fork cannot collide with
///   the original, with another page in THIS workspace, or with a page minted at the same instant
///   (`ON CONFLICT (tenant_id, slug) DO NOTHING` plus the `-2`, `-3`, … retry; the
///   (tenant_id, slug) unique index decides a race). Another workspace's identical slug is not a
///   collision: the host decides which page a visitor gets (t_c50db970).
pub async fn duplicate_funnel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(source_id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<Value>)> {
    // A create must name a workspace that still exists (see `create_funnel`): an admin token for a
    // deleted workspace would otherwise reach the INSERT and answer a foreign-key 500.
    let tenant_id =
        crate::handlers::tenant_handler::require_existing_workspace(&state.pool, &auth.tenant_id)
            .await?;
    #[derive(sqlx::FromRow)]
    struct Source {
        name: String,
        headline: Option<String>,
        subheadline: Option<String>,
        cta_label: Option<String>,
        thank_you: Option<String>,
        ask_phone: bool,
    }
    let source: Option<Source> = sqlx::query_as(
        "SELECT name, headline, subheadline, cta_label, thank_you, ask_phone \
         FROM funnels WHERE id = $1 AND tenant_id = $2",
    )
    .bind(source_id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(source) = source else {
        return Err(AppError::NotFound("funnel".to_string()));
    };
    // "Copy of <name>", through the same normaliser (and the same 255 cap) the create path applies,
    // so the fork cannot be refused AFTER the source row was read.
    let proposed = format!("Copy of {}", source.name.trim());
    let name = crate::security::display_name::normalize_capped(&proposed, 255, "funnel name")
        .map_err(AppError::BadRequest)?;
    let id = Uuid::new_v4();
    let base = {
        let s = slugify(&name);
        if s.is_empty() {
            "funnel-copy".to_string()
        } else {
            s
        }
    };
    let mut slug = base.clone();
    let mut attempt = 1u32;
    loop {
        let res = sqlx::query(
            "INSERT INTO funnels (id, tenant_id, name, slug, headline, subheadline, cta_label, \
             thank_you, ask_phone, is_active, views) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, false, 0) \
             ON CONFLICT (tenant_id, slug) DO NOTHING",
        )
        .bind(id)
        .bind(tenant_id)
        .bind(&name)
        .bind(&slug)
        .bind(&source.headline)
        .bind(&source.subheadline)
        .bind(&source.cta_label)
        .bind(&source.thank_you)
        .bind(source.ask_phone)
        .execute(&state.pool)
        .await?;
        if res.rows_affected() == 1 {
            break;
        }
        attempt += 1;
        if attempt > 50 {
            return Err(AppError::BadRequest(
                "Could not allocate a public link for the copy: try again".into(),
            ));
        }
        slug = format!("{base}-{attempt}");
    }
    // The blocks come along as an unpublished draft (migration 205).
    sqlx::query(
        "INSERT INTO landing_pages (funnel_id, tenant_id, draft, had_simple_page) \
         SELECT $1, tenant_id, draft, had_simple_page FROM landing_pages \
          WHERE funnel_id = $2 AND tenant_id = $3",
    )
    .bind(id)
    .bind(source_id)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id.to_string(),
            "name": name,
            "slug": slug,
            "public_path": format!("/funnel/{slug}"),
            "is_active": false,
            "message": "Funnel duplicated — the copy is paused until you open it.",
        })),
    ))
}

/// ONE funnel, in the SAME shape `list_funnels` ships.
///
/// This used to select `id, name, slug, created_at` and answer a three-field stub — while
/// `update_funnel` (migration 111) writes `headline`, `subheadline`, `cta_label` and `thank_you`
/// and the shared page renders all four. A client that read the funnel back through THIS route
/// therefore saw a funnel with no page copy, and a GET -> edit -> PUT round trip erased what the
/// customer had written: the fields were accepted, stored, served publicly, and invisible here.
/// The list route already carries them (the console's editor prefills from the row it holds); this
/// makes the single-row route agree with it, so there is one funnel shape on the wire, not two.
pub async fn get_funnel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth);
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT id, name, COALESCE(slug,'') AS slug, created_at, headline, subheadline, cta_label, \
                thank_you, is_active, ask_phone, (password_hash IS NOT NULL) AS password_protected, \
                consent_required, age_gate_type, age_gate_message, consent_decline_redirect, views \
         FROM funnels WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Funnel not found".into()))?;
    let slug: String = row.try_get("slug").unwrap_or_default();
    let name: String = row.try_get("name").unwrap_or_default();
    let id: Uuid = row.try_get("id").unwrap_or_default();
    Ok(Json(json!({
        "id": id.to_string(),
        "name": name,
        "slug": slug,
        "created_at": row.try_get::<chrono::NaiveDateTime, _>("created_at").ok(),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
        // What the shared page says. NULL means "not set" and the renderer falls back — the same
        // meaning it has in the list, which the editor prefills from.
        "headline": row.try_get::<Option<String>, _>("headline").unwrap_or(None),
        "subheadline": row.try_get::<Option<String>, _>("subheadline").unwrap_or(None),
        "cta_label": row.try_get::<Option<String>, _>("cta_label").unwrap_or(None),
        "thank_you": row.try_get::<Option<String>, _>("thank_you").unwrap_or(None),
        "ask_phone": row.try_get::<bool, _>("ask_phone").unwrap_or(false),
        // The gates, in the same shape the list ships. `password_protected` is a BOOLEAN: the hash
        // is never projected to any door (kanban t_78c342b5).
        "password_protected": row.try_get::<bool, _>("password_protected").unwrap_or(false),
        "consent_required": row.try_get::<bool, _>("consent_required").unwrap_or(false),
        "age_gate_type": row.try_get::<Option<String>, _>("age_gate_type").unwrap_or(None),
        "age_gate_message": row.try_get::<Option<String>, _>("age_gate_message").unwrap_or(None),
        "consent_decline_redirect": row.try_get::<Option<String>, _>("consent_decline_redirect").unwrap_or(None),
        // Views, the same number `list_funnels` ships — one funnel shape on the wire.
        "views": row.try_get::<i64, _>("views").unwrap_or(0),
        // The page a customer shares: slug-only, no tenant in the path (see render_funnel).
        "public_path": format!("/funnel/{slug}"),
    })))
}
pub async fn update_funnel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth);
    // A body that carries no writable field can never write, so it is refused BEFORE the lookup:
    // the answer is then identical for a real id and a random uuid, and this route cannot become an
    // existence oracle (kanban t_c2259356).
    if payload.get("name").is_none()
        && !PAGE_FIELDS
            .iter()
            .any(|(k, _, _)| payload.get(*k).is_some())
        && payload.get("is_active").is_none()
        && payload.get("ask_phone").is_none()
        && payload.get("reward_campaign_slug").is_none()
        && payload.get("reward_campaign_name").is_none()
        && !GATE_FIELDS.iter().any(|k| payload.get(*k).is_some())
    {
        return Err(AppError::BadRequest(
            "No writable field: send 'name', 'headline', 'subheadline', 'cta_label', 'thank_you', \
             'is_active', 'ask_phone', or one of 'password', 'consent_required', 'age_gate_type', \
             'age_gate_message', 'consent_decline_redirect'"
                .into(),
        ));
    }

    use sqlx::Row;
    let existing = sqlx::query(
        "SELECT name, headline, subheadline, cta_label, thank_you, is_active, ask_phone, \
                password_hash, consent_required, age_gate_type, age_gate_message, consent_decline_redirect \
         FROM funnels WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(r) = existing else {
        return Err(AppError::NotFound("Funnel not found".into()));
    };
    let mut name: String = r.try_get("name").unwrap_or_default();
    let mut headline: Option<String> = r.try_get("headline").unwrap_or(None);
    let mut subheadline: Option<String> = r.try_get("subheadline").unwrap_or(None);
    let mut cta_label: Option<String> = r.try_get("cta_label").unwrap_or(None);
    let mut thank_you: Option<String> = r.try_get("thank_you").unwrap_or(None);
    let mut is_active: bool = r.try_get("is_active").unwrap_or(true);
    let mut ask_phone: bool = r.try_get("ask_phone").unwrap_or(false);
    let mut password_hash: Option<String> = r.try_get("password_hash").unwrap_or(None);
    let mut consent_required: bool = r.try_get("consent_required").unwrap_or(false);
    let mut age_gate_type: Option<String> = r.try_get("age_gate_type").unwrap_or(None);
    let mut age_gate_message: Option<String> = r.try_get("age_gate_message").unwrap_or(None);
    let mut consent_decline_redirect: Option<String> =
        r.try_get("consent_decline_redirect").unwrap_or(None);

    // The NAME is the row's label and the page's <title>. The SLUG is the funnel's public address
    // and a customer may have shared (or printed) it, so a rename deliberately does NOT move the
    // link.
    if let Some(raw) = payload.get("name") {
        let Some(text) = raw.as_str() else {
            return Err(AppError::BadRequest("funnel name must be a string".into()));
        };
        name = crate::security::display_name::normalize_capped(text, 255, "funnel name")
            .map_err(AppError::BadRequest)?;
    }

    // The pause switch. A boolean is required — anything else would silently leave the row on its
    // previous state while the console reported success.
    if let Some(raw) = payload.get("is_active") {
        let Some(flag) = raw.as_bool() else {
            return Err(AppError::BadRequest(
                "is_active must be true or false".into(),
            ));
        };
        is_active = flag;
    }

    // The phone switch (migration 117). Same rule as the pause switch: a NON-boolean is refused,
    // because silently keeping the old value while answering "updated" is a lie the customer would
    // only discover on their public page.
    if let Some(raw) = payload.get("ask_phone") {
        let Some(flag) = raw.as_bool() else {
            return Err(AppError::BadRequest(
                "ask_phone must be true or false".into(),
            ));
        };
        ask_phone = flag;
    }

    for (key, max_chars, label) in PAGE_FIELDS {
        let edit = field_edit(&payload, key, max_chars, label)?;
        let slot = match key {
            "headline" => &mut headline,
            "subheadline" => &mut subheadline,
            "cta_label" => &mut cta_label,
            _ => &mut thank_you,
        };
        match edit {
            FieldEdit::Absent => {}
            FieldEdit::Clear => *slot = None,
            FieldEdit::Set(v) => *slot = Some(v),
        }
    }

    // ── The three protections (migration 175, kanban t_78c342b5) ──────────────────────────────
    // Same feature flag, same 8-character rule and the same argon2 PHC scheme as the card's
    // password setter, so one plan entitlement sells both page types.
    if GATE_FIELDS.iter().any(|k| payload.get(*k).is_some()) {
        crate::features::enforce_feature_flag(&state, tenant_id, "has_card_gating", "Page gating")
            .await?;
    }
    if let Some(raw) = payload.get("password") {
        let Some(pw) = raw.as_str() else {
            return Err(AppError::BadRequest("password must be a string".into()));
        };
        let pw = pw.trim();
        if pw.is_empty() {
            // Clearing the password re-opens the page; the cookie is bound to the hash, so every
            // outstanding unlock cookie becomes meaningless the moment the hash changes.
            password_hash = None;
        } else {
            if pw.chars().count() < 8 {
                return Err(AppError::BadRequest(
                    "Password must be at least 8 characters".into(),
                ));
            }
            use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
            let salt = SaltString::generate(&mut OsRng);
            let hash = argon2::Argon2::default()
                .hash_password(pw.as_bytes(), &salt)
                .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?;
            password_hash = Some(hash.to_string());
        }
    }
    if let Some(raw) = payload.get("consent_required") {
        let Some(flag) = raw.as_bool() else {
            return Err(AppError::BadRequest(
                "consent_required must be true or false".into(),
            ));
        };
        consent_required = flag;
    }
    if let Some(raw) = payload.get("age_gate_type") {
        let Some(v) = raw.as_str() else {
            return Err(AppError::BadRequest(
                "age_gate_type must be a string".into(),
            ));
        };
        age_gate_type = super::kinetic_handler::normalize_age_gate_type(v)
            .map_err(|e| AppError::BadRequest(e.to_string()))?;
    }
    if let Some(raw) = payload.get("age_gate_message") {
        let Some(v) = raw.as_str() else {
            return Err(AppError::BadRequest(
                "age_gate_message must be a string".into(),
            ));
        };
        let v = v.trim();
        if v.chars().count() > 500 {
            return Err(AppError::BadRequest(
                "age_gate_message must be 500 characters or fewer".into(),
            ));
        }
        age_gate_message = if v.is_empty() {
            None
        } else {
            Some(v.to_string())
        };
    }
    if let Some(raw) = payload.get("consent_decline_redirect") {
        let Some(v) = raw.as_str() else {
            return Err(AppError::BadRequest(
                "consent_decline_redirect must be a string".into(),
            ));
        };
        let v = v.trim();
        // Only an absolute http(s) address is stored, so a javascript:/data: value can never be
        // honoured by the interstitial (which re-validates at render time as well).
        if v.is_empty() {
            consent_decline_redirect = None;
        } else if !(v.starts_with("http://") || v.starts_with("https://")) {
            return Err(AppError::BadRequest(
                "consent_decline_redirect must be an http:// or https:// URL".into(),
            ));
        } else {
            consent_decline_redirect = Some(v.to_string());
        }
    }

    let reward_campaign_slug = payload
        .get("reward_campaign_slug")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string());
    let reward_campaign_name = payload
        .get("reward_campaign_name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string());

    sqlx::query(
        "UPDATE funnels SET name=$1, headline=$2, subheadline=$3, cta_label=$4, thank_you=$5, \
         is_active=$6, ask_phone=$7, password_hash=$8, consent_required=$9, age_gate_type=$10, \
         age_gate_message=$11, consent_decline_redirect=$12, \
         reward_campaign_slug=CASE WHEN $13::text IS NULL THEN reward_campaign_slug ELSE NULLIF($13::text,'') END, \
         reward_campaign_name=CASE WHEN $14::text IS NULL THEN reward_campaign_name ELSE NULLIF($14::text,'') END \
         WHERE id=$15 AND tenant_id=$16",
    )
    .bind(&name)
    .bind(&headline)
    .bind(&subheadline)
    .bind(&cta_label)
    .bind(&thank_you)
    .bind(is_active)
    .bind(ask_phone)
    .bind(password_hash.as_deref())
    .bind(consent_required)
    .bind(age_gate_type.as_deref())
    .bind(age_gate_message.as_deref())
    .bind(consent_decline_redirect.as_deref())
    .bind(reward_campaign_slug.as_deref())
    .bind(reward_campaign_name.as_deref())
    .bind(id)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({
        "message": "Funnel updated",
        "name": name,
        "headline": headline,
        "subheadline": subheadline,
        "cta_label": cta_label,
        "thank_you": thank_you,
        "is_active": is_active,
        "ask_phone": ask_phone,
        // Boolean only — the hash is written, never read back out of this door.
        "password_protected": password_hash.is_some(),
        "consent_required": consent_required,
        "age_gate_type": age_gate_type,
        "age_gate_message": age_gate_message,
        "consent_decline_redirect": consent_decline_redirect,
    })))
}
pub async fn delete_funnel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth);
    let result = sqlx::query("DELETE FROM funnels WHERE id = $1 AND tenant_id = $2")
        .bind(id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Funnel not found".into()));
    }
    Ok(Json(json!({"message": "Funnel deleted"})))
}
/// Is this request a PERSON opening the page, or a machine fetching it?
///
/// The view counter feeds a conversion rate (`leads / views`, shown on the Funnels screen), so a
/// counter inflated by crawlers and share-preview fetchers would make every page look worse than
/// it is. Link previews are the loudest case: every pasted funnel link is fetched by WhatsApp,
/// Slack, Facebook, Telegram and Discord to build the card, and none of those is a visitor.
///
/// Deliberately a DENY-list on the User-Agent, not an allow-list: a browser this list has never
/// heard of must still count (a new phone is a visitor), while a missing User-Agent does not —
/// every real browser sends one, and scripted fetches often do not.
pub(crate) fn looks_like_link_preview(headers: &HeaderMap) -> bool {
    let ua = headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if ua.trim().is_empty() {
        return true;
    }
    let lower = ua.to_ascii_lowercase();
    [
        "bot",
        "crawl",
        "spider",
        "preview",
        "facebookexternalhit",
        "slack",
        "whatsapp",
        "telegram",
        "discord",
        "curl",
        "wget",
        "python-requests",
        "go-http-client",
        "libwww",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// One mini page as the public renderer needs it: the page content, its owner, and the three
/// protections (kanban t_78c342b5). Named fields, not a 14-element tuple, so adding a column can
/// never shift a cell of a rendered page.
struct FunnelRow {
    id: Uuid,
    tenant_id: Uuid,
    name: String,
    headline: Option<String>,
    subheadline: Option<String>,
    cta_label: Option<String>,
    thank_you: Option<String>,
    is_active: bool,
    ask_phone: bool,
    password_hash: Option<String>,
    consent_required: bool,
    age_gate_type: Option<String>,
    age_gate_message: Option<String>,
    consent_decline_redirect: Option<String>,
}

impl FunnelRow {
    /// The gate columns in the shape the SHARED decision path understands (the same `GateConfig`
    /// kinetic cards feed it), so consent and age behave identically on both page types.
    fn gate_config(&self) -> super::kinetic_handler::GateConfig {
        super::kinetic_handler::GateConfig {
            tenant_id: self.tenant_id,
            consent_required: self.consent_required,
            age_gate_type: self.age_gate_type.clone(),
            age_gate_message: self.age_gate_message.clone(),
            consent_decline_redirect: self.consent_decline_redirect.clone(),
        }
    }
}

pub async fn render_funnel(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> axum::response::Response {
    // Load SEO settings for injection
    let seo_rows: Vec<(String, Value)> = sqlx::query_as::<_, (String, String)>(
        // site_settings.value is NULLABLE with no DEFAULT and this tuple's element is a plain
        // String, so a single NULL row broke the whole render (silently: unwrap_or_default).
        // kanban t_98f5292f.
        "SELECT COALESCE(key, ''), COALESCE(value::text, '') FROM site_settings WHERE key LIKE 'seo_%'",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("render_funnel seo settings query failed: {:?}", e))
    .unwrap_or_default()
    .into_iter()
    .map(|(k, raw)| {
        (
            k,
            crate::handlers::site_settings_handler::value_from_text(&raw),
        )
    })
    .collect();
    // og:type / twitter:card here; the DESCRIPTION and the share-card title are pushed once
    // the funnel row is known (see below), so a shared link previews the customer's own words.
    let mut seo_meta = String::from("<meta property=\"og:type\" content=\"website\">\n<meta property=\"twitter:card\" content=\"summary_large_image\">\n");
    let mut seo_scripts = String::new();
    for (k, v) in &seo_rows {
        let short = k.strip_prefix("seo_").unwrap_or(k);
        match short {
            "google_analytics" => {
                if let Some(s) = v.as_str() {
                    seo_scripts.push_str(&format!("<script async src=\"https://www.googletagmanager.com/gtag/js?id={}\"></script><script>window.dataLayer=window.dataLayer||[];function gtag(){{dataLayer.push(arguments);}}gtag('js',new Date());gtag('config','{}');</script>\n", s, s));
                }
            }
            "facebook_pixel" => {
                if let Some(s) = v.as_str() {
                    seo_scripts.push_str(&format!("<script>!function(f,b,e,v,n,t,s){{if(f.fbq)return;n=f.fbq=function(){{n.callMethod?n.callMethod.apply(n,arguments):n.queue.push(arguments)}};if(!f._fbq)f._fbq=n;n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}}(window,document,'script','https://connect.facebook.net/en_US/fbevents.js');fbq('init','{}');fbq('track','PageView');</script><noscript><img height=\"1\" width=\"1\" src=\"https://www.facebook.com/tr?id={}&ev=PageView&noscript=1\"/></noscript>\n", s, s));
                }
            }
            _ => {}
        }
    }
    // CANONICAL = THE PAGE'S OWN ADDRESS (David, 2026-12-28: "FunnelSwift's marketing page shows
    // up whenever someone's ... biolink is displayed"). This used to hard-code
    // `funnelswift.net/funnel/<slug>` for every workspace, so Google was told that a customer's
    // funnel on `swiftsoftware.funnelswift.net` (or their own domain) was a duplicate of the
    // product's marketing host. The host the visitor actually used names the page; only the
    // funnelswift.net/app shell — where a slug resolves account-wide — keeps the marketing host.
    let canonical_host = {
        let h = host.split(':').next().unwrap_or(&host).to_lowercase();
        if h == "funnelswift.net" || h == "www.funnelswift.net" || h == "app.funnelswift.net" {
            "funnelswift.net".to_string()
        } else {
            h
        }
    };
    seo_meta.push_str(&format!(
        "<link rel=\"canonical\" href=\"https://{}/funnel/{}\">\n",
        html_escape(&canonical_host),
        html_escape(&slug)
    ));
    seo_meta.push_str("<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">\n<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>\n");

    // Try to get the funnel row. The row decides the STATUS (kanban t_80649ea9): no row at all
    // is a missing resource -> 404, a failed lookup is a server error -> 500, a real row -> 200.
    // 410 is deliberately not used: a funnel slug can be created again, so "gone for good" would
    // be a lie.
    // CLAIMED HOST => THAT WORKSPACE'S FUNNEL ONLY (2026-12-11). This lookup used to fall back to the
    // account-wide row when the claiming workspace held no such slug, so on tenant A's own domain a
    // guessed slug could render tenant B's page and, on submit, write the visitor's details onto B's
    // funnel. `$2` is now a filter, not just a sort key: a scoped host answers 404 for a slug it does
    // not own. The account-wide fallback survives only where there is no scope at all (product
    // domain), which is the one place it was meant to keep a printed link alive.
    let scope = super::kinetic_handler::request_scope(&state, &host, &headers).await;
    use sqlx::Row;
    let looked_up = sqlx::query(
        "SELECT name, headline, subheadline, cta_label, thank_you, is_active, ask_phone, tenant_id, id, \
                password_hash, consent_required, age_gate_type, age_gate_message, consent_decline_redirect \
         FROM funnels WHERE slug = $1 AND ($2::uuid IS NULL OR tenant_id = $2) \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await
    .map(|opt| {
        opt.map(|r| FunnelRow {
            name: r.try_get("name").unwrap_or_default(),
            headline: r.try_get("headline").unwrap_or(None),
            subheadline: r.try_get("subheadline").unwrap_or(None),
            cta_label: r.try_get("cta_label").unwrap_or(None),
            thank_you: r.try_get("thank_you").unwrap_or(None),
            is_active: r.try_get("is_active").unwrap_or(true),
            ask_phone: r.try_get("ask_phone").unwrap_or(false),
            tenant_id: r.try_get("tenant_id").unwrap_or_default(),
            id: r.try_get("id").unwrap_or_default(),
            password_hash: r.try_get("password_hash").unwrap_or(None),
            consent_required: r.try_get("consent_required").unwrap_or(false),
            age_gate_type: r.try_get("age_gate_type").unwrap_or(None),
            age_gate_message: r.try_get("age_gate_message").unwrap_or(None),
            consent_decline_redirect: r.try_get("consent_decline_redirect").unwrap_or(None),
        })
    })
    .map_err(|e| tracing::error!("render_funnel lookup failed for slug '{}': {:?}", slug, e));

    let (status, row) = match looked_up {
        Ok(Some(r)) => (StatusCode::OK, Some(r)),
        Ok(None) => (StatusCode::NOT_FOUND, None),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, None),
    };

    // A FUNNEL CAN BE A LANDING PAGE (migration 205). Its blocks replace the simple page below, after
    // the same gates and the same view counter. A page built from a template and never published is
    // not public yet, so its link answers 404.
    let landing = match row.as_ref() {
        Some(r) => crate::landing::pages::public_page(&state, r.id).await,
        None => crate::landing::pages::Public::Simple,
    };
    if matches!(landing, crate::landing::pages::Public::NotPublished) {
        return (
            StatusCode::NOT_FOUND,
            axum::response::Html(crate::landing::render::message(
                "This page isn't public yet",
                "Please check back soon.",
            )),
        )
            .into_response();
    }

    // SAY SO WHEN A BRANDED DOMAIN IS ANSWERING ANOTHER WORKSPACE'S PAGE (t_c50db970). The
    // fallback keeps older links alive; it must never be silent, or the cross-workspace render is
    // rediscovered as a fresh defect — which is exactly how THIS card was found.
    if let (Some(scope), Some(r)) = (scope, row.as_ref()) {
        if r.tenant_id != scope {
            tracing::warn!(
                "funnel scope fallback: host '{}' asked for '/funnel/{}' but its workspace {} \
                 holds no such funnel; serving the account-wide funnel owned by workspace {}",
                host,
                slug,
                scope,
                r.tenant_id
            );
        }
    }

    // ── The three protections (migration 175, kanban t_78c342b5) ──────────────────────────────
    // The SAME renderers and the SAME refusal shapes as a kinetic card, so a visitor cannot tell
    // which page type they are on. Order matches the card renderer: password, then consent, then
    // age. A page with no gate set renders byte-identically to before this change.
    //
    // A GATE REACHED HERE IS A MODELED ANSWER, NOT A FAULT: the interstitial is a 200 with the
    // shared screen; a wrong password is the card gate's 401 JSON shape from `/funnel/:slug/unlock`
    // and an under-age answer is a recorded decline with a plain sentence — never a generic error.
    if status == StatusCode::OK {
        if let Some(r) = row.as_ref() {
            let gate_title = if r.name.trim().is_empty() {
                "Protected page".to_string()
            } else {
                html_escape(&r.name)
            };
            if let Some(phc) = r.password_hash.as_deref().filter(|h| !h.trim().is_empty()) {
                let cookie_name = format!("kc_gate_{}", r.id.simple());
                let expected =
                    super::kinetic_handler::card_unlock_token(&state.jwt_secret, &r.id, phc);
                let presented = headers
                    .get(axum::http::header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|raw| super::kinetic_handler::cookie_lookup(raw, &cookie_name));
                if presented.as_deref() != Some(expected.as_str()) {
                    return axum::response::Html(super::kinetic_handler::render_password_gate(
                        &gate_title,
                    ))
                    .into_response();
                }
            }
            let cfg = r.gate_config();
            let decline = cfg.consent_decline_redirect.clone().unwrap_or_default();
            let decline_target = super::kinetic_handler::safe_redirect_target(&decline);
            let action = format!("/api/v1/funnels/{}/gate", r.id);
            if cfg.consent_required {
                let cookie_name = format!("kc_consent_{}", r.id.simple());
                let expected = super::kinetic_handler::card_unlock_token(
                    &state.jwt_secret,
                    &r.id,
                    &super::kinetic_handler::consent_gate_signature(&decline),
                );
                let presented = headers
                    .get(axum::http::header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|raw| super::kinetic_handler::cookie_lookup(raw, &cookie_name));
                if presented.as_deref() != Some(expected.as_str()) {
                    let msg = super::kinetic_handler::gate_wording(&cfg, "consent");
                    return axum::response::Html(super::kinetic_handler::render_gate_interstitial(
                        &gate_title,
                        "consent",
                        &msg,
                        &action,
                        decline_target,
                        "No problem — this page will not be shown.",
                    ))
                    .into_response();
                }
            }
            if let Some(age_type) = cfg
                .age_gate_type
                .as_deref()
                .map(str::trim)
                .filter(|t| super::kinetic_handler::is_age_gate_type(t))
            {
                let cookie_name = format!("kc_age_{}", r.id.simple());
                let expected = super::kinetic_handler::card_unlock_token(
                    &state.jwt_secret,
                    &r.id,
                    &super::kinetic_handler::age_gate_signature(age_type),
                );
                let presented = headers
                    .get(axum::http::header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|raw| super::kinetic_handler::cookie_lookup(raw, &cookie_name));
                if presented.as_deref() != Some(expected.as_str()) {
                    let msg = super::kinetic_handler::gate_wording(&cfg, "age");
                    return axum::response::Html(super::kinetic_handler::render_gate_interstitial(
                        &gate_title,
                        "age",
                        &msg,
                        &action,
                        decline_target,
                        &msg,
                    ))
                    .into_response();
                }
            }
        }
    }

    // A PROTECTED MINI PAGE IS NEVER INDEXABLE (David, 2026-12-11). The gate screens already say
    // noindex; the REAL page must carry it too, and `seo_handler` drops every gated row from the
    // sitemap, so a protected link can never be discovered by a crawler.
    let gated = row
        .as_ref()
        .map(|r| {
            r.password_hash
                .as_deref()
                .is_some_and(|h| !h.trim().is_empty())
                || r.consent_required
                || r.age_gate_type
                    .as_deref()
                    .is_some_and(super::kinetic_handler::is_age_gate_type)
        })
        .unwrap_or(false);
    if gated {
        seo_meta.push_str("<meta name=\"robots\" content=\"noindex,nofollow\">\n");
    }

    // ONE VIEW, COUNTED HERE (2026-11-24). The Funnels screen showed how many leads a page captured
    // but not how many people opened it, so "which funnel is working" had no denominator. This is
    // the denominator: a real page view of an EXISTING page (a 404 for a mistyped link is not a
    // view of anything), skipping machines that fetch the link to build a share card.
    //
    // Best-effort by design: a page must never fail to render because its counter could not be
    // written, so the error is logged and the render continues. The counter is a single UPDATE on
    // the row this request already read, BY ID (t_c50db970): keyed by slug it would also count
    // hits on a page whose slug another workspace owns, inflating a stranger's number.
    if status == StatusCode::OK && !looks_like_link_preview(&headers) {
        if let Some(funnel_id) = row.as_ref().map(|r| r.id) {
            if let Err(e) = sqlx::query("UPDATE funnels SET views = views + 1 WHERE id = $1")
                .bind(funnel_id)
                .execute(&state.pool)
                .await
            {
                tracing::warn!(slug = %slug, "funnel view counter could not be written: {:?}", e);
            }
        }
    }

    // PAUSED (migration 116): the page and its link stay exactly where they are, but the form is
    // replaced with a closed notice and `submit_funnel_lead` refuses — so a visitor holding a
    // cached copy of the open page still cannot leave a lead.
    let paused = row.as_ref().map(|r| !r.is_active).unwrap_or(false);
    if let (Some(r), crate::landing::pages::Public::Page(doc)) = (row.as_ref(), &landing) {
        let html = crate::landing::pages::serve(
            &state,
            doc,
            &crate::landing::pages::Served {
                tenant_id: r.tenant_id,
                slug: &slug,
                paused,
                gated,
                head: &seo_scripts,
            },
        )
        .await;
        return axum::response::Html(html).into_response();
    }
    // Does this funnel's page ask for a phone number (migration 117)? Read before the row is
    // destructured below, so the page's shape is decided by the row and nothing else.
    let ask_phone = row.as_ref().map(|r| r.ask_phone).unwrap_or(false);
    // THE CUSTOMER'S OWN IDENTITY ON THE PAGE THEY SHARE (cron 2026-11-19). A funnel link is the
    // customer's landing page, and until now it always rendered in the app's indigo whatever the
    // workspace had set: the Settings screen's brand name, brand colour and logo were spent on the
    // transactional EMAILS only. Same document (`branding::load`) the mail header reads, so there is
    // one source of truth. Nothing configured means nothing changes: `load` answers None for a
    // workspace with no brand name and no logo bytes, and the page then renders exactly as before.
    let branding = match row.as_ref().map(|r| r.tenant_id) {
        Some(tid) => crate::branding::load(&state.pool, tid).await,
        None => None,
    };
    let accent = branding
        .as_ref()
        .map(|b| b.effective_color().to_string())
        .unwrap_or_else(|| "#6366f1".to_string());
    let brand_block = match branding.as_ref() {
        Some(b) => {
            let brand_name = html_escape(&b.brand_name);
            match b.resolve_logo_url(crate::email::APP_URL) {
                Some(url) => format!(
                    "<div style=\"margin:0 0 18px\"><img src=\"{}\" alt=\"{}\" style=\"max-height:56px;max-width:240px;display:inline-block\"></div>",
                    html_escape(&url),
                    brand_name
                ),
                None if !brand_name.is_empty() => format!(
                    "<div style=\"font-weight:700;font-size:18px;margin:0 0 12px\">{}</div>",
                    brand_name
                ),
                None => String::new(),
            }
        }
        None => String::new(),
    };

    // THE CUSTOMER'S NAME IN THE TAB AND IN THE SHARE CARD (cron 2026-11-23). A funnel link is the
    // customer's page, but its <title> and its share card still advertised FunnelSwift: a branded
    // workspace's visitor saw "— FunnelSwift" in the browser tab and, on Facebook/Slack/WhatsApp, the
    // app's own card instead of the business's logo. Both now follow the SAME branding document the
    // page header above already reads (`branding::load`), so there is still one source of truth. A
    // workspace with nothing configured renders byte-for-byte as before — the repo's standing
    // invariant for every branding surface.
    let page_owner = branding
        .as_ref()
        .map(|b| b.brand_name.trim().to_string())
        .filter(|s| !s.is_empty());
    let page_owner_html = page_owner
        .clone()
        .map(|n| html_escape(&n))
        .unwrap_or_else(|| "FunnelSwift".to_string());
    // The share image a scraper fetches: ONLY the workspace's own logo. The product's marketing
    // artwork used to be the fallback on every page (David, 2026-12-28: "FunnelSwift's marketing
    // page shows up whenever someone's ... biolink is displayed") — a customer's funnel must not
    // preview as an advert for FunnelSwift, so when the workspace has no logo the page simply
    // ships no og:image.
    let share_image: Option<String> = branding
        .as_ref()
        .and_then(|b| b.resolve_logo_url(crate::email::APP_URL))
        .map(|u| html_escape(&u));
    // Only a branded page names a site: an unbranded page keeps sending exactly the meta it sent
    // before this change.
    let site_name_meta = match &page_owner {
        Some(n) => format!(
            "<meta property=\"og:site_name\" content=\"{}\">\n",
            html_escape(n)
        ),
        None => String::new(),
    };

    // The CUSTOMER's words where they set them, a sensible default where they did not: every row
    // that existed before migration 111 keeps rendering, and it now renders a page that can take a
    // lead instead of "under construction". The RAW values are kept for the inline script (a JS
    // string must not carry HTML entities) and escaped only on the way into the markup.
    let (raw_name, raw_headline, raw_subheadline, raw_cta, raw_thanks) = match row {
        Some(r) => {
            let (name, h, sl, c, t) = (r.name, r.headline, r.subheadline, r.cta_label, r.thank_you);
            let headline = h
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| name.clone());
            let subheadline = sl
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "Leave your details and we'll be in touch.".to_string());
            let cta_label = c
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "Get started".to_string());
            let thank_you = t
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "Thanks — you're on the list. We'll be in touch.".to_string());
            (name, headline, subheadline, cta_label, thank_you)
        }
        None => (
            slug.clone(),
            "This page is not available.".to_string(),
            "The link may have been mistyped, or the page was removed.".to_string(),
            "Get started".to_string(),
            "Thanks — you're on the list. We'll be in touch.".to_string(),
        ),
    };
    let (funnel_name, headline, subheadline, cta_label) = (
        html_escape(&raw_name),
        html_escape(&raw_headline),
        html_escape(&raw_subheadline),
        html_escape(&raw_cta),
    );

    // SHARE CARD (card t_cron1020): the funnel's own words, not a generic app blurb. A funnel link
    // is made to be pasted into WhatsApp / Facebook / LinkedIn, and every one of those reads
    // og:title + og:description. Titles are capped at 120 and descriptions at 300 chars because
    // that is what the previews show; the values are escaped on the way into the ATTRIBUTES.
    if status == StatusCode::OK {
        let og_title: String = raw_headline.chars().take(120).collect();
        let og_desc: String = raw_subheadline.chars().take(300).collect();
        // SHARE CARD (cron 2026-11-05; de-marketed 2026-12-28). og:title/description are the
        // funnel's own words. The og:image tags are emitted ONLY when the workspace has its own
        // logo: the old fallback bound this app's marketing artwork, so every pasted customer
        // link previewed as an advert for FunnelSwift (David, 2026-12-28). No logo -> no image.
        let og_image_meta = match share_image.as_deref() {
            Some(img) => format!(
                "<meta property=\"og:image\" content=\"{img}\">\n\
                 <meta property=\"og:image:width\" content=\"1200\">\n\
                 <meta property=\"og:image:height\" content=\"630\">\n\
                 <meta name=\"twitter:image\" content=\"{img}\">\n"
            ),
            None => String::new(),
        };
        seo_meta.push_str(&format!(
            "<meta name=\"description\" content=\"{desc}\">\n\
             {site_name}\
             <meta property=\"og:title\" content=\"{title}\">\n\
             <meta property=\"og:description\" content=\"{desc}\">\n\
             {og_image_meta}\
             <meta property=\"og:url\" content=\"https://{host}/funnel/{slug}\">\n\
             <meta name=\"twitter:title\" content=\"{title}\">\n\
             <meta name=\"twitter:description\" content=\"{desc}\">\n",
            desc = html_escape(&og_desc),
            title = html_escape(&og_title),
            slug = html_escape(&slug),
            site_name = site_name_meta,
            host = html_escape(&canonical_host),
            og_image_meta = og_image_meta,
        ));
    }

    // WHAT A VISITOR GETS. An OPEN funnel gets the form, exactly as before. A PAUSED one gets the
    // same page (its headline and subheadline are the customer's words) with one plain sentence in
    // place of the form — so a shared link never dies, never 404s, and never pretends to accept a
    // submission it will refuse. The page script below already bails out when the form is absent.
    // The phone field is OPTIONAL PER FUNNEL: a page whose owner never asked for a number renders
    // byte-for-byte as it did before migration 117 (the block is an empty string).
    let phone_field = if ask_phone {
        "<label for=\"fn-phone-input\">Phone number</label>\n\
<input id=\"fn-phone-input\" name=\"phone\" type=\"tel\" inputmode=\"tel\" autocomplete=\"tel\" maxlength=\"50\" placeholder=\"+1 305 555 0100\">\n"
    } else {
        ""
    };
    // WHICH PRODUCT? (David, 2026-12-04). A capture page can let the prospect choose the software,
    // and the choice becomes the CoreSwift tag that starts that product's onboarding campaign.
    //
    // Two ways a page says what it sells, neither of which needs a customer-facing setting:
    //   * `/funnel/<slug>?pick=1`        -> show a picker of the five products;
    //   * `/funnel/<slug>?product=CoreSwift` -> no picker, a hidden field: the funnel's OWN product.
    // A plain link carries neither, so an existing page is byte-for-byte unchanged and an untagged
    // lead is never enrolled anywhere.
    let link_product = params.get("product").and_then(|raw| canonical_product(raw));
    let show_product_picker = params
        .get("pick")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let product_field = if paused {
        String::new()
    } else if show_product_picker {
        let mut options = String::new();
        for (name, label) in PRODUCT_CHOICES {
            options.push_str(&format!(
                "<option value=\"{}\"{}>{}</option>",
                html_escape(name),
                if link_product == Some(name) {
                    " selected"
                } else {
                    ""
                },
                html_escape(label)
            ));
        }
        format!(
            "<label for=\"fn-product\">Which product are you interested in?</label>\
             <select id=\"fn-product\" name=\"product\">{options}</select>"
        )
    } else if let Some(product) = link_product {
        format!(
            "<input type=\"hidden\" name=\"product\" value=\"{}\">",
            html_escape(product)
        )
    } else {
        String::new()
    };

    // TURNSTILE (kanban t_78dcb220): the widget renders on a first-party host only; its hidden
    // `cf-turnstile-response` input sits inside the form and is read at submit time below.
    let turnstile_widget = if crate::form_guard::host_is_first_party(&host) {
        crate::form_guard::turnstile_widget_html()
    } else {
        String::new()
    };
    let form_block = if paused {
        "<p class=\"sub\" id=\"fn-closed\">This form is closed and is no longer accepting responses.</p>"
            .to_string()
    } else {
        format!(
            "<form id=\"fn-form\" novalidate>\n\
<div class=\"hp\" aria-hidden=\"true\"><label for=\"fn-website\">Website</label><input id=\"fn-website\" name=\"website\" type=\"text\" tabindex=\"-1\" autocomplete=\"off\"></div>\n\
<input type=\"hidden\" name=\"form_ts\" id=\"fn-ts\" value=\"\">\n\
<label for=\"fn-name-input\">Your name</label>\n\
<input id=\"fn-name-input\" name=\"name\" autocomplete=\"given-name\" maxlength=\"120\" placeholder=\"Alex Doe\">\n\
<label for=\"fn-email-input\">Email</label>\n\
<input id=\"fn-email-input\" name=\"email\" type=\"email\" autocomplete=\"email\" maxlength=\"200\" placeholder=\"alex@example.com\" required>\n\
{product_field}\
{phone_field}\
{turnstile_widget}<button id=\"fn-send\" type=\"submit\">{cta_label}</button>\n\
<div class=\"err\" id=\"fn-err\"></div>\n\
</form>",
            cta_label = cta_label,
            phone_field = phone_field,
            product_field = product_field,
            turnstile_widget = turnstile_widget
        )
    };

    (
        status,
        axum::response::Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{funnel_name} — {page_owner_html}</title>
{seo_meta}
<style>
*{{margin:0;padding:0;box-sizing:border-box}}
body{{font-family:'Plus Jakarta Sans','Inter',system-ui,-apple-system,sans-serif;background:linear-gradient(135deg,#1e1b4b 0%,#312e81 100%);color:#fff;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px}}
.card{{width:100%;max-width:460px;background:rgba(255,255,255,.06);border:1px solid rgba(255,255,255,.14);border-radius:16px;padding:32px}}
h1{{font-size:30px;line-height:1.22;margin-bottom:10px}}
p.sub{{color:#c7d2fe;font-size:16px;margin-bottom:22px}}
label{{display:block;font-size:12px;letter-spacing:.04em;text-transform:uppercase;color:#a5b4fc;margin:12px 0 6px}}
input,select{{width:100%;padding:12px 14px;border-radius:9px;border:1px solid rgba(255,255,255,.18);background:rgba(15,23,42,.55);color:#fff;font-size:15px}}
input:focus{{outline:2px solid #818cf8;border-color:transparent}}
button{{width:100%;margin-top:18px;padding:13px 16px;border:0;border-radius:9px;background:{accent};color:#fff;font-size:15px;font-weight:600;cursor:pointer}}
button:disabled{{opacity:.6;cursor:default}}
.err{{color:#fca5a5;font-size:13px;margin-top:10px;min-height:16px}}
.hp{{position:absolute;left:-10000px;top:auto;width:1px;height:1px;overflow:hidden}}
</style>
{seo_scripts}
</head>
<body data-slug="{slug_attr}">
<div class="card" id="fn-card">
{brand_block}<h1>{headline}</h1>
<p class="sub">{subheadline}</p>
{form_block}
</div>
<script>
(function(){{
  var slug = document.body.getAttribute('data-slug');
  var form = document.getElementById('fn-form');
  var send = document.getElementById('fn-send');
  var err  = document.getElementById('fn-err');
  var thanks   = {thank_you_js};
  var ctaLabel = {cta_js};
  // Submit timer (kanban t_78dcb220): stamped when the page renders; younger than 3s or older
  // than 2h is answered with the same success and stored nowhere.
  var TS = Date.now();
  var tsEl = document.getElementById('fn-ts');
  if (tsEl) tsEl.value = String(TS);
  // UTM + referrer survive the gate (kanban t_78c342b5). The gate reloads the SAME URL, and this
  // reads it at submit time, so a visitor who arrived with ?utm_source=... still attributes the
  // lead after passing a password, consent or age gate.
  var attribution = {{}};
  try {{
    var qp = new URLSearchParams(location.search);
    ['utm_source','utm_medium','utm_campaign','utm_content','utm_term'].forEach(function(k){{
      var v = qp.get(k); if(v) attribution[k] = v;
    }});
    attribution.referrer_url = document.referrer || '';
  }} catch(e) {{}}
  if(!form) return;
  form.addEventListener('submit', function(ev){{
    ev.preventDefault();
    var name  = document.getElementById('fn-name-input').value.trim();
    var email = document.getElementById('fn-email-input').value.trim();
    var phoneEl = document.getElementById('fn-phone-input');
    var phone = phoneEl ? phoneEl.value.trim() : '';
    var productEl = document.getElementById('fn-product');
    var product = productEl ? productEl.value : '';
    err.textContent = '';
    // A visitor on a CUSTOMER's public funnel is not our user: they get a plain sentence, never the
    // server's validation string. This page used to check only for an '@', send, and print the API's
    // own reply -- `email: domain must contain a dot (e.g. example.com)` -- in red under the form.
    // The check below catches the same class the server does (name@domain.tld) before a round-trip.
    // No regex: this snippet is a Rust string literal, and one mis-escaped backslash would silently
    // become a different expression in the served page. `indexOf` cannot be mis-escaped.
    var at = email.indexOf('@');
    var dot = email.lastIndexOf('.');
    if(!email || at < 1 || dot < at + 2 || dot === email.length - 1){{ err.textContent = 'Please check the email address — it needs a name, an @, and a domain, like name@example.com.'; return; }}
    send.disabled = true;
    send.textContent = 'Sending…';
    fetch('/funnel/' + encodeURIComponent(slug) + '/submit', {{
      method: 'POST',
      headers: {{ 'Content-Type': 'application/json' }},
      body: JSON.stringify(Object.assign({{ name: name, email: email, phone: phone, product: product, website: (document.getElementById('fn-website') || {{}}).value || '', form_ts: TS, turnstile_token: (function(){{ var t = form.querySelector('input[name="cf-turnstile-response"]'); return t ? t.value : ''; }})() }}, attribution))
    }}).then(function(r){{
      return r.json().then(function(j){{ return {{ ok: r.ok, j: j }}; }});
    }}).then(function(o){{
      if(!o.ok){{
        var raw = (o.j && (o.j.message || o.j.error)) || '';
        var addrProblem = raw.indexOf('email:') === 0 || raw.indexOf('email ') === 0
          || raw.toLowerCase().indexOf('domain must contain a dot') >= 0;
        throw new Error(addrProblem
          ? 'That email address does not look right — please check the part after the @, like name@example.com.'
          : (raw || 'Could not send that.'));
      }}
      document.getElementById('fn-card').innerHTML = '<h1>' + thanks + '</h1>';
    }}).catch(function(e){{
      send.disabled = false;
      send.textContent = ctaLabel;
      err.textContent = e.message || 'Could not send that.';
    }});
  }});
}})();
</script>
</body>
</html>"#,
        funnel_name = funnel_name,
        seo_meta = seo_meta,
        seo_scripts = seo_scripts,
        slug_attr = html_escape(&slug),
        headline = headline,
        subheadline = subheadline,
        form_block = form_block,
        brand_block = brand_block,
        accent = accent,
        thank_you_js = js_string(&raw_thanks),
        cta_js = js_string(&raw_cta),
        )),
    )
        .into_response()
}

/// The public funnel door's CoreSwift payload (kanban t_934b3a07). One place, so the new-lead arm
/// and the repeat-submission arm cannot drift apart: both describe the same capture.
///
/// The form answers the workspace stored (`custom_fields`: funnel id + slug) are mapped into the
/// hub's `fields`, which is what turns them into columns on the contact instead of being lost — the
/// Zapier property the owner asked for. F-B: this now only BUILDS the payload; the caller queues it
/// in the same transaction as the lead row.
#[allow(clippy::too_many_arguments)] // the arguments are the capture's own fields; a struct would be one call-site's noise
fn public_funnel_lead(
    name: String,
    email: Option<String>,
    phone: Option<String>,
    custom_fields: Value,
    tags: Vec<String>,
) -> crate::coreswift::LeadPayload {
    crate::coreswift::LeadPayload {
        email,
        phone,
        name: Some(name),
        source: Some("funnel".to_string()),
        // The product pick, so the hub applies `<Product> Prospect` and its tag trigger starts the
        // onboarding campaign. An un-picked capture sends no tag and enrols nobody.
        tags,
        fields: custom_fields
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        ..Default::default()
    }
}

/// `POST /funnel/:slug/submit` — the public opt-in form on a shared funnel page.
///
/// The visitor is anonymous by construction: no session, no cookie, no credential anywhere in the
/// body. The SLUG resolves the tenant, so the write is scoped by the row itself and nothing a
/// stranger sends can name another workspace. The lead lands in the same `leads` table the panel
/// reads, with `source = 'funnel'` and the funnel's own id in `custom_fields`, so the customer can
/// see WHICH page produced it. A missing slug is 404 (not 403: a refusal must not confirm a page
/// exists either).
pub async fn submit_funnel_lead(
    Path(slug): Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    // WHICH PAGE THIS LEAD BELONGS TO IS DECIDED THE SAME WAY THE PAGE ITSELF WAS (t_c50db970):
    // the workspace that claimed the request host first, account-wide only when it holds no such
    // slug. Before this, two workspaces holding one slug would have written the visitor's details
    // onto whichever funnel the database happened to return first — a cross-workspace write, not
    // just a wrong page.
    // BOT GUARDS (kanban t_78dcb220), checked BEFORE any database work: per-IP per-door limit
    // (5 submissions an hour) and Turnstile when a first-party page sent a token.
    if let Err(retry_after) = crate::form_guard::allow("funnel_lead", &headers) {
        return Err(crate::form_guard::limit_error(retry_after));
    }
    if crate::form_guard::host_is_first_party(&host) {
        let token = body
            .get("turnstile_token")
            .or_else(|| body.get("cf-turnstile-response"))
            .and_then(|v| v.as_str());
        let ip = crate::form_guard::client_ip(&headers);
        if !crate::form_guard::turnstile_ok(token, &ip).await {
            return Err(AppError::UnprocessableEntity(
                crate::form_guard::TURNSTILE_SENTENCE.to_string(),
            ));
        }
    }
    let scope = super::kinetic_handler::request_scope(&state, &host, &headers).await;
    let funnel: Option<(Uuid, Uuid, bool, String)> = sqlx::query_as(
        "SELECT id, tenant_id, is_active, COALESCE(name,'') FROM funnels WHERE slug = $1 \
         AND ($2::uuid IS NULL OR tenant_id = $2) \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await?;
    let Some((funnel_id, tenant_id, is_active, funnel_name)) = funnel else {
        return Err(AppError::NotFound("Funnel not found".into()));
    };
    // A branded domain that answers another workspace's page is logged here too (the render arm
    // logs it on GET; this arm is where a WRONG WRITE would happen, so it cannot be the quiet one).
    if let Some(scope) = scope {
        if tenant_id != scope {
            tracing::warn!(
                "funnel submit scope fallback: host '{}' posted to '/funnel/{}/submit' but its \
                 workspace {} holds no such funnel; the lead lands on the account-wide funnel \
                 owned by workspace {}",
                host,
                slug,
                scope,
                tenant_id
            );
        }
    }
    // A landing page that was never published has no public form (migration 205).
    if matches!(
        crate::landing::pages::public_page(&state, funnel_id).await,
        crate::landing::pages::Public::NotPublished
    ) {
        return Err(AppError::NotFound("Funnel not found".into()));
    }
    // The operator closed this page (migration 116). A browser still holding the OPEN copy — a
    // cached page, a tab left open, or a direct POST — must be told plainly rather than have its
    // details stored against a form that is meant to be closed. 409 (not 404) is deliberate: the
    // page exists and its link still works, it is the SUBMISSION that cannot proceed.
    if !is_active {
        return Err(AppError::Conflict(
            "This form is closed and is no longer accepting responses.".into(),
        ));
    }
    // A BOT THAT FILLS THE HIDDEN FIELD IS NOT A VISITOR (2026-11-24). The page renders one
    // off-screen input (`website`) that no person can see or tab to; a scripted form filler sets it.
    // Such a submission is answered with the SAME success a real visitor gets — a bot told it failed
    // simply retries with a different payload — but nothing is written: no lead row, no
    // `lead.created` webhook, no activity entry and no owner mail. This door is the app's only
    // unauthenticated write, so it is the one place where junk costs a customer real money in a
    // lead list they pay for. Checked BEFORE the field validation, because a bot's other fields are
    // not worth interpreting.
    if let Some(trap) = public_field(&body, "website") {
        if !trap.trim().is_empty() {
            tracing::info!(
                funnel = %funnel_id,
                "funnel submission DROPPED — the hidden bot-trap field was filled"
            );
            return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
        }
    }
    // SUBMIT TIMER (kanban t_78dcb220): `form_ts` is stamped when the page renders. Absent passes
    // (legacy pages); younger than 3 s or older than 2 h answers the ordinary success shape and
    // stores nothing.
    if !crate::form_guard::form_ts_ok(
        crate::form_guard::ts_from_json(body.get("form_ts")).as_deref(),
    ) {
        tracing::info!(
            funnel = %funnel_id,
            "funnel submission DROPPED — the submit timer was missing a human fill time"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }

    // THE EMAIL IS THE POINT OF THE FORM — the page's own field is `required`, so the server must
    // not accept a submission the browser would have refused: a lead with no address cannot be
    // followed up, and storing one would make the panel's funnel count a lie. The name is optional
    // (a visitor who types only an address still becomes a usable lead, named from that address).
    //
    // CONTRACT CONSTANT (2026-12-07): the fleet's lead-capture contract replaces this door's
    // per-field ad-hoc rules. The posted body is harvested through `security::lead_capture`: a bad
    // email/phone/name is REFUSED with the contract sentence (422), every unmapped posted key is
    // kept as a custom field, and the server is authoritative.
    let body_obj = body.as_object().cloned().unwrap_or_default();
    // `product` (the pick) and `website` (the bot trap) are this door's own reserved keys.
    let harvested = crate::security::lead_capture::harvest(&body_obj, &["product", "website"])
        .map_err(|(_, sentence)| AppError::UnprocessableEntity(sentence))?;
    let email = match harvested.email {
        Some(email) => email,
        None => {
            return Err(AppError::Validation(
                "Please enter your email address.".into(),
            ))
        }
    };
    // DISPOSABLE EMAIL (kanban t_78dcb220): a throwaway inbox now lands HELD in the Spam view
    // (see the spam score below) instead of a 422 — the visitor gets the ordinary success shape
    // and the owner finds it under Spam, never in the lead list. The fleet's own probe domains
    // (maxxspace.com, fldubai.com, euploading.com) are never blocked — `check_disposable` resolves
    // them via `probe_addr`.
    let name = match (harvested.first_name, harvested.last_name) {
        (Some(first), Some(last)) => format!("{first} {last}"),
        (Some(first), None) => first,
        (None, _) => email
            .split('@')
            .next()
            .filter(|p| !p.is_empty())
            .unwrap_or("Funnel visitor")
            .to_string(),
    };
    // THE PHONE (migration 117, now the contract constant). Optional: a funnel only shows the
    // field when its owner asked for one, and a visitor who leaves it blank is still a complete
    // lead. A value that is not a phone number is REFUSED with the contract sentence (422) — this
    // REPLACES the earlier "a bad phone is silently dropped" behaviour recorded in the previous
    // comment here: a fat-fingered field is now told to the visitor instead of the number being
    // discarded while the lead is stored without it.
    let phone = harvested.phone;
    // The business domain (kanban t_74ce2031): forwarded to ADASwift so the widget snippet is
    // minted with it. `harvested.website` is None when the door's hidden `website` bot trap was the
    // only "website" key (it is reserved); a real field uses "business domain"/"website url"/…
    let website = harvested.website;

    let name = crate::security::lead_fields::fit(&name, crate::security::lead_fields::TEXT_CHARS);
    let email = crate::security::lead_fields::fit_opt(
        Some(email.as_str()),
        crate::security::lead_fields::TEXT_CHARS,
    );
    let phone = crate::security::lead_fields::fit_opt(
        phone.as_deref(),
        crate::security::lead_fields::PHONE_CHARS,
    );
    let picked_product = public_field(&body, "product")
        .as_deref()
        .and_then(canonical_product);
    let picked_tag = picked_product.map(product_tag);

    // The reserved keys win: funnel_id/funnel_slug/product overwrite any same-named custom field,
    // and every OTHER posted key (a custom question) survives under its own label — never dropped.
    let mut custom_fields = harvested.custom_fields;
    custom_fields.insert("funnel_id".to_string(), json!(funnel_id.to_string()));
    custom_fields.insert("funnel_slug".to_string(), json!(slug));
    custom_fields.insert("product".to_string(), json!(picked_product));
    // UTM SURVIVES THE GATE (kanban t_78c342b5). The page script sends these five plus the external
    // referrer from the CURRENT url, and the gate reloads the same url — so a visitor who passed a
    // password/consent/age gate still attributes the lead to the campaign that brought them. They
    // are written explicitly (bounded) rather than left to the harvest's pass-through, so a caller
    // can neither smuggle a huge blob nor reshape a reserved key.
    for key in [
        "utm_source",
        "utm_medium",
        "utm_campaign",
        "utm_content",
        "utm_term",
        "referrer_url",
    ] {
        let raw = body.get(key).and_then(|v| v.as_str()).unwrap_or("");
        custom_fields.insert(
            key.to_string(),
            json!(crate::security::lead_fields::fit(raw, 300)),
        );
    }
    let custom_fields = Value::Object(custom_fields);

    // SPAM HOLD (kanban t_78dcb220): 2+ links, a throwaway email domain or repeated text saves
    // the lead FLAGGED for the Spam view — no alert, no webhook, no activity entry, no CoreSwift sync.
    let spam = {
        let mut texts: Vec<String> = vec![name.clone()];
        if let Some(w) = website.as_deref() {
            texts.push(w.to_string());
        }
        if let Some(obj) = custom_fields.as_object() {
            for (k, v) in obj {
                if matches!(
                    k.as_str(),
                    "utm_source"
                        | "utm_medium"
                        | "utm_campaign"
                        | "utm_content"
                        | "utm_term"
                        | "referrer_url"
                        | "funnel_id"
                        | "funnel_slug"
                        | "product"
                ) {
                    continue;
                }
                if let Some(t) = v.as_str() {
                    texts.push(t.to_string());
                }
            }
        }
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        crate::form_guard::spam_reason(&refs, email.as_deref())
    };

    // ONE LEAD PER PERSON PER FUNNEL PAGE (2026-11-21). A visitor who presses the button twice, or a
    // browser/network that retries, used to leave TWO identical rows and mail the owner twice —
    // measured live: two submissions one second apart produced two `leads` rows for one address.
    // A repeat from the SAME funnel page refreshes the row that already exists (a new name/phone
    // wins, an absent phone keeps the stored one) and does NOT fire a second `lead.created`, a
    // second activity entry or a second owner notification: it is the same capture. A DIFFERENT
    // funnel page for the same address is a separate capture and still writes its own row, so
    // per-funnel attribution is unchanged.
    // A held (spam) submission never refreshes a real lead: it is written as its own flagged row.
    let existing_lead: Option<Uuid> = if spam.is_some() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT id FROM leads \
              WHERE tenant_id = $1 AND lower(email) = lower($2) \
                AND custom_fields->>'funnel_id' = $3 \
              ORDER BY created_at ASC LIMIT 1",
        )
        .bind(tenant_id)
        .bind(email.as_deref().unwrap_or(""))
        .bind(funnel_id.to_string())
        .fetch_optional(&state.pool)
        .await?
    };

    let outbox_lead = public_funnel_lead(
        name.clone(),
        email.clone(),
        phone.clone(),
        custom_fields.clone(),
        picked_tag.clone().into_iter().collect(),
    );
    // F-B: the decision is a READ; the row is written inside each arm's capture transaction below.
    let outbox = if spam.is_some() {
        crate::coreswift::LeadEvent::Skipped("spam held")
    } else {
        crate::coreswift::lead_event(&state.pool, tenant_id, &outbox_lead).await
    };

    if let Some(existing_id) = existing_lead {
        if let crate::coreswift::LeadEvent::Skipped(reason) = &outbox {
            crate::coreswift::record_sync(&state.pool, Some(existing_id), "skipped", Some(reason))
                .await;
        }
        // A returning picker keeps their earlier tags and gains this product's tag once.
        let tag_json = picked_tag.as_ref().map(|t| json!([t]));
        let mut tx = state.pool.begin().await?;
        sqlx::query(
            "UPDATE leads SET name = $2, phone = COALESCE($3, phone), website = COALESCE($6, website),
                    tags = CASE
                             WHEN $4::jsonb IS NULL THEN tags
                             WHEN coalesce(tags, '[]'::jsonb) @> $4::jsonb THEN tags
                             ELSE coalesce(tags, '[]'::jsonb) || $4::jsonb
                           END,
                    custom_fields = $5,
                    updated_at = NOW()
              WHERE id = $1",
        )
        .bind(existing_id)
        .bind(&name)
        .bind(&phone)
        .bind(&tag_json)
        .bind(&custom_fields)
        .bind(&website)
        .execute(&mut *tx)
        .await?;
        // The repeat is the same capture — but it may be the first one that happens after the
        // workspace switched CoreSwift sync on, so it gets its own queued event. The hub upserts on
        // email, so a repeat can never create a second contact.
        if let crate::coreswift::LeadEvent::Body { body, note } = &outbox {
            crate::coreswift::enqueue_in_tx(
                &mut tx,
                tenant_id,
                "lead",
                "lead.captured",
                Some(existing_id),
                body,
                note.as_deref(),
            )
            .await;
        }
        tx.commit().await?;
        tracing::info!(
            tenant = %tenant_id,
            funnel = %funnel_id,
            "repeat funnel submission refreshed the existing lead"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }

    // The plan's lead ceiling binds this public door too — but the READER here is the customer's
    // own prospect, not the account holder, so the refusal must never carry the owner's "Upgrade to
    // increase your limit" sentence (measured live 2026-11-06: it did, and this page prints the
    // server's message verbatim). `enforce_public_lead_limit` answers a neutral sentence instead;
    // the owner's own doors keep the upsell. It sits AFTER the repeat check on purpose: a repeat
    // submission refreshes a lead that already counts against the ceiling, so refusing it at the
    // limit would be a refusal to update a record the workspace already owns.
    if spam.is_none() {
        crate::features::enforce_public_lead_limit(&state, tenant_id, "max_leads").await?;
    }

    let lead_id = Uuid::new_v4();
    // The product pick travels with the lead as a tag, so every later reader (the console, the
    // CoreSwift push, a campaign trigger) sees the same fact written once.
    let tag_names: Vec<String> = picked_tag.clone().into_iter().collect();
    let tag_json = if tag_names.is_empty() {
        Value::Null
    } else {
        json!(tag_names)
    };
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        r#"INSERT INTO leads (id, tenant_id, name, email, phone, website, source, status, tags, custom_fields, spam_held, spam_reason)
           VALUES ($1, $2, $3, $4, $5, $6, 'funnel', 'new', $7, $8, $9, $10)"#,
    )
    .bind(lead_id)
    .bind(tenant_id)
    .bind(&name)
    .bind(&email)
    .bind(&phone)
    .bind(&website)
    .bind(&tag_json)
    .bind(&custom_fields)
    .bind(spam.is_some())
    .bind(&spam)
    .execute(&mut *tx)
    .await?;
    // F-B: the outbox row commits with the lead. A crash between capture and send can no longer
    // drop the visitor's CRM contact, because the row that will be sent IS this commit.
    if let crate::coreswift::LeadEvent::Body { body, note } = &outbox {
        crate::coreswift::enqueue_in_tx(
            &mut tx,
            tenant_id,
            "lead",
            "lead.captured",
            Some(lead_id),
            body,
            note.as_deref(),
        )
        .await;
    }
    tx.commit().await?;
    if spam.is_some() {
        // HELD (kanban t_78dcb220): stored, flagged, nothing else — no webhook, no activity entry,
        // no owner mail, no CoreSwift hand-off.
        tracing::info!(
            tenant = %tenant_id,
            funnel = %funnel_id,
            reason = spam.as_deref().unwrap_or(""),
            "funnel submission HELD as spam"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }
    if let crate::coreswift::LeadEvent::Skipped(reason) = &outbox {
        crate::coreswift::record_sync(&state.pool, Some(lead_id), "skipped", Some(reason)).await;
    }

    // A captured lead is a captured lead, whichever door it came through: the same `lead.created`
    // event every other writer of a `leads` row emits.
    crate::webhooks::spawn(
        state.pool.clone(),
        tenant_id,
        crate::webhooks::LEAD_CREATED,
        crate::webhooks::lead_created(
            lead_id,
            Some(name.as_str()),
            email.as_deref(),
            phone.as_deref(),
            None,
            Some("funnel"),
            &tag_names,
        ),
    );

    // Activity feed (best-effort): the same capture, on the dashboard's Recent Activity. The visitor
    // has no account here, so the row records the public actor rather than a made-up user id.
    crate::activity::lead_created(
        &state.pool,
        tenant_id,
        crate::activity::PUBLIC_ACTOR,
        lead_id,
        &name,
        Some("funnel"),
    )
    .await;

    // THE PUBLIC FORM DOOR (kanban t_934b3a07). This was the one lead-creating door with NO
    // CoreSwift push at all, so a visitor who opted in on a funnel page never reached the customer's
    // CRM unless a human pressed push. The hand-off is now queued in the capture's own transaction
    // above (F-B), so this arm never POSTs and the sweeper delivers it.

    // TELL THE OWNER (2026-11-01). The lead is written and the webhook has fired; without this the
    // owner only found out by opening the panel. Best effort by design: a mail problem must never
    // cost the capture, so every failure below is logged and the visitor still gets their 201. The
    // recipient is the workspace OWNER's own address — never the visitor's — and
    // `dispatch_for_tenant` withholds a reserved/harness address instead of sending.
    //
    // THE OWNER CAN TURN THIS OFF (2026-11-01). A funnel that takes hundreds of opt-ins an hour
    // turns one mail per lead into a flood the operator has no way to stop: the setting screen had
    // no control because the feature predates it by a day. `lead_notifications` is a plain
    // `tenant_settings` row written by the SAME PUT /api/v1/settings the rest of that screen uses,
    // so this introduces no route. ABSENT means ON — the state of every workspace that never
    // touched it — and an unreadable row is ON too: losing a lead notification is the worse of the
    // two failures. `AND $2` is what enforces it, so a switched-off workspace runs no owner query
    // at all and cannot mail anybody through this arm.
    let notifications_on = match sqlx::query_scalar::<_, serde_json::Value>(
        "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'lead_notifications'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(Some(v)) => v
            .get("enabled")
            .and_then(|e| e.as_bool())
            .or_else(|| v.as_bool())
            .unwrap_or(true),
        Ok(None) => true,
        Err(e) => {
            tracing::warn!(
                tenant = %tenant_id,
                "new-lead notification: setting read failed, sending: {e}"
            );
            true
        }
    };

    // A PLATFORM OPERATOR MUST NEVER BE A LEAD-NOTIFICATION RECIPIENT (2026-12-04). `users.role =
    // 'admin'` is the platform operator (PLATFORM_ADMIN_ROLE), and the operator's own workspace
    // ("Swift Admin's Workspace") has him as its only admin — so the old ordering made him the
    // recipient and mailed him every lead his provisioning captured. `role IS DISTINCT FROM 'admin'`
    // excludes exactly the operator (a NULL role stays eligible, so a normal customer is unchanged);
    // the workspace's own `company_admin` is still preferred, then anyone by age.
    let owner: Option<(String, String)> = match sqlx::query_as(
        "SELECT COALESCE(name,''), email FROM users \
          WHERE tenant_id = $1 AND is_active AND email <> '' AND role IS DISTINCT FROM 'admin' AND $2 \
          ORDER BY CASE WHEN role = 'company_admin' THEN 0 ELSE 1 END, created_at \
          LIMIT 1",
    )
    .bind(tenant_id)
    .bind(notifications_on)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::warn!(tenant = %tenant_id, "new-lead notification: owner lookup failed: {e}");
            None
        }
    };
    match owner {
        Some((owner_name, owner_email)) => {
            let owner_name = if owner_name.trim().is_empty() {
                "there".to_string()
            } else {
                owner_name
            };
            if let Err(e) = crate::email::send_new_lead_email(
                &state.pool,
                tenant_id,
                &owner_email,
                &owner_name,
                &name,
                email.as_deref().unwrap_or(""),
                phone.as_deref(),
                &funnel_name,
            )
            .await
            {
                tracing::warn!(tenant = %tenant_id, "new-lead notification not sent: {e}");
            }
        }
        // SILENCE IS CORRECT, MAILING THE OPERATOR IS NOT (2026-12-04). When the operator exclusion
        // leaves no recipient, send nothing and log ONE line naming the suppression. The log is gated
        // on `notifications_on`: when the setting is off the empty result means "turned off", not
        // "excluded", and that is not this arm's business.
        None if notifications_on => {
            let operator: Option<String> = sqlx::query_scalar(
                "SELECT email FROM users \
                  WHERE tenant_id = $1 AND is_active AND email <> '' AND role = 'admin' \
                  LIMIT 1",
            )
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);
            match operator {
                Some(op) => tracing::info!(
                    tenant = %tenant_id,
                    operator = %op,
                    "new-lead notification suppressed — the only eligible recipient is the platform operator"
                ),
                None => tracing::info!(
                    tenant = %tenant_id,
                    "new-lead notification suppressed — no eligible (non-operator) recipient in the workspace"
                ),
            }
        }
        None => {}
    }

    Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))))
}

/// The console may write these four strings to a funnel's public page; the tuple is
/// (json key, character cap, the name a refusal shows the customer). The columns are `text`, so the
/// caps are DISPLAY widths, not storage: a pasted paragraph is refused with the field's own name
/// instead of being silently truncated. `normalize_capped` also refuses control characters, which
/// would otherwise reach the page.
const PAGE_FIELDS: [(&str, usize, &str); 4] = [
    ("headline", 200, "headline"),
    ("subheadline", 400, "subheadline"),
    ("cta_label", 60, "button label"),
    ("thank_you", 300, "thank-you message"),
];

/// The gate fields `update_funnel` accepts (migration 175, kanban t_78c342b5). Any one of them
/// makes the body writable and turns on the SAME plan flag a card uses (`has_card_gating`) — the
/// protections are one feature on both page types, never a second, un-priced one.
const GATE_FIELDS: [&str; 5] = [
    "password",
    "consent_required",
    "age_gate_type",
    "age_gate_message",
    "consent_decline_redirect",
];

/// One optional page field as it arrived: ABSENT (leave the stored value alone), CLEAR (the
/// customer emptied the box — store NULL and fall back to the renderer's default), or SET.
enum FieldEdit {
    Absent,
    Clear,
    Set(String),
}

fn field_edit(payload: &Value, key: &str, max_chars: usize, label: &str) -> AppResult<FieldEdit> {
    let Some(raw) = payload.get(key) else {
        return Ok(FieldEdit::Absent);
    };
    let Some(text) = raw.as_str() else {
        return Err(AppError::BadRequest(format!("{label} must be a string")));
    };
    if text.trim().is_empty() {
        return Ok(FieldEdit::Clear);
    }
    crate::security::display_name::normalize_capped(text, max_chars, label)
        .map(FieldEdit::Set)
        .map_err(AppError::BadRequest)
}

fn public_field(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// A Rust string as a JavaScript string LITERAL, safe inside an inline `<script>`: JSON quoting
/// plus the `</` escape, so a customer's thank-you message can never close the script tag.
fn js_string(raw: &str) -> String {
    serde_json::to_string(raw)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/")
}

/// POST /funnel/:slug/unlock — the mini page's half of the password gate (kanban t_78c342b5).
///
/// Same cookie name, token scheme and JSON shapes as the kinetic card's door, so a wrong password
/// is a POLICY answer with a sentence (`401 {"unlocked":false,"error":"Incorrect password"}`) and
/// the shared gate screen prints "Incorrect password. Try again." — never a generic error page.
/// The page addressed is the one the request HOST can see, exactly like `render_funnel`.
pub async fn unlock_funnel(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<super::kinetic_handler::CardUnlockRequest>,
) -> axum::response::Response {
    use sqlx::Row;
    let scope = super::kinetic_handler::request_scope(&state, &host, &headers).await;
    let row = sqlx::query(
        "SELECT id, password_hash FROM funnels WHERE slug = $1 \
         AND ($2::uuid IS NULL OR tenant_id = $2) \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await;
    let r = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"unlocked": false, "error": "Page not found"})),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("unlock_funnel lookup failed for slug '{}': {}", slug, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"unlocked": false, "error": "Lookup failed"})),
            )
                .into_response();
        }
    };
    let page_id: Uuid = r.try_get("id").unwrap_or_default();
    let stored: Option<String> = r.try_get("password_hash").unwrap_or(None);
    let stored = stored.filter(|h| !h.trim().is_empty());
    let Some(stored) = stored else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"unlocked": false, "error": "This page is not password protected"})),
        )
            .into_response();
    };
    if !super::kinetic_handler::verify_card_password(&req.password, &stored) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"unlocked": false, "error": "Incorrect password"})),
        )
            .into_response();
    }
    let token = super::kinetic_handler::card_unlock_token(&state.jwt_secret, &page_id, &stored);
    let cookie = format!(
        "kc_gate_{}={}; Path=/; Max-Age=604800; HttpOnly; SameSite=Lax",
        page_id.simple(),
        token
    );
    (
        StatusCode::OK,
        [(axum::http::header::SET_COOKIE, cookie)],
        Json(json!({"unlocked": true})),
    )
        .into_response()
}

/// POST /api/v1/funnels/:id/gate — the mini page's half of the consent/age gate (kanban
/// t_78c342b5). It delegates to the SAME decision path as a kinetic card, which records the
/// decision (and refusal) in `page_gate_decisions` with the exact wording shown, so "they said
/// they were 18" is provable. Public, addressed by id: the row's current configuration decides
/// which gates exist, so a stale page can never mint a cookie for a gate the owner switched off.
pub async fn confirm_funnel_gate(
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<super::kinetic_handler::CardGateConfirmRequest>,
) -> axum::response::Response {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT tenant_id, consent_required, age_gate_type, age_gate_message, consent_decline_redirect \
         FROM funnels WHERE id = $1 LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await;
    let r = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"confirmed": false, "error": "Page not found"})),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("confirm_funnel_gate lookup failed for page {}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"confirmed": false, "error": "Lookup failed"})),
            )
                .into_response();
        }
    };
    let cfg = super::kinetic_handler::GateConfig {
        tenant_id: r.try_get("tenant_id").unwrap_or_default(),
        consent_required: r.try_get("consent_required").unwrap_or(false),
        age_gate_type: r.try_get("age_gate_type").unwrap_or(None),
        age_gate_message: r.try_get("age_gate_message").unwrap_or(None),
        consent_decline_redirect: r.try_get("consent_decline_redirect").unwrap_or(None),
    };
    match super::kinetic_handler::decide_gate(
        &state,
        &cfg,
        "mini_page",
        id,
        req.gate.trim(),
        &req.decision,
        &headers,
    )
    .await
    {
        Ok(Some(cookie)) => (
            StatusCode::OK,
            [(axum::http::header::SET_COOKIE, cookie)],
            Json(json!({"confirmed": true})),
        )
            .into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(json!({"confirmed": false, "declined": true})),
        )
            .into_response(),
        Err((status, body)) => (status, Json(body)).into_response(),
    }
}
