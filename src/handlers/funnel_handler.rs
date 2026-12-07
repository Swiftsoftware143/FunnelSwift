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
    // clicked.
    let rows: Vec<(
        Uuid,
        String,
        String,
        chrono::NaiveDateTime,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        bool,
        i64,
        i64,
    )> = sqlx::query_as(
        "SELECT f.id, f.name, COALESCE(f.slug,''), f.created_at, f.headline, f.subheadline, f.cta_label, \
                f.thank_you, f.is_active, f.ask_phone, \
                (SELECT count(*) FROM leads l \
                  WHERE l.tenant_id = f.tenant_id \
                    AND l.custom_fields->>'funnel_id' = f.id::text), \
                f.views \
         FROM funnels f WHERE f.tenant_id = $1 ORDER BY f.created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("list_funnels query failed: {:?}", e))
    .unwrap_or_default();
    // NAMED fields, not the tuple's positional order. The console that renders this list is the app
    // host's Funnels screen, and a JSON array of arrays forces it to index by position — one added
    // column in the SELECT and every row silently shows the wrong cell. (`rows` was a tuple until
    // 2026-10-17; nothing consumed it, so this is a shape fix, not a breaking change.)
    let funnels: Vec<Value> = rows
        .into_iter()
        .map(
            |(
                id,
                name,
                slug,
                created_at,
                headline,
                subheadline,
                cta_label,
                thank_you,
                is_active,
                ask_phone,
                lead_count,
                views,
            )| {
                json!({
                    "id": id.to_string(),
                    "name": name,
                    "slug": slug,
                    "created_at": created_at,
                    // The pause switch (migration 116): false means the public page shows a closed
                    // notice and refuses submissions, while the row and its link stay exactly where
                    // they are. Shipped in the LIST so the row's own button can say Pause or Resume
                    // without a second request.
                    "is_active": is_active,
                    // Does the shared page ask for a phone number (migration 117)? Shipped so the
                    // page editor opens on the customer's own choice instead of a blank checkbox.
                    "ask_phone": ask_phone,
                    // How many leads this funnel's public page has captured. A lead written by
                    // `submit_funnel_lead` carries the funnel's id in `custom_fields.funnel_id`,
                    // so the count is derived from the leads table rather than a second counter
                    // that could drift from the rows it claims to count. The row is the proof.
                    "lead_count": lead_count,
                    // How many people have OPENED this page. The lead count above is the
                    // numerator and this is the denominator, so the screen can show a conversion
                    // rate instead of a bare number. Counted by `render_funnel` (link-preview
                    // fetchers and crawlers are skipped); a paused page still counts views.
                    "views": views,
                    // What the shared page says, so the editor opens on the CUSTOMER's words rather
                    // than empty boxes. NULL means "not set" and the renderer falls back.
                    "headline": headline,
                    "subheadline": subheadline,
                    "cta_label": cta_label,
                    "thank_you": thank_you,
                    // The page a customer shares: slug-only, no tenant in the path (see render_funnel).
                    "public_path": format!("/funnel/{slug}"),
                })
            },
        )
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
    let row: Option<(
        Uuid,
        String,
        String,
        chrono::NaiveDateTime,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        i64,
    )> = sqlx::query_as(
        "SELECT id, name, COALESCE(slug,''), created_at, headline, subheadline, cta_label, thank_you, ask_phone, \
                views \
         FROM funnels WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let (id, name, slug, created_at, headline, subheadline, cta_label, thank_you, ask_phone, views) =
        row.ok_or_else(|| AppError::NotFound("Funnel not found".into()))?;
    Ok(Json(json!({
        "id": id.to_string(),
        "name": name,
        "slug": slug,
        "created_at": created_at,
        // What the shared page says. NULL means "not set" and the renderer falls back — the same
        // meaning it has in the list, which the editor prefills from.
        "headline": headline,
        "subheadline": subheadline,
        "cta_label": cta_label,
        "thank_you": thank_you,
        "ask_phone": ask_phone,
        // Views, the same number `list_funnels` ships — one funnel shape on the wire.
        "views": views,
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
    {
        return Err(AppError::BadRequest(
            "No writable field: send 'name', 'headline', 'subheadline', 'cta_label', 'thank_you' or \
             'is_active', or 'ask_phone'"
                .into(),
        ));
    }

    let existing: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        bool,
    )> = sqlx::query_as(
        "SELECT name, headline, subheadline, cta_label, thank_you, is_active, ask_phone FROM funnels WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((
        mut name,
        mut headline,
        mut subheadline,
        mut cta_label,
        mut thank_you,
        is_active,
        ask_phone,
    )) = existing
    else {
        return Err(AppError::NotFound("Funnel not found".into()));
    };
    let mut is_active = is_active;
    let mut ask_phone = ask_phone;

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

    sqlx::query(
        "UPDATE funnels SET name=$1, headline=$2, subheadline=$3, cta_label=$4, thank_you=$5, \
         is_active=$6, ask_phone=$7 WHERE id=$8 AND tenant_id=$9",
    )
    .bind(&name)
    .bind(&headline)
    .bind(&subheadline)
    .bind(&cta_label)
    .bind(&thank_you)
    .bind(is_active)
    .bind(ask_phone)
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
fn looks_like_link_preview(headers: &HeaderMap) -> bool {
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
    seo_meta.push_str(&format!(
        "<link rel=\"canonical\" href=\"https://funnelswift.net/funnel/{}\">\n",
        html_escape(&slug)
    ));
    seo_meta.push_str("<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">\n<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>\n");

    // Try to get the funnel row. The row decides the STATUS (kanban t_80649ea9): no row at all
    // is a missing resource -> 404, a failed lookup is a server error -> 500, a real row -> 200.
    // 410 is deliberately not used: a funnel slug can be created again, so "gone for good" would
    // be a lie.
    // THE PAGE BELONGS TO THE WORKSPACE THAT OWNS THE ADDRESS (kanban t_c50db970). Measured
    // 2026-11-28: `GET /funnel/zz-probe-funnel-capture` with `Host: c.zaarhub.com` answered the
    // Swift Admin's Workspace page, because this lookup matched `WHERE slug = $1` on the whole
    // install while a funnel belongs to ONE workspace (`funnels.tenant_id`). The workspace that
    // CLAIMED the request host decides first (the same `request_scope` the kinetic card uses, so
    // the rule has one owner); only when it holds no such slug does the account-wide row answer —
    // every link printed before this change keeps working — and that fallback is logged below.
    // `NULLS LAST` matters: with the request on an unclaimed host there is no scope, the sort is
    // then all-NULL and the row falls back to the oldest, i.e. exactly the previous behaviour.
    let scope = super::kinetic_handler::request_scope(&state, &host, &headers).await;
    let looked_up = sqlx::query_as::<_, (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        bool,
        Uuid,
        Uuid,
    )>(
        "SELECT name, headline, subheadline, cta_label, thank_you, is_active, ask_phone, tenant_id, id \
         FROM funnels WHERE slug = $1 \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| tracing::error!("render_funnel lookup failed for slug '{}': {:?}", slug, e));

    let (status, row) = match looked_up {
        Ok(Some(r)) => (StatusCode::OK, Some(r)),
        Ok(None) => (StatusCode::NOT_FOUND, None),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, None),
    };

    // SAY SO WHEN A BRANDED DOMAIN IS ANSWERING ANOTHER WORKSPACE'S PAGE (t_c50db970). The
    // fallback keeps older links alive; it must never be silent, or the cross-workspace render is
    // rediscovered as a fresh defect — which is exactly how THIS card was found.
    if let (Some(scope), Some(r)) = (scope, row.as_ref()) {
        if r.7 != scope {
            tracing::warn!(
                "funnel scope fallback: host '{}' asked for '/funnel/{}' but its workspace {} \
                 holds no such funnel; serving the account-wide funnel owned by workspace {}",
                host,
                slug,
                scope,
                r.7
            );
        }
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
        if let Some(funnel_id) = row.as_ref().map(|r| r.8) {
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
    let paused = row.as_ref().map(|r| !r.5).unwrap_or(false);
    // Does this funnel's page ask for a phone number (migration 117)? Read before the row is
    // destructured below, so the page's shape is decided by the row and nothing else.
    let ask_phone = row.as_ref().map(|r| r.6).unwrap_or(false);
    // THE CUSTOMER'S OWN IDENTITY ON THE PAGE THEY SHARE (cron 2026-11-19). A funnel link is the
    // customer's landing page, and until now it always rendered in the app's indigo whatever the
    // workspace had set: the Settings screen's brand name, brand colour and logo were spent on the
    // transactional EMAILS only. Same document (`branding::load`) the mail header reads, so there is
    // one source of truth. Nothing configured means nothing changes: `load` answers None for a
    // workspace with no brand name and no logo bytes, and the page then renders exactly as before.
    let branding = match row.as_ref().map(|r| r.7) {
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
    // The share image a scraper fetches: the workspace's own logo when it has one, otherwise this
    // app's card (which is what every unbranded page keeps sending).
    let share_image = branding
        .as_ref()
        .and_then(|b| b.resolve_logo_url(crate::email::APP_URL))
        .map(|u| html_escape(&u))
        .unwrap_or_else(|| "https://funnelswift.net/assets/og-funnelswift.png".to_string());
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
        Some((name, h, sl, c, t, _, _, _, _)) => {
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
        // SHARE IMAGE (cron 2026-11-05). The page declared `twitter:card = summary_large_image`
        // and og:title/description but bound NO image, so every pasted funnel link previewed as a
        // blank card — a "large image" card with no image renders nothing on X, and
        // Facebook/LinkedIn/Slack show a grey box. This app's own 1200x630 card is the asset every
        // scraper accepts and it is served from the same marketing host the link lives on, so a
        // customer's page is no longer the one public URL in the estate with no share picture.
        seo_meta.push_str(&format!(
            "<meta name=\"description\" content=\"{desc}\">\n\
             {site_name}\
             <meta property=\"og:title\" content=\"{title}\">\n\
             <meta property=\"og:description\" content=\"{desc}\">\n\
             <meta property=\"og:image\" content=\"{image}\">\n\
             <meta property=\"og:image:width\" content=\"1200\">\n\
             <meta property=\"og:image:height\" content=\"630\">\n\
             <meta property=\"og:url\" content=\"https://funnelswift.net/funnel/{slug}\">\n\
             <meta name=\"twitter:title\" content=\"{title}\">\n\
             <meta name=\"twitter:description\" content=\"{desc}\">\n\
             <meta name=\"twitter:image\" content=\"{image}\">\n",
            desc = html_escape(&og_desc),
            title = html_escape(&og_title),
            slug = html_escape(&slug),
            site_name = site_name_meta,
            image = share_image,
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
<input id=\"fn-phone-input\" name=\"phone\" type=\"tel\" autocomplete=\"tel\" maxlength=\"50\" placeholder=\"+1 305 555 0100\">\n"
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

    let form_block = if paused {
        "<p class=\"sub\" id=\"fn-closed\">This form is closed and is no longer accepting responses.</p>"
            .to_string()
    } else {
        format!(
            "<form id=\"fn-form\" novalidate>\n\
<div class=\"hp\" aria-hidden=\"true\"><label for=\"fn-website\">Website</label><input id=\"fn-website\" name=\"website\" type=\"text\" tabindex=\"-1\" autocomplete=\"off\"></div>\n\
<label for=\"fn-name-input\">Your name</label>\n\
<input id=\"fn-name-input\" name=\"name\" autocomplete=\"name\" maxlength=\"120\" placeholder=\"Alex Doe\">\n\
<label for=\"fn-email-input\">Email</label>\n\
<input id=\"fn-email-input\" name=\"email\" type=\"email\" autocomplete=\"email\" maxlength=\"200\" placeholder=\"alex@example.com\" required>\n\
{product_field}\
{phone_field}\
<button id=\"fn-send\" type=\"submit\">{cta_label}</button>\n\
<div class=\"err\" id=\"fn-err\"></div>\n\
</form>",
            cta_label = cta_label,
            phone_field = phone_field,
            product_field = product_field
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
      body: JSON.stringify({{ name: name, email: email, phone: phone, product: product, website: (document.getElementById('fn-website') || {{}}).value || '' }})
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
    let scope = super::kinetic_handler::request_scope(&state, &host, &headers).await;
    let funnel: Option<(Uuid, Uuid, bool, String)> = sqlx::query_as(
        "SELECT id, tenant_id, is_active, COALESCE(name,'') FROM funnels WHERE slug = $1 \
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

    // The EMAIL is the point of the form — the page's own field is `required`, so the server must
    // not accept a submission the browser would have refused: a lead with no address cannot be
    // followed up, and storing one would make the panel's funnel count a lie. The name is optional
    // (a visitor who types only an address still becomes a usable lead, named from that address).
    let Some(raw_email) = public_field(&body, "email") else {
        return Err(AppError::Validation(
            "Please enter your email address.".into(),
        ));
    };
    // A visitor typed this address, so it is validated BEFORE the write with the same normaliser
    // the panel's create uses: a lead nobody could ever mail is worse than a refusal.
    let email = crate::security::email_addr::normalize(&raw_email).map_err(AppError::Validation)?;
    let name = public_field(&body, "name").unwrap_or_else(|| {
        email
            .split('@')
            .next()
            .filter(|p| !p.is_empty())
            .unwrap_or("Funnel visitor")
            .to_string()
    });
    // THE PHONE (migration 117). Optional everywhere: a funnel only shows the field when its owner
    // asked for one, and a visitor who leaves it blank is still a complete lead. A value that is not
    // a phone number is DROPPED, not refused — this is a public capture door and the lead is the
    // product (the same rule `lead_fields::fit` documents for every other stranger-facing path), so
    // one fat-fingered field must never cost the capture. `None` means "no number we can dial".
    let phone = public_field(&body, "phone")
        .as_deref()
        .and_then(clean_phone_number);

    let name = crate::security::lead_fields::fit(&name, crate::security::lead_fields::TEXT_CHARS); // The same rule the panel and the other capture doors apply: an address no mail system could
                                                                                                   // deliver is refused now, while the visitor can still fix it, instead of being stored and
                                                                                                   // bounced by every later step.
    crate::security::email_addr::check_lead_address(&email).map_err(AppError::Validation)?;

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

    let custom_fields = json!({
        "funnel_id": funnel_id.to_string(),
        "funnel_slug": slug,
        "product": picked_product,
    });

    // ONE LEAD PER PERSON PER FUNNEL PAGE (2026-11-21). A visitor who presses the button twice, or a
    // browser/network that retries, used to leave TWO identical rows and mail the owner twice —
    // measured live: two submissions one second apart produced two `leads` rows for one address.
    // A repeat from the SAME funnel page refreshes the row that already exists (a new name/phone
    // wins, an absent phone keeps the stored one) and does NOT fire a second `lead.created`, a
    // second activity entry or a second owner notification: it is the same capture. A DIFFERENT
    // funnel page for the same address is a separate capture and still writes its own row, so
    // per-funnel attribution is unchanged.
    let existing_lead: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leads \
          WHERE tenant_id = $1 AND lower(email) = lower($2) \
            AND custom_fields->>'funnel_id' = $3 \
          ORDER BY created_at ASC LIMIT 1",
    )
    .bind(tenant_id)
    .bind(email.as_deref().unwrap_or(""))
    .bind(funnel_id.to_string())
    .fetch_optional(&state.pool)
    .await?;

    let outbox_lead = public_funnel_lead(
        name.clone(),
        email.clone(),
        phone.clone(),
        custom_fields.clone(),
        picked_tag.clone().into_iter().collect(),
    );
    // F-B: the decision is a READ; the row is written inside each arm's capture transaction below.
    let outbox = crate::coreswift::lead_event(&state.pool, tenant_id, &outbox_lead).await;

    if let Some(existing_id) = existing_lead {
        if let crate::coreswift::LeadEvent::Skipped(reason) = &outbox {
            crate::coreswift::record_sync(&state.pool, Some(existing_id), "skipped", Some(reason))
                .await;
        }
        // A returning picker keeps their earlier tags and gains this product's tag once.
        let tag_json = picked_tag.as_ref().map(|t| json!([t]));
        let mut tx = state.pool.begin().await?;
        sqlx::query(
            "UPDATE leads SET name = $2, phone = COALESCE($3, phone),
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
    crate::features::enforce_public_lead_limit(&state, tenant_id, "max_leads").await?;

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
        r#"INSERT INTO leads (id, tenant_id, name, email, phone, source, status, tags, custom_fields)
           VALUES ($1, $2, $3, $4, $5, 'funnel', 'new', $6, $7)"#,
    )
    .bind(lead_id)
    .bind(tenant_id)
    .bind(&name)
    .bind(&email)
    .bind(&phone)
    .bind(&tag_json)
    .bind(&custom_fields)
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

/// A visitor's phone number, kept only if it is one.
///
/// The form field is free text on a page a stranger fills in, so this accepts the shapes people
/// actually type — `+1 (305) 555-0100`, `305.555.0100`, `3055550100` — and normalises the
/// separators to single spaces while keeping a leading `+`. Anything with FEWER than 7 digits
/// (a stray letter, a lone "1") or MORE than 15 (beyond E.164) is `None`: the lead is still
/// captured, it simply carries no number the panel could dial and mis-dial.
fn clean_phone_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let digits = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
    if !(7..=15).contains(&digits) {
        return None;
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        match ch {
            '+' if out.is_empty() => out.push('+'),
            c if c.is_ascii_digit() => out.push(c),
            // Separators collapse to ONE space: "305 . 555" must not become two.
            ' ' | '-' | '(' | ')' | '.' | '/' if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// A Rust string as a JavaScript string LITERAL, safe inside an inline `<script>`: JSON quoting
/// plus the `</` escape, so a customer's thank-you message can never close the script tag.
fn js_string(raw: &str) -> String {
    serde_json::to_string(raw)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/")
}
