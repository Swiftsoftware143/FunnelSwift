use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

// ─────────────────────────────────────────────────────────────────────────────────────────────
// RECORDED DECISION (kanban t_8ccc8e6a): a numeric plan limit means "you may not EXCEED it", so
// `enforce_feature_limit(…, "max_cards", …)` belongs on the route that ADDS a card and nowhere
// else. A tenant AT its limit must still be able to list, read, edit and DELETE what it owns —
// DELETE is the only way to free a slot, so guarding it wedges the workspace until the plan
// changes. The same rule holds for the workspace settings on this handler: `max_cards` counts
// kinetic_cards rows, and `set_subdomain` / `set_site_meta` / `set_custom_domain` add none, so
// they are not card operations and must not be gated by a card count. The upsell (402
// UpgradeRequired -> the SPA's upgrade modal) is carried by the ADD that actually exceeds the
// plan, and by a FIRST claim of a feature the plan does not grant (max_custom_domains=0).
//
// Measured on the running container before this change (2026-09-25, binary 48f54fff): a
// kinetic-free workspace at 1/1 got 402 `Cards limit reached (1/1)` on GET /kinetic/cards,
// PUT /kinetic/cards/:id, DELETE /kinetic/cards/:id, GET+PUT /kinetic/subdomain,
// GET /kinetic/custom-domain, GET+PUT /kinetic/site-meta; on kinetic-pro at 3/3 the same card
// routes 402'd, and a pro tenant that had claimed its one custom domain got
// `Custom domains limit reached (1/1)` when CHANGING or CLEARING it. Census of the fleet's
// `enforce_feature_limit` call sites: every other one is on a create handler (or, in
// WorkflowSwift's set_account_industry, behind an explicit `if is_new` check — the precedent for
// the first-claim shape used in `set_custom_domain` below).
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// `kinetic_cards.title` is `varchar(100)` and `slug` `varchar(50)`; both come straight from the
/// editor, and neither create nor update checked them, so an over-long title answered the raw
/// `500 {"error":"Database error"}` from the INSERT (measured live 2026-10-17). Refuse with the
/// field named, before the write.
const CARD_TITLE_CHARS: usize = 100;
const CARD_SLUG_CHARS: usize = 50;

fn check_card_text(body: &serde_json::Value) -> AppResult<()> {
    for (key, cap) in [("title", CARD_TITLE_CHARS), ("slug", CARD_SLUG_CHARS)] {
        if let Some(value) = body[key].as_str() {
            crate::security::display_name::check_len(value, cap, key)
                .map_err(AppError::UnprocessableEntity)?;
        }
    }
    Ok(())
}

/// A share description is ONE line of plain text: a bio is a textarea and can carry newlines, and a
/// crawler shows a truncated summary. Collapse the whitespace and cut at a word boundary.
/// Optional colour field (David, 2026-12-30 — the Colours panel): absent/null/empty = not set
/// (None), a real value must be one hex colour, anything else is a readable refusal.
fn colour_opt(body: &Value, key: &str) -> AppResult<Option<String>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let v = s.trim();
            if v.is_empty() {
                return Ok(None);
            }
            if !crate::color_scheme::valid_hex(v) {
                return Err(AppError::UnprocessableEntity(format!(
                    "{} must be a colour like #1f2937, not \u{201c}{}\u{201d}.",
                    key.replace('_', " "),
                    v
                )));
            }
            Ok(Some(v.to_string()))
        }
        Some(_) => Err(AppError::BadRequest(format!(
            "{key} must be a colour like #1f2937"
        ))),
    }
}

/// Optional slider value (panel see-through 40..100, shadow 0..100).
fn slider_opt(body: &Value, key: &str, lo: i64, hi: i64) -> AppResult<Option<i16>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()));
            match n {
                Some(n) if (lo..=hi).contains(&n) => Ok(Some(n as i16)),
                _ => Err(AppError::UnprocessableEntity(format!(
                    "{} must be a whole number from {} to {}.",
                    key.replace('_', " "),
                    lo,
                    hi
                ))),
            }
        }
    }
}

/// The workspace's saved brand palette (tenant_settings key `brand_palette`): 2 or 3 hex colours.
pub(crate) async fn brand_palette_for(state: &AppState, tenant_id: Uuid) -> Vec<String> {
    let raw: Option<Value> = sqlx::query_scalar(
        "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'brand_palette'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    match raw {
        Some(Value::Array(a)) => a
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .filter(|h| crate::color_scheme::valid_hex(h))
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(|h| h.trim().to_string())
            .filter(|h| crate::color_scheme::valid_hex(h))
            .collect(),
        _ => Vec::new(),
    }
}

/// `GET /api/v1/kinetic/brand-palette` (David, 2026-12-30): the workspace's own 2-3 brand colours.
/// Saved once, then every card that does not opt out (ignore_palette) picks them up for the
/// colours the card itself has not set.
pub async fn get_brand_palette(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let palette = brand_palette_for(&state, tenant_id).await;
    Ok(Json(json!({ "palette": palette })))
}

pub async fn set_brand_palette(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let mut palette: Vec<String> = body["palette"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for h in &palette {
        if !crate::color_scheme::valid_hex(h) {
            return Err(AppError::UnprocessableEntity(format!(
                "Use brand colours like #1f2937, not \u{201c}{h}\u{201d}."
            )));
        }
    }
    palette.truncate(3);
    if !palette.is_empty() && palette.len() < 2 {
        return Err(AppError::UnprocessableEntity(
            "Use 2 or 3 brand colours.".to_string(),
        ));
    }
    save_brand_palette_for(&state, tenant_id, &palette)
        .await
        .map_err(AppError::Internal)?;
    Ok(Json(json!({ "ok": true, "palette": palette })))
}

/// Save the workspace's brand palette (tenant_settings key `brand_palette`). `palette` must
/// already be cleaned (2-3 hex colours, or empty to clear). Shared by the console route and the
/// Kinetic 2 editor's `save_brand_palette` host hook — one writer for the one setting.
pub(crate) async fn save_brand_palette_for(
    state: &AppState,
    tenant_id: Uuid,
    palette: &[String],
) -> Result<(), String> {
    let value = json!(palette);
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at) \
         VALUES ($1, $2, 'brand_palette', $3, NOW(), NOW()) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(&value)
    .execute(&state.pool)
    .await
    .map_err(|e| {
        tracing::error!("brand_palette save failed: {}", e);
        "Could not save your brand colours.".to_string()
    })?;
    Ok(())
}

/// `POST /api/v1/kinetic/palette-fill` — "Fill every part": derive every colour from 2-3 brand
/// colours (no save). Mirrors the public page's own maths so preview and saved card agree.
pub async fn palette_fill(
    _auth: AuthUser,
    State(_state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let palette: Vec<String> = body["palette"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|h| crate::color_scheme::valid_hex(h))
                .collect()
        })
        .unwrap_or_default();
    if palette.len() < 2 {
        return Err(AppError::UnprocessableEntity(
            "Use 2 or 3 brand colours.".to_string(),
        ));
    }
    let derived = crate::color_scheme::palette_fill_v1(&palette);
    Ok(Json(json!({ "colors": derived })))
}

fn meta_summary(raw: &str, max_chars: usize) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        return flat;
    }
    let mut out = String::new();
    for word in flat.split(' ') {
        let next = out.chars().count() + if out.is_empty() { 0 } else { 1 } + word.chars().count();
        if next > max_chars.saturating_sub(1) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        flat.chars()
            .take(max_chars.saturating_sub(1))
            .collect::<String>()
            + "…"
    } else {
        out.push('…');
        out
    }
}

// The scheme://host of a canonical URL now lives in the crate (`kinetic_cards::render::origin_of`),
// beside the ONE share-image chain (`pick_share_image`) both renderers call — kanban t_d8d5aa4b.

/// The product domain every workspace's own address lives on (David, 2026-12-09 — kanban
/// t_25c4a0d0): `<label>.funnelswift.net` is the ONE front door a new account must choose at
/// onboarding before its first card can be published.
const PRODUCT_DOMAIN: &str = "funnelswift.net";

/// Labels on the product domain that belong to the FLEET, never to a workspace: the console, the
/// operator console, mail hosts, the API and the apex. None of these may ever be claimed, and a
/// request that arrives on one is not a card request. `normalize_subdomain` keeps the same names in
/// its RESERVED list — a claim can never create one, and this list keeps the resolver honest about
/// the ones that already exist in DNS.
const INFRA_LABELS: [&str; 12] = [
    "www", "app", "admin", "api", "inbox", "pmail", "mail", "email", "smtp", "status", "cdn",
    "help",
];

/// The workspace label in `<label>.funnelswift.net`, or `None` when the host is the apex, one of the
/// fleet's own names, another domain, or the label carries a dot (a sub-subdomain is not a workspace
/// address).
fn product_label(raw_host: &str) -> Option<String> {
    let host = clean_host(raw_host);
    let label = host.strip_suffix(&format!(".{PRODUCT_DOMAIN}"))?;
    if label.is_empty()
        || label.contains('.')
        || INFRA_LABELS.contains(&label)
        || !label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return None;
    }
    Some(label.to_string())
}

/// The full public host a workspace's chosen label serves on.
pub(crate) fn address_host(label: &str) -> String {
    format!("{}.{PRODUCT_DOMAIN}", label.trim().to_lowercase())
}

/// The path (+ query) a visitor asked for, spelled the way the DESTINATION host answers it: a card
/// reached through the legacy `/k/<slug>` spelling is sent on to the short `/<slug>` the card vhosts
/// serve with a 200, so a custom-domain hop never lands on a second redirect.
fn portable_path(path_and_query: &str) -> String {
    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, format!("?{q}")),
        None => (path_and_query, String::new()),
    };
    match path.strip_prefix("/k/") {
        Some(rest) if !rest.is_empty() && !rest.contains('/') => format!("/{rest}{query}"),
        _ => format!("{path}{query}"),
    }
}

/// Resolve canonical URL from Host header
/// kntcrd.com subdomain → https://{tenant}.kntcrd.com/k/{slug}
/// funnelswift.net → 301 redirect to kntcrd.com (never canonical)
/// custom domain → https://{domain}/k/{slug}
/// Resolve canonical URL from Host header with correct prefix
/// kntcrd.com subdomain → https://{tenant}.kntcrd.com/{prefix}/{slug}
/// funnelswift.net → redirect to kntcrd.com root
/// custom domain → https://{domain}/{prefix}/{slug}
///
/// THE CANONICAL MUST BE THE ADDRESS THAT ANSWERS 200 (kanban t_c4fcafa7). Measured 2026-11-28
/// on the live install: every card page emitted a canonical built on `/{prefix}/{slug}`, while
/// `sites/kntcrd.conf` and `sites/funnelswift-custom-domains.conf` both 301 that ONE spelling
/// (`location ~ ^/k/([A-Za-z0-9_-]+)/?$ { return 301 https://$host/$1$is_args$args; }`) onto the
/// short `/{slug}`. So a card at `https://c.zaarhub.com/david` said its canonical was
/// `https://c.zaarhub.com/k/david`, and that URL answered 301 — the self-referencing canonical
/// pointed at a redirect and never at itself. The short form is the 200 URL on every host that
/// serves a card, so it is now the canonical for the default (`k`) card type. The other five
/// prefixes (`/b/ /c/ /m/ /f/ /h/`) are NOT redirected by any vhost and already answer 200 at
/// their own address, so their canonical stays exactly what they serve.
///
/// A WORKSPACE'S OWN PRODUCT-DOMAIN ADDRESS IS NOT A SHELL (kanban t_25c4a0d0). `<label>.funnelswift.net`
/// now serves that workspace's card at `/` and `/<slug>` (`sites/funnelswift-address-hosts.conf`), so
/// it names itself exactly like a custom domain does. Only the fleet's own names on the product
/// domain — the apex, `www`, `app`, `admin`, … — stay shells whose canonical is the card domain.
fn resolve_canonical_url(host: &str, prefix: &str, slug: &str) -> String {
    let host_clean = host.split(':').next().unwrap_or(host).to_lowercase();
    // A funnelswift.net-family SHELL is the marketing page or the app console, never a card's own
    // home. A workspace's chosen address (`<label>.funnelswift.net`) IS a card home and names
    // itself. Every other host (a `*.kntcrd.com` subdomain, a claimed custom domain) is the card's
    // own home and names itself.
    let public_host = if host_clean == PRODUCT_DOMAIN
        || (host_clean.ends_with(&format!(".{PRODUCT_DOMAIN}"))
            && product_label(&host_clean).is_none())
    {
        "kntcrd.com".to_string()
    } else {
        host_clean
    };
    if prefix == "k" {
        format!("https://{}/{}", public_host, slug)
    } else {
        format!("https://{}/{}/{}", public_host, prefix, slug)
    }
}

/// The `Location` a renamed card's retired address answers with — the card's CURRENT address, in
/// the spelling that answers 200 on that host (kanban t_c4fcafa7).
///
/// 302, never 301: a retired address may be claimed by a different card later, so a browser must
/// ask again rather than cache the hop for ever (the caller keeps that status).
///
/// The short form is the 200 address on every card vhost, so a retired address there used to cost
/// TWO hops — `c.zaarhub.com/david-giraudy` answered `302 /k/david`, and `/k/david` then answered
/// `301 /david` (measured 2026-11-28). The intermediate hop is now gone. The funnelswift.net
/// shells are the exception the measurement found: `funnelswift.net/<slug>` is a 404 and only
/// `/k/<slug>` is proxied to the app, so those hosts keep the prefixed target — there the
/// prefixed URL is itself the 200 answer, not a hop.
fn retired_address_target(host: &str, prefix: &str, target: &str) -> String {
    let host_clean = host.split(':').next().unwrap_or(host).to_lowercase();
    if prefix == "k" && !host_clean.ends_with("funnelswift.net") {
        format!("/{}", target)
    } else {
        format!("/{}/{}", prefix, target)
    }
}

/// The username a workspace claimed — its `subdomain` setting, which since David's username model
/// (2026-12-30) is the label of `kntcrd.com/<username>` and the subfolder every card nests under.
pub(crate) async fn tenant_username(state: &AppState, tenant_id: uuid::Uuid) -> Option<String> {
    live_subdomain(state, tenant_id)
        .await
        .filter(|s| !s.is_empty())
}

/// The workspace that owns `username`, resolved through the SAME lookup a `<username>.funnelswift.net`
/// host uses (`host_claim`), so a username renamed in the last 12 months still finds its owner (the
/// alias table) and the caller can redirect to the live one. Returns `(tenant_id, live_username)`.
pub(crate) async fn username_tenant(
    state: &AppState,
    username: &str,
) -> Option<(uuid::Uuid, String)> {
    let u = username.trim().to_lowercase();
    if u.is_empty() {
        return None;
    }
    let (tid, claimed) = host_claim(state, &address_host(&u)).await?;
    let live = live_subdomain(state, tid)
        .await
        .unwrap_or_else(|| claimed.to_lowercase());
    Some((tid, live))
}

/// The workspace's HOME CARD — the page `kntcrd.com/<username>` sends a visitor to. The owner's
/// pick (`tenant_settings.home_card_id`) when it still names an active card of the workspace,
/// otherwise the workspace's FIRST card (oldest active) — David's default.
pub(crate) async fn home_card_slug(state: &AppState, tenant_id: uuid::Uuid) -> Option<String> {
    if let Some(slug) = sqlx::query_scalar::<_, String>(
        "SELECT c.slug FROM tenant_settings ts JOIN kinetic_cards c \
           ON c.tenant_id = ts.tenant_id AND c.id::text = COALESCE(ts.value #>> '{}', '') \
         WHERE ts.tenant_id = $1 AND ts.key = 'home_card_id' AND c.is_active LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
    {
        return Some(slug);
    }
    sqlx::query_scalar::<_, String>(
        "SELECT slug FROM kinetic_cards WHERE tenant_id = $1 AND is_active \
         ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
}

/// Is this host one of the FunnelSwift product domains (where cards live under kntcrd.com/<username>)
/// rather than a workspace's verified custom domain (which keeps its own /<slug> address)?
fn is_product_card_host(host: &str) -> bool {
    let h = host.split(':').next().unwrap_or(host).trim().to_lowercase();
    h == "kntcrd.com"
        || h.ends_with(".kntcrd.com")
        || h == PRODUCT_DOMAIN
        || h.ends_with(&format!(".{PRODUCT_DOMAIN}"))
}

/// A card's canonical address on the username model (David, 2026-12-30): on the product domains
/// every card names `https://kntcrd.com/<username>/<slug>`; a verified custom domain is unchanged
/// (`https://<domain>/<slug>`); a workspace with no username yet keeps the old spelling.
fn canonical_with_username(host: &str, prefix: &str, slug: &str, username: Option<&str>) -> String {
    match username.filter(|u| !u.is_empty()) {
        Some(u) if is_product_card_host(host) => format!("https://kntcrd.com/{u}/{slug}"),
        _ => resolve_canonical_url(host, prefix, slug),
    }
}

/// A redirect the edge must not cache for hours (the home card can change at any time).
fn redirect_no_store(status: StatusCode, location: &str) -> axum::response::Response {
    let mut resp = axum::response::Response::builder()
        .status(status)
        .header(axum::http::header::LOCATION, location)
        .body(axum::body::Body::empty())
        .unwrap_or_else(|_| axum::response::Response::new(axum::body::Body::empty()));
    resp.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    resp
}

/// The card a tenant's OWN address must show when a visitor asks for its ROOT.
///
/// A `*.kntcrd.com` subdomain and a workspace's custom domain are the tenant's own front door,
/// and `sites/kntcrd.conf` documents exactly that ("Wildcard subdomains → the FunnelSwift
/// backend, which renders the tenant's card"). Before this, `GET /` answered the service line
/// (`{"service":"funnelswift","status":"ok"}`) on EVERY host: measured live 2026-11-21,
/// `https://zaarhub.kntcrd.com/` returned 39 bytes of JSON while the same card answered 200 at
/// `/k/zaarhub`, so a customer who shares the bare address their settings page gave them shows
/// their audience a machine payload instead of their card. The panel's own preview link builds
/// `/k/<slug>`, which is why it never caught this.
///
/// Only a host a TENANT has claimed resolves. The fleet's own names (`funnelswift.net`,
/// `app.`/`admin.`/`www.`), any bare IP or `localhost`, and every unclaimed host keep the service
/// line untouched, so the uptime watchdog and the health route behave exactly as before.
pub async fn card_for_host(state: &AppState, raw_host: &str) -> Option<String> {
    let (tenant_id, claimed) = host_claim(state, raw_host).await?;
    // The card whose own address matches the claimed name wins (a subdomain is named after its
    // card); otherwise the workspace's newest active card is what its front door stands for.
    sqlx::query_scalar(
        "SELECT slug FROM kinetic_cards \
         WHERE tenant_id = $1 AND is_active \
         ORDER BY (lower(slug) = $2) DESC, created_at DESC LIMIT 1",
    )
    .bind(tenant_id)
    .bind(&claimed)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
}

/// A request host reduced to the shape a CLAIM is stored in: no port, no trailing dot, lower case.
fn clean_host(raw_host: &str) -> String {
    raw_host
        .split(',')
        .next()
        .unwrap_or(raw_host)
        .split(':')
        .next()
        .unwrap_or(raw_host)
        .trim()
        .trim_end_matches('.')
        .to_lowercase()
}

/// The workspace (tenant) that has CLAIMED a host, plus the name it claimed under.
///
/// ONE owner for this rule. The card page, the vCard download, the lead form and the password
/// unlock all turn a Host into the same workspace through here, so a branded domain can never
/// answer one business's card on another business's page (kanban t_89f6de9c).
///
/// `None` means the host is not a claimed name: the fleet's own names (`funnelswift.net` and its
/// subdomains), `kntcrd.com` itself and `www.kntcrd.com`, any bare IP or `localhost`, and every
/// host no tenant has claimed. Those keep resolving account-wide, exactly as before.
///
/// `pub(crate)`: the FUNNEL page and its submit arm (kanban t_c50db970) turn the same Host into the
/// same workspace through here, so the rule is one function for every public surface and cannot
/// drift between them.
pub(crate) async fn host_claim(state: &AppState, raw_host: &str) -> Option<(uuid::Uuid, String)> {
    let host = clean_host(raw_host);
    if host.is_empty()
        || host == "localhost"
        || host.parse::<std::net::IpAddr>().is_ok()
        || host == PRODUCT_DOMAIN
    {
        return None;
    }
    // A WORKSPACE'S OWN ADDRESS ON THE PRODUCT DOMAIN (David, 2026-12-09 — kanban t_25c4a0d0):
    // `<label>.funnelswift.net`, where `label` is the address the account chose at onboarding.
    // The live setting answers first; a RETIRED address (a rename inside the last 12 months) still
    // resolves to its workspace so the visitor can be redirected to the address that is live now.
    if let Some(label) = product_label(&host) {
        if let Ok(Some(row)) = sqlx::query_as::<_, (uuid::Uuid, String)>(
            "SELECT tenant_id, lower(value #>> '{}') FROM tenant_settings \
             WHERE key = 'subdomain' AND lower(value #>> '{}') = $1 LIMIT 1",
        )
        .bind(&label)
        .fetch_optional(&state.pool)
        .await
        {
            return Some(row);
        }
        return sqlx::query_as::<_, (uuid::Uuid, String)>(
            "SELECT tenant_id, host FROM tenant_address_aliases \
             WHERE host = $1 AND kind = 'subdomain' AND expires_at > now() LIMIT 1",
        )
        .bind(&host)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten()
        .map(|(tenant_id, _)| (tenant_id, label));
    }
    // Every other funnelswift.net host is the fleet's own (apex, www/app/admin/mail…) — never a
    // workspace's card home.
    if host.ends_with(&format!(".{PRODUCT_DOMAIN}")) {
        return None;
    }
    match host.strip_suffix(".kntcrd.com") {
        Some(sub) if !sub.is_empty() && sub != "www" => sqlx::query_as(
            "SELECT tenant_id, lower(value #>> '{}') FROM tenant_settings \
             WHERE key = 'subdomain' AND lower(value #>> '{}') = $1 LIMIT 1",
        )
        .bind(sub)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten(),
        Some(_) => None,
        None => sqlx::query_as(
            // A DOMAIN IS A CLAIM ONLY ONCE IT IS PROVEN (2026-12-11). This arm used to match any
            // stored custom_domain, verified or not, so a half-finished setup (DNS pointed here, no
            // proof yet) served the workspace's cards on a domain nobody had confirmed. Verification
            // gates the redirect in `verified_custom_domain` but not the content itself — that is the
            // hole this closes: pending/unverified hosts now resolve to no tenant and 404.
            "SELECT ts.tenant_id, lower(ts.value #>> '{}') FROM tenant_settings ts \
             WHERE ts.key = 'custom_domain' \
               AND (lower(ts.value #>> '{}') = $1 OR lower(ts.value #>> '{}') = $2) \
               AND EXISTS (SELECT 1 FROM tenant_settings s WHERE s.tenant_id = ts.tenant_id \
                             AND s.key = 'custom_domain_status' \
                             AND lower(s.value #>> '{}') = 'verified') LIMIT 1",
        )
        .bind(&host)
        .bind(format!("www.{host}"))
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten(),
    }
}

/// The address a workspace has LIVE on the product domain right now (`tenant_settings.subdomain`).
pub(crate) async fn live_subdomain(state: &AppState, tenant_id: uuid::Uuid) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'subdomain' AND COALESCE(value #>> '{}', '') <> ''",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
}

/// The workspace's custom domain AS THE APPLICABLE CLAIM SEES IT: `Some(host)` only when the domain
/// is stored AND the workspace has proved it points here (`custom_domain_status = 'verified'`).
pub(crate) async fn verified_custom_domain(
    state: &AppState,
    tenant_id: uuid::Uuid,
) -> Option<String> {
    let status: Option<String> = sqlx::query_scalar::<_, String>(
        "SELECT value #>> '{}' FROM tenant_settings WHERE tenant_id = $1 AND key = 'custom_domain_status'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    if status.as_deref() != Some("verified") {
        return None;
    }
    sqlx::query_scalar::<_, String>(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'custom_domain' AND COALESCE(value #>> '{}', '') <> ''",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
}

/// WHERE A PRODUCT-DOMAIN VISITOR SHOULD BE SENT INSTEAD (kanban t_25c4a0d0). One rule, one owner:
///
///   * a RETIRED address (`<old-label>.funnelswift.net`, kept 12 months after a rename) → the
///     workspace's live address, 302 while the alias lasts;
///   * a LIVE address whose workspace has a VERIFIED custom domain → that custom domain, 301, the
///     same path.
///
/// `None` means "serve this request here". Anything that is not a workspace address on the product
/// domain (the console, mail hosts, a custom domain's own traffic, every other fleet host) is never
/// redirected by this function, so the rule cannot bounce a card off its own canonical host.
pub(crate) async fn account_redirect(
    state: &AppState,
    raw_host: &str,
    path_and_query: &str,
) -> Option<(axum::http::StatusCode, String)> {
    let host = clean_host(raw_host);
    let label = product_label(&host)?;
    let (tenant_id, _) = host_claim(state, &host).await?;
    let live = live_subdomain(state, tenant_id).await;
    match live {
        Some(current) if current != label => {
            // A retired address: 302 (temporary by definition) onto the address that answers now.
            Some((
                axum::http::StatusCode::MOVED_PERMANENTLY,
                format!(
                    "https://{}{}",
                    address_host(&current),
                    portable_path(path_and_query)
                ),
            ))
        }
        _ => verified_custom_domain(state, tenant_id)
            .await
            .map(|domain| {
                (
                    axum::http::StatusCode::MOVED_PERMANENTLY,
                    format!("https://{}{}", domain, portable_path(path_and_query)),
                )
            }),
    }
}

/// The workspace a PUBLIC card request is scoped to, or `None` when the request is not on a
/// claimed name (then the address resolves account-wide, as every card link printed before
/// t_89f6de9c expects).
///
/// The card vhosts forward the visitor's name in `Host`; the `funnelswift.net` vhost proxies with
/// `Host localhost` and the public name in `x-forwarded-host`, which is therefore consulted
/// second. Preference only: the lookup below still falls back, it just cannot be steered by a
/// header into serving a DIFFERENT workspace's card than the one a host resolves to.
///
/// `pub(crate)` for the same reason as [`host_claim`]: the funnel page and its submit arm scope a
/// public request through this one function (kanban t_c50db970).
pub(crate) async fn request_scope(
    state: &AppState,
    host: &str,
    headers: &axum::http::HeaderMap,
) -> Option<uuid::Uuid> {
    if let Some((tenant_id, _)) = host_claim(state, host).await {
        return Some(tenant_id);
    }
    let forwarded = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .map(clean_host)
        .filter(|h| !h.is_empty())?;
    host_claim(state, &forwarded).await.map(|(t, _)| t)
}

/// The "surface" the badge's second line names (ARCHITECTURE 4.18). It follows the CARD'S OWN
/// TYPE (`template_type`), not the URL prefix: a card's canonical address is its bare slug
/// (`c.<domain>/<slug>`), which carries no `/b/` `/c/` `/m/` segment, so a prefix-keyed badge
/// said "Kinetic Card" on every bio link and business card opened at its real link (David,
/// 2026-12-28: "claim whatever it was on"). An unknown/absent type reads as the default card.
fn surface_for_card_type(template_type: &str) -> &'static str {
    match crate::card_types::canonical(template_type).unwrap_or(template_type) {
        "bio_link" => "Bio Link",
        "business_card" => "Digital Business Card",
        "mini_page" => "Micro Page",
        _ => "Kinetic Card",
    }
}

/// The two-line powered-by badge (ARCHITECTURE 4.18). Line 1 "Powered by FunnelSwift", line 2
/// "Claim your own <surface>" derived from the route prefix; the whole badge links to the signup
/// page. The full sentence and the markup are built HERE — one function per concern — so a template
/// never hardcodes a surface string and the `/k /b /c /m` prefixes cannot drift. `url` already
/// carries the workspace's `?ref=` affiliate code when one is set.
fn branding_badge_html(surface: &str, url: &str) -> String {
    format!(
        "<a href='{}' class='branding-badge'><span class='branding-powered'>Powered by FunnelSwift</span><span class='branding-cta'>Claim your own {}</span></a>",
        html_escape(url),
        surface,
    )
}

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::templates::html_escape;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct CardQuery {
    pub page: Option<i32>,
    pub per_page: Option<i32>,
    pub type_: Option<String>,
}

/// The card's six social URL columns, in a FIXED order.
///
/// kanban t_114b706b — measured 2026-09-26: the card editor has always sent all six on every save
/// (`linkedin_url … facebook_url`), `kinetic_cards` has all six columns, and **no statement bound
/// any of them** — `create_card`'s INSERT and `update_card`'s SET list both omitted them, and
/// `list_cards` did not even SELECT them. Every social link an owner typed was silently dropped on
/// the way in and could never be read back. `render_card` had a waiting `{social_html}` slot and
/// the `.socials`/`.s-icon` CSS, so the only missing pieces were the writers and the SELECT.
const SOCIAL_COLUMNS: [(&str, &str); 6] = [
    ("linkedin_url", "LinkedIn"),
    ("twitter_url", "X"),
    ("instagram_url", "Instagram"),
    ("tiktok_url", "TikTok"),
    ("youtube_url", "YouTube"),
    ("facebook_url", "Facebook"),
];

/// The six social values a card body carries, in [`SOCIAL_COLUMNS`] order. An ABSENT key is
/// `None`: the UPDATE statements bind them through `COALESCE`, so a body that omits the key leaves
/// the stored value alone, while the editor's `""` (an emptied field) clears it, as it should.
fn social_column_values(body: &Value) -> Vec<Option<String>> {
    SOCIAL_COLUMNS
        .iter()
        .map(|(k, _)| {
            body.get(*k)
                .and_then(|v| v.as_str())
                .map(crate::security::lead_fields::strip_nul)
        })
        .collect()
}

/// The ONE key that carries `kinetic_cards.layout_blocks`, plus the documented legacy alias.
///
/// `create_card` and `update_card` used to read the block array out of `body["social_links"]`, so
/// the only way to put blocks on a card was to POST an array of *blocks* under a name that promises
/// social links — and nothing in any served shell ever sent that key (measured 0 hits across
/// `www/`, `www-app/`, `www-admin/`), which is why the five live `lead_form` cards got their blocks
/// from outside the product. The honest key is `layout_blocks`; `social_links` is still ACCEPTED as
/// a legacy alias when it is an array (so an existing API client that used it keeps working), and
/// the real social links are the six `*_url` columns above. Both write routes share this function so
/// they cannot drift apart again.
///
/// Returns `None` when the body carries neither key (leave the column alone / take the default).
///
/// kanban t_47d24788 — `blocks` is ACCEPTED too, and it is the name an agent reaches for first: the
/// preview route in this file has always called the same array `blocks` (`PreviewBlocksBody`), so a
/// client that read this product's own JSON had two spellings to choose from and the one it did not
/// pick was dropped in silence. Measured live 2026-11-28 through the MCP door: `create_page
/// {title, blocks: [...]}` answered 201 with `blocks: 0`, while the same array under `layout_blocks`
/// was stored. Precedence is the honest key first, then the plain name, then the legacy alias.
fn blocks_from_body(body: &Value) -> Option<Value> {
    if let Some(v) = body.get("layout_blocks") {
        // An explicit `null` means "not supplied", like an absent key: `[]` is how a client CLEARS
        // every block, and binding a JSON null into the jsonb column would store the literal
        // `null` there instead of leaving it alone.
        return (!v.is_null()).then(|| v.clone());
    }
    if let Some(v) = body.get("blocks") {
        return (!v.is_null()).then(|| v.clone());
    }
    match body.get("social_links") {
        Some(v) if v.is_array() => Some(v.clone()),
        _ => None,
    }
}

pub async fn list_cards(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(_q): Query<CardQuery>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let rows = sqlx::query(
        "SELECT id, tenant_id, user_id, title, slug, bio, bg_color, accent_color, text_color, button_bg_color, button_text_color, scheme, base_color, gradient_type, gradient_from, gradient_to, pattern, motion, template_type, tagline, meta_description, seo_title, seo_description, seo_image, seo_noindex, seo_keywords, avatar_url, layout_blocks, theme, video_provider, video_id, is_active, consent_required, age_gate_type, age_gate_message, consent_decline_redirect, cookie_banner_enabled, cookie_banner_privacy_url, linkedin_url, twitter_url, instagram_url, tiktok_url, youtube_url, facebook_url, header_code, footer_code, body_code, reward_campaign_slug, reward_campaign_name, created_at, updated_at, ada_toolbar, ada_badge, ada_scan, glow_a, glow_b, button_2_color, border_color, panel_opacity, shadow, ignore_palette, layout_version FROM kinetic_cards WHERE tenant_id = $1 ORDER BY created_at DESC"
    ).bind(tenant_id).fetch_all(&state.pool).await?;
    use sqlx::Row;
    // The username model (David, 2026-12-30): every card's public address is
    // kntcrd.com/<username>/<slug> once the workspace has claimed a username, and the HOME CARD
    // (kntcrd.com/<username>) is marked so the console's list can show and pick it.
    let username = tenant_username(&state, tenant_id).await.unwrap_or_default();
    let home_slug = home_card_slug(&state, tenant_id).await;
    let cards: Vec<Value> = rows.iter().map(|r| {
        let slug = r.try_get::<String, _>("slug").unwrap_or_default();
        json!({
        "id": r.try_get::<Uuid, _>("id").unwrap_or_default().to_string(),
        "title": r.try_get::<String, _>("title").unwrap_or_default(),
        "slug": slug,
        "url": if username.is_empty() { format!("https://kntcrd.com/{slug}") } else { format!("https://kntcrd.com/{username}/{slug}") },
        "is_home": home_slug.as_deref() == Some(slug.as_str()),
        "bio": r.try_get::<Option<String>, _>("bio").unwrap_or_default(),
        "bg_color": r.try_get::<Option<String>, _>("bg_color").unwrap_or_default(),
        "accent_color": r.try_get::<Option<String>, _>("accent_color").unwrap_or_default(),
        "text_color": r.try_get::<Option<String>, _>("text_color").unwrap_or_default(),
        "button_bg_color": r.try_get::<Option<String>, _>("button_bg_color").unwrap_or_default(),
        "button_text_color": r.try_get::<Option<String>, _>("button_text_color").unwrap_or_default(),
        "scheme": r.try_get::<Option<String>, _>("scheme").unwrap_or_default(),
        "base_color": r.try_get::<Option<String>, _>("base_color").unwrap_or_default(),
        "gradient_type": r.try_get::<Option<String>, _>("gradient_type").unwrap_or_default(),
        "gradient_from": r.try_get::<Option<String>, _>("gradient_from").unwrap_or_default(),
        "gradient_to": r.try_get::<Option<String>, _>("gradient_to").unwrap_or_default(),
        "pattern": r.try_get::<Option<String>, _>("pattern").unwrap_or_default(),
        // The editor's Motion select prefills from this (kanban t_c0327f61). NOT NULL with a
        // default in the schema, but read as Option so a pre-migration row can never blank the page.
        "motion": r
            .try_get::<Option<String>, _>("motion")
            .unwrap_or_default()
            .unwrap_or_else(|| "subtle".to_string()),
        "template_type": r.try_get::<Option<String>, _>("template_type").unwrap_or_default(),
        "tagline": r.try_get::<Option<String>, _>("tagline").unwrap_or_default(),
        "meta_description": r.try_get::<Option<String>, _>("meta_description").unwrap_or_default(),
        // Per-page SEO (kanban t_c2b6713d). Every field defaults to null/empty so an untouched
        // card still falls back to its own content at render; the editor prefills the Search tab
        // from these and they are the page's OWN tags, never another page's.
        "seo_title": r.try_get::<Option<String>, _>("seo_title").unwrap_or_default(),
        "seo_description": r.try_get::<Option<String>, _>("seo_description").unwrap_or_default(),
        "seo_image": r.try_get::<Option<String>, _>("seo_image").unwrap_or_default(),
        "seo_noindex": r.try_get::<bool, _>("seo_noindex").unwrap_or(false),
        "seo_keywords": r.try_get::<Option<String>, _>("seo_keywords").unwrap_or_default(),
        "avatar_url": r.try_get::<Option<String>, _>("avatar_url").unwrap_or_default(),
        "layout_blocks": r.try_get::<Option<Value>, _>("layout_blocks").unwrap_or_default(),
        // WHETHER THE PAGE IS PUBLIC (kanban t_c9f67241). `is_active` was SELECTed here but never
        // published, so `GET /kinetic/cards` had no way to show an OFF-LINE card: only the MCP
        // `list_pages` layer surfaced it, and the archive was invisible in the console that owns it.
        // NOT NULL DEFAULT true in the schema, so a plain bool is right here.
        "is_active": r.try_get::<bool, _>("is_active").unwrap_or(true),
        // The editor's Social tab prefills from these six; before t_114b706b they were not even
        // SELECTed here, so an owner could never see (or keep) a link they had typed.
        "linkedin_url": r.try_get::<Option<String>, _>("linkedin_url").unwrap_or_default(),
        "twitter_url": r.try_get::<Option<String>, _>("twitter_url").unwrap_or_default(),
        "instagram_url": r.try_get::<Option<String>, _>("instagram_url").unwrap_or_default(),
        "tiktok_url": r.try_get::<Option<String>, _>("tiktok_url").unwrap_or_default(),
        "youtube_url": r.try_get::<Option<String>, _>("youtube_url").unwrap_or_default(),
        "facebook_url": r.try_get::<Option<String>, _>("facebook_url").unwrap_or_default(),
        // Custom code (header / footer / body) — the editor's Custom code tab prefills from these.
        // Nullable and stored verbatim (scripts allowed); the RENDER gates them (plan + verified
        // custom domain + iframe sandbox), not the read. kanban t_7c3a96d3.
        "header_code": r.try_get::<Option<String>, _>("header_code").unwrap_or_default(),
        "footer_code": r.try_get::<Option<String>, _>("footer_code").unwrap_or_default(),
        "body_code": r.try_get::<Option<String>, _>("body_code").unwrap_or_default(),
        // "Claim reward" (David): the ONE IncentiveSwift campaign the owner picked for this card,
        // so the editor's Info-tab dropdown prefills on reopen instead of always showing "None".
        "reward_campaign_slug": r.try_get::<Option<String>, _>("reward_campaign_slug").unwrap_or_default(),
        "reward_campaign_name": r.try_get::<Option<String>, _>("reward_campaign_name").unwrap_or_default(),
        "theme": r.try_get::<Option<String>, _>("theme").unwrap_or_default(),
        "video_provider": r.try_get::<Option<String>, _>("video_provider").unwrap_or_default(),
        "video_id": r.try_get::<Option<String>, _>("video_id").unwrap_or_default(),
        // No `is_template` / `template_category` / `category` keys here: no FunnelSwift table has
        // ever had those columns (fleet census t_d488ea25 / t_4297932d), so the three keys this
        // payload used to publish were a constant false/null/null that no served consumer reads.
        // Do not re-add them without a column + migration — that is a product decision, not a read fix.
        // Consent / age gate half of `has_card_gating` — the editor prefills its
        // controls from these, and they are what the renderer acts on.
        "consent_required": r.try_get::<Option<bool>, _>("consent_required").unwrap_or(None).unwrap_or(false),
        "age_gate_type": r.try_get::<Option<String>, _>("age_gate_type").unwrap_or(None),
        "age_gate_message": r.try_get::<Option<String>, _>("age_gate_message").unwrap_or(None),
        "consent_decline_redirect": r.try_get::<Option<String>, _>("consent_decline_redirect").unwrap_or(None),
        // Per-card cookie banner (kanban t_8ed82814) — the editor prefills its toggle + privacy
        // link from these. NOT plan-gated: a consent banner is a compliance basic, not a premium.
        "cookie_banner_enabled": r.try_get::<Option<bool>, _>("cookie_banner_enabled").unwrap_or(None).unwrap_or(false),
        "cookie_banner_privacy_url": r.try_get::<Option<String>, _>("cookie_banner_privacy_url").unwrap_or(None),
        // ADASwift accessibility integration (2026-12-30): the per-page toolbar/badge switches and
        // the latest scan snapshot (the editor reads the snapshot to show the check's outcome).
        "ada_toolbar": r.try_get::<Option<bool>, _>("ada_toolbar").unwrap_or(None).unwrap_or(false),
        "ada_badge": r.try_get::<Option<bool>, _>("ada_badge").unwrap_or(None).unwrap_or(false),
        "ada_scan": r.try_get::<Option<Value>, _>("ada_scan").unwrap_or(None),
        // Colour controls (David 2026-12-30): glow colours, button fade, outline, panel see-through
        // (40..100), shadow (0..100) and the per-card palette opt-out. NULL = not set.
        "glow_a": r.try_get::<Option<String>, _>("glow_a").unwrap_or(None),
        "glow_b": r.try_get::<Option<String>, _>("glow_b").unwrap_or(None),
        "button_2_color": r.try_get::<Option<String>, _>("button_2_color").unwrap_or(None),
        "border_color": r.try_get::<Option<String>, _>("border_color").unwrap_or(None),
        "panel_opacity": r.try_get::<Option<i16>, _>("panel_opacity").unwrap_or(None),
        "shadow": r.try_get::<Option<i16>, _>("shadow").unwrap_or(None),
        "ignore_palette": r.try_get::<Option<bool>, _>("ignore_palette").unwrap_or(None).unwrap_or(false),
        // Kinetic 2 (kanban t_c491ba07): which generation this card is. `layout_version >= 2`
        // means it carries `content_v2` and is edited on the Kinetic 2 template editor screen
        // (/app#kinetic2); 1 means the classic layout_blocks card on My Cards.
        "layout_version": r.try_get::<Option<i16>, _>("layout_version").unwrap_or(None).unwrap_or(1),
        "is_v2": r.try_get::<Option<i16>, _>("layout_version").unwrap_or(None).unwrap_or(1) >= 2,
        "created_at": r
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .map(|t| t.to_rfc3339())
            .unwrap_or_default(),
        "updated_at": r
            .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")
            .map(|t| t.to_rfc3339())
            .unwrap_or_default()
    })}).collect();
    Ok(Json(json!({"cards": cards})))
}

/// A card's public address, reduced to the ONE shape `GET /k/:slug` can route to.
///
/// The address is a SINGLE path segment (`api_router.rs` mounts `GET /k/:slug`), and
/// `kinetic_cards.slug` is UNIQUE — so a slug carrying a slash, a space or an upper-case letter
/// cannot be reached by the link the editor prints, and a duplicate is a database refusal rather
/// than a product answer. Both were reachable from the card editor's own Slug field (measured live
/// 2026-11-16: a taken address answered `500 Database error`, and `My Card/2026` was stored
/// verbatim, leaving the page reachable only by a percent-encoded URL). ONE normaliser, applied by
/// BOTH the create and the update arm, so an address is never stored in a shape the route cannot
/// serve.
pub(crate) fn normalise_card_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let cleaned = out.trim_matches('-');
    let capped: String = cleaned.chars().take(50).collect();
    capped.trim_end_matches('-').to_string()
}

pub async fn create_card(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    check_card_text(&body)?;
    // AN ACCOUNT HAS AN ADDRESS BEFORE IT HAS A PUBLIC CARD (David, 2026-12-09 — kanban t_25c4a0d0).
    // The editor is the account's workbench, so a card can still be BUILT without an address — but a
    // card created before one is chosen is stored as a DRAFT (`is_active = false`): nothing public
    // exists at an address the account does not own yet, and the response says exactly that in one
    // sentence rather than pretending the page is live.
    let publish_ready = live_subdomain(&state, tenant_id).await.is_some();
    let id = Uuid::new_v4();
    // A card needs a TITLE. This defaulted a missing one to "New Card", so an empty body minted a
    // real card (measured live 2026-10-28: `POST /api/v1/kinetic/cards {}` -> 201, row "New Card",
    // a live page at /k/<slug>), exactly like the funnel create. The editor already refuses a blank
    // title; refuse here too instead of inventing a customer's page.
    let title = body["title"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| AppError::BadRequest("A card needs a title".into()))?;
    let id_str = id.to_string();
    // A card's public address is /k/<slug> and `kinetic_cards.slug` is UNIQUE, so a slug the client
    // sends can already be taken: the editor derives it from the card title, so a SECOND card titled
    // "My Links" sent `my-links` again and the INSERT answered 500 "duplicate key value violates
    // unique constraint \"kinetic_cards_slug_key\"" (measured live 2026-11-15 11:20 UTC). The customer
    // was building their own page and got "Internal Server Error" for a name the editor picked for
    // them, with no way to correct it from the panel. Reserve a FREE slug here instead — the requested
    // one when it is free, else `-2`, `-3`, … bounded, and `-<id8>` last (the id is unique, so that arm
    // cannot lose). The UNIQUE index still decides any race; that refusal is answered below as a 400
    // with a sentence, never a 500.
    let requested = normalise_card_slug(
        body["slug"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id_str[..8]),
    );
    // 41 leaves room for the `-<id8>` last resort below (41 + 1 + 8 = 50, the column's width).
    let requested: String = requested.chars().take(41).collect();
    let requested = if requested.chars().count() < 3 {
        id_str[..8].to_string()
    } else {
        requested
    };
    let mut slug = requested.clone();
    // THE RESERVATION ARM RECOGNISES THE SAME PRESS TOO (measured live 2026-11-17, after the
    // duplicate-key arm below was already retried). The second card in that measurement was not
    // created by the UNIQUE race at all: a press that arrived a few milliseconds AFTER the winner
    // committed found the address taken by the reservation read below and simply reserved the next
    // free one — so one customer intent minted `race-card` and `race-card-2`, on a plan whose whole
    // allowance is one card. The documented rule is that a double press of Create is ONE card; apply
    // it here as well, and only inside a short window: a card of THIS workspace with the SAME title
    // holding the address, created in the last two minutes, is the same press arriving twice and the
    // existing row is answered. A holder older than that, or another title's, keeps the old
    // behaviour — reserve the next free address and create the card the customer asked for, so a
    // genuine second card with a repeated title is never refused. A holder in ANOTHER workspace no
    // longer matters at all (t_89f6de9c): addresses are unique per workspace, so the same
    // `/k/<slug>` may exist in two workspaces and neither shadows the other.
    let mut same_press: Option<(Uuid, String)> = None;
    for attempt in 1..=20u32 {
        let holder: Option<(Uuid, Uuid, String, Option<f64>)> = sqlx::query_as(
            "SELECT id, tenant_id, title, EXTRACT(EPOCH FROM (now() - created_at))::float8 \
               FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2",
        )
        .bind(&slug)
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?;
        match holder {
            None => break,
            Some((held_id, held_tenant, held_title, age_s)) => {
                let same = held_tenant == tenant_id
                    && held_title == title
                    && age_s.map(|a| a <= 120.0).unwrap_or(false);
                if same {
                    same_press = Some((held_id, slug.clone()));
                    break;
                }
            }
        }
        slug = if attempt == 20 {
            format!("{requested}-{}", &id_str[..8])
        } else {
            format!("{requested}-{}", attempt + 1)
        };
    }
    if let Some((existing_id, existing_slug)) = same_press {
        return Ok((
            StatusCode::OK,
            Json(json!({
                "id": existing_id,
                "slug": existing_slug,
                "message": "Card already created",
                "duplicate": true
            })),
        ));
    }
    // kanban t_20261117-kinetic-doublepress — THE PLAN LIMIT IS CHECKED *AFTER* THE SAME-PRESS ARM.
    // It used to run first (right after `check_card_text`), so on a plan whose whole allowance is one
    // card a double press of Create answered **402 `Cards limit reached (1/1). Upgrade to increase your
    // limit.`** for the card the customer had just made — an upgrade nag, which is exactly what the
    // arm above exists to prevent. Measured live 2026-11-17: two identical POSTs (same title, same
    // slug, the shape the editor sends) on Kinetic Free answered 201 then 402, while the same-press
    // arm below never got to run. A genuinely DIFFERENT card still hits this gate and is refused in
    // plan words (same probe: a second title on the one-card plan answers 402), so the allowance is
    // unchanged — only the repeat of a press that already landed is now recognised as itself.
    crate::features::enforce_feature_limit(&state, tenant_id, "max_cards", "Cards").await?;
    // A control character in a FREE-TEXT value is invisible and unstorable: a NUL fails the whole
    // statement (`invalid byte sequence for encoding "UTF8": 0x00`) and a NUL inside `layout_blocks`
    // fails the jsonb cast. Measured live 2026-11-26: PUT a card with U+0000 in bio / tagline /
    // meta_description / layout_blocks answered 500 `{"error":"Database error"}` and the edit was
    // lost. Same house split as the rest of the app: free text is scrubbed and everything typed
    // survives; the visible `title`/`slug` are refused by `check_card_text` and name the field.
    let bio = crate::security::lead_fields::strip_nul(body["bio"].as_str().unwrap_or(""));
    let bg_color = body["bg_color"].as_str().unwrap_or("#0f172a");
    let accent_color = body["accent_color"].as_str().unwrap_or("#6366f1");
    let text_color = body["text_color"].as_str().unwrap_or("#ffffff");
    // kanban t_47d24788 — TWO SPELLINGS OF ONE COLOUMN PAIR, and the one the EDITOR sends was the
    // one nobody read. This route filled `button_bg_color` from `sub_color` and `button_text_color`
    // from `btn_color`; the card editor (`www-app/index.html`) sends `button_bg_color` /
    // `button_text_color` and has never sent `sub_color`/`btn_color` (0 occurrences), so every
    // colour a customer picked for their buttons was dropped in silence. The honest names win now;
    // the old ones stay as a fallback so an existing API client keeps working, and the defaults are
    // unchanged so a card that sends neither looks exactly as it did.
    let button_bg_color = body["button_bg_color"]
        .as_str()
        .or_else(|| body["sub_color"].as_str())
        .unwrap_or("#1e293b");
    let button_text_color = body["button_text_color"]
        .as_str()
        .or_else(|| body["btn_color"].as_str())
        .unwrap_or("#ffffff");
    let card_kind = body["type"].as_str().or(body["card_type"].as_str());
    // kanban t_747b4dd6 — ONE value space for `kinetic_cards.template_type`: the card TYPE, spelled
    // in the editor's underscore ids (`crate::card_types::CARD_TYPES`). The hyphenated card kinds
    // clients send in `type`/`card_type` ("bio-link") are ALIASES and are normalised here, so the
    // second vocabulary cannot reach the column again; an unknown value is stored unchanged.
    // Precedence is the one t_8151c83f established: an explicit `template_type` (what the editor's
    // Template Type select sends) wins, else the card kind the client sent, else the fallback.
    let template_type = crate::card_types::stored(body["template_type"].as_str(), card_kind);
    // A Micro Page is a plan-gated card type (has_mini_funnels). The gate reads the NORMALISED
    // value now: before t_747b4dd6 it compared the literal "mini_funnel", and the retired type now
    // folds into the canonical "mini_page" (kanban t_1175decc).
    if template_type == crate::card_types::MICRO_PAGE {
        crate::features::enforce_feature_flag(&state, tenant_id, "has_mini_funnels", "Micro Pages")
            .await?;
    }
    let tagline = crate::security::lead_fields::strip_nul(body["tagline"].as_str().unwrap_or(""));
    let meta_desc =
        crate::security::lead_fields::strip_nul(body["meta_description"].as_str().unwrap_or(""));
    let avatar = body["avatar_url"].as_str();
    // Per-page SEO (kanban t_c2b6713d): the page's OWN search title/description/share-image/noindex/
    // keywords, scrubbed like every other free-text field and defaulted to empty. An empty field is
    // NOT a value — the renderer falls back to the page's own content, so an untouched card still
    // ships real tags.
    let seo_title =
        crate::security::lead_fields::strip_nul(body["seo_title"].as_str().unwrap_or(""));
    let seo_description =
        crate::security::lead_fields::strip_nul(body["seo_description"].as_str().unwrap_or(""));
    let seo_image = body["seo_image"].as_str();
    let seo_noindex = body["seo_noindex"].as_bool().unwrap_or(false);
    let seo_keywords =
        crate::security::lead_fields::strip_nul(body["seo_keywords"].as_str().unwrap_or(""));
    // Custom code (header / footer / body) — third-party widget embeds (chatbot / ADA). SCRIPTS ARE
    // ALLOWED, so the code is stored VERBATIM; the only scrub is the NUL strip every free-text field
    // gets (a NUL cannot be stored in a TEXT column). The security boundary is the RENDER: code
    // renders ONLY inside an <iframe sandbox>, and only when the plan grants `custom_code` AND the
    // card is served on a VERIFIED custom domain (kanban t_7c3a96d3). The plan half is enforced at
    // this write too, so a free plan can never store code it could never see render.
    let header_code = body["header_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let footer_code = body["footer_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let body_code = body["body_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    // kanban t_114b706b — HONEST KEYS. This route used to take the block array out of
    // `body["social_links"]`; blocks now come from `layout_blocks` (the misnamed key survives only
    // as a documented legacy alias for an array — see `blocks_from_body`). The card's six social
    // URLs, which the editor has always sent and no statement ever bound, are written too.
    // A new card starts with an empty block list (`[]`), never SQL NULL: the column's own default.
    let blocks = crate::security::lead_fields::strip_nul_json(
        &blocks_from_body(&body).unwrap_or_else(|| json!([])),
    );
    // A DIGITAL BUSINESS CARD keeps its fixed shape: an inline form is REFUSED here, in words, and
    // is never quietly rewritten into the pop-up after the fact (David, 2026-12-11).
    if crate::card_blocks::inline_lead_form_on_business_card(&blocks, Some(&template_type)) {
        return Err(AppError::UnprocessableEntity(
            crate::card_blocks::INLINE_FORM_ON_CARD_REFUSAL.to_string(),
        ));
    }
    // An image without alt text is refused here, on the SAME rule the editor enforces before it
    // ever sends (David, 2026-12-12: "alt text required").
    if let Err(sentence) = crate::card_blocks::validate_blocks(&blocks) {
        return Err(AppError::UnprocessableEntity(sentence));
    }
    // kanban t_47d24788 — echo the block count, so a caller learns in the SAME round trip whether
    // its payload landed. Measured live: an agent-created page answered "Card created" with no
    // count while the array had been dropped under a key nobody named, and the page came out empty.
    let block_count = blocks.as_array().map(Vec::len).unwrap_or(0);
    let socials = social_column_values(&body);
    let theme = body["theme_slug"]
        .as_str()
        .or_else(|| body["theme"].as_str());
    let video_provider = body["video_provider"].as_str();
    let video_id = body["video_id"].as_str();
    // "Claim reward" (David): the ONE IncentiveSwift campaign the owner picked in the editor. Stored
    // verbatim (slug + display name); the reward handler re-resolves the slug against the workspace's
    // connected campaigns at claim time, so a stale slug can never mint a claim for a campaign the
    // workspace no longer has. Absent/empty -> NULL (no button on the public page).
    let reward_campaign_slug = body["reward_campaign_slug"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let reward_campaign_name = body["reward_campaign_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // Colour controls (David 2026-12-30): glow colours, button fade, outline, panel see-through,
    // shadow and the per-card palette opt-out. Absent or empty = NULL (not set).
    let glow_a = colour_opt(&body, "glow_a")?;
    let glow_b = colour_opt(&body, "glow_b")?;
    let button_2_color = colour_opt(&body, "button_2_color")?;
    let border_color = colour_opt(&body, "border_color")?;
    let panel_opacity = slider_opt(&body, "panel_opacity", 40, 100)?;
    let shadow = slider_opt(&body, "shadow", 0, 100)?;
    let ignore_palette = body["ignore_palette"].as_bool().unwrap_or(false);

    // ── Colour-scheme model + surface treatments (David 2026-12-05) ──
    // `scheme` + `base_color` record HOW the five colours above were derived (monochromatic or
    // analogous, from one base colour); the derived colours ride in the existing columns. The
    // gradient is a two-stop blended background; the pattern is one curated, low-opacity texture.
    let scheme = crate::color_scheme::normalise_scheme(body["scheme"].as_str().unwrap_or(""));
    let base_color = body["base_color"].as_str().unwrap_or("");
    let gradient_type =
        crate::color_scheme::normalise_gradient(body["gradient_type"].as_str().unwrap_or(""));
    let gradient_from = body["gradient_from"].as_str().unwrap_or("");
    let gradient_to = body["gradient_to"].as_str().unwrap_or("");
    let pattern = crate::color_scheme::normalise_pattern(body["pattern"].as_str().unwrap_or(""));
    // The card's own MOTION choice (kanban t_c0327f61). Absent or unreadable → `subtle`, the look
    // every card served before the setting existed, so a create can never publish a still page the
    // owner did not ask for.
    let motion = crate::color_scheme::normalise_motion(body["motion"].as_str().unwrap_or(""));
    // A non-empty design colour must be a real hex colour.
    for (field, value) in [
        ("base_color", base_color),
        ("gradient_from", gradient_from),
        ("gradient_to", gradient_to),
    ] {
        if !value.is_empty() && !crate::color_scheme::valid_hex(value) {
            return Err(AppError::UnprocessableEntity(format!(
                "{} must be a colour like #1f2937, not \u{201c}{}\u{201d}.",
                field.replace('_', " "),
                value
            )));
        }
    }
    // Refuse an unreadable card before it is written — a deliberately clashing combination is
    // answered with the pair that fails, in words, and no row is left broken.
    crate::color_scheme::check_readable(
        bg_color,
        text_color,
        accent_color,
        button_bg_color,
        button_text_color,
    )
    .map_err(AppError::UnprocessableEntity)?;

    // Plan gate: premium themes + premium catalogue templates require the
    // `premium_themes` feature. Free themes (midnight/ocean/rose) and free
    // templates (bio_*) pass through untouched, as do plain card types.
    crate::features::enforce_theme_access(
        &state,
        tenant_id,
        body["theme_slug"].as_str().or(body["theme"].as_str()),
    )
    .await?;
    // A card carries its catalogue template in `template_type`, while `type`/`card_type`
    // describe the card kind. Chaining these with `.or()` short-circuits on the FIRST `Some`,
    // so `{"type":"bio-link","template_type":"biz_executive"}` was never checked against
    // `template_type` at all and a premium template got created for free. Every candidate is
    // checked now, so whichever field carries the template, the gate sees it.
    for candidate in [
        body["template_type"].as_str(),
        body["type"].as_str(),
        body["card_type"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        crate::features::enforce_template_access(&state, tenant_id, Some(candidate)).await?;
    }
    // Plan gate for custom code: a non-empty header/footer/body block can only be stored by a plan
    // that grants `custom_code` (paid tier). The RENDER re-checks the same flag plus the verified
    // custom domain, so this write gate is the first half of "a free-plan card never carries code".
    let has_custom_code = header_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || footer_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || body_code.as_deref().is_some_and(|s| !s.trim().is_empty());
    if has_custom_code {
        crate::features::enforce_feature_flag(&state, tenant_id, "custom_code", "Custom code")
            .await?;
    }

    // A DOUBLE PRESS OF "CREATE" IS ONE CARD, NOT AN ERROR (measured live 2026-11-16). The free
    // address is reserved by a SELECT above, but that reservation is not atomic: two creates for the
    // same editor state both see the address free, both INSERT, and the loser hit the UNIQUE index.
    // It used to be answered 400 "please press create again" — an error toast for a customer who had
    // just double-clicked, and an instruction that mints a DUPLICATE card if they obey it. Measured
    // live with 12 simultaneous creates of one title: 1 card created, 4 error toasts. Now the loser is
    // resolved instead: if the address is held by THIS workspace's card with the SAME title it is the
    // same create arriving twice, so the row that already exists is returned (200, `duplicate: true`)
    // and the customer ends up with one card; if another workspace holds it, the next free address is
    // reserved and the INSERT retried, which is what the reservation loop above promises. Three
    // attempts, then a readable refusal — never a raw database answer.
    let mut attempt_slug = slug.clone();
    let mut outcome: Option<(StatusCode, Value)> = None;
    let mut last_err: Option<sqlx::Error> = None;
    for _attempt in 0..3u32 {
        let insert = sqlx::query("INSERT INTO kinetic_cards (id, tenant_id, user_id, title, slug, bio, bg_color, accent_color, text_color, button_bg_color, button_text_color, template_type, tagline, meta_description, avatar_url, layout_blocks, theme, video_provider, video_id, linkedin_url, twitter_url, instagram_url, tiktok_url, youtube_url, facebook_url, scheme, base_color, gradient_type, gradient_from, gradient_to, pattern, motion, is_active, seo_title, seo_description, seo_image, seo_noindex, seo_keywords, header_code, footer_code, body_code, reward_campaign_slug, reward_campaign_name, glow_a, glow_b, button_2_color, border_color, panel_opacity, shadow, ignore_palette) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29,$30,$31,$32,$33,$34,$35,$36,$37,$38,$39,$40,$41,$42,$43,$44,$45,$46,$47,$48,$49,$50)")
            .bind(id).bind(tenant_id).bind(id).bind(title).bind(&attempt_slug).bind(&bio).bind(bg_color).bind(accent_color).bind(text_color).bind(button_bg_color).bind(button_text_color).bind(&template_type).bind(&tagline).bind(&meta_desc).bind(avatar).bind(&blocks).bind(theme).bind(video_provider).bind(video_id)
            .bind(&socials[0]).bind(&socials[1]).bind(&socials[2]).bind(&socials[3]).bind(&socials[4]).bind(&socials[5])
            .bind(scheme).bind(base_color).bind(gradient_type).bind(gradient_from).bind(gradient_to).bind(pattern).bind(motion)
            .bind(publish_ready)
            .bind(&seo_title).bind(&seo_description).bind(seo_image).bind(seo_noindex).bind(&seo_keywords)
            .bind(header_code.clone()).bind(footer_code.clone()).bind(body_code.clone())
            .bind(reward_campaign_slug).bind(reward_campaign_name)
            .bind(glow_a.as_deref()).bind(glow_b.as_deref()).bind(button_2_color.as_deref()).bind(border_color.as_deref())
            .bind(panel_opacity).bind(shadow).bind(ignore_palette)
            .execute(&state.pool)
            .await;
        match insert {
            Ok(_) => {
                outcome = Some((
                    StatusCode::CREATED,
                    json!({"id": id, "slug": attempt_slug, "message": "Card created",
                    "blocks": block_count,
                    // The card exists; whether it is PUBLIC depends on the account address
                    // (kanban t_25c4a0d0). Stated on the response so the editor can show the
                    // draft badge and the one-sentence reason without a second round trip.
                    "published": publish_ready,
                    "notice": if publish_ready { Value::Null } else {
                        json!("Saved as a draft. Choose your address first — your card's public link starts with it.")
                    }}),
                ));
                break;
            }
            Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
                // ONE PRESS OF "CREATE" IS ONE CARD, EVEN WHEN THE PRESSES RUN AT THE SAME INSTANT
                // (measured live 2026-11-17). This arm exists to recognise the same create arriving
                // twice, but it read the winner ONCE — and an uncommitted row is invisible to that
                // read, so a loser that lost the race by a few microseconds concluded the address
                // belonged to somebody else, reserved the NEXT free address and inserted a SECOND
                // card for one customer intent. Measured: 8 simultaneous creates of one title from
                // one workspace produced TWO cards (`race-card-2`, `race-card-3`) on a plan whose
                // whole allowance is one card, so a double-click could eat the customer's entire
                // allowance. Re-read the winner a few times before giving up on it: its INSERT
                // commits in milliseconds and the address was free a moment before this attempt.
                // The bounded waits are short (300 ms worst case) and only on the conflict path.
                // A 23505 here now means THIS workspace already holds the address (uniqueness is
                // per workspace since t_89f6de9c), so the next free address below is chosen inside
                // this workspace only, and a sequential second card with the same title is
                // unaffected (it never reaches this arm — the reservation above already answered
                // `-2`).
                let mut mine: Option<(Uuid, String)> = None;
                for wait_ms in [0u64, 60, 140, 300] {
                    if wait_ms > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
                    }
                    mine = sqlx::query_as(
                        "SELECT id, slug FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2 AND title = $3",
                    )
                    .bind(&attempt_slug)
                    .bind(tenant_id)
                    .bind(title)
                    .fetch_optional(&state.pool)
                    .await?;
                    if mine.is_some() {
                        break;
                    }
                }
                if let Some((existing_id, existing_slug)) = mine {
                    outcome = Some((
                        StatusCode::OK,
                        json!({
                            "id": existing_id,
                            "slug": existing_slug,
                            "message": "Card already created",
                            "duplicate": true
                        }),
                    ));
                    break;
                }
                let mut next: Option<String> = None;
                for n in 2..=20u32 {
                    let candidate = format!("{requested}-{n}");
                    let taken: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2)",
                    )
                    .bind(&candidate)
                    .bind(tenant_id)
                    .fetch_one(&state.pool)
                    .await?;
                    if !taken {
                        next = Some(candidate);
                        break;
                    }
                }
                attempt_slug = next.unwrap_or_else(|| {
                    let stem: String = requested.chars().take(41).collect();
                    format!("{stem}-{}", &id_str[..8])
                });
            }
            Err(e) => {
                last_err = Some(e);
                break;
            }
        }
    }

    match outcome {
        Some((status, body)) => Ok((status, Json(body))),
        None => match last_err {
            Some(e) => Err(e.into()),
            // Every attempt lost the address race — say so in the customer's words rather than 500.
            None => Err(AppError::Validation(format!(
                "The page address \"{requested}\" is unavailable — pick another one, like /k/{requested}-2."
            ))),
        },
    }
}

pub async fn update_card(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    check_card_text(&body)?;
    // Plan gate: changing to a premium theme / premium catalogue template
    // requires the caller's plan to grant `premium_themes`.
    crate::features::enforce_theme_access(
        &state,
        tenant_id,
        body["theme"].as_str().or(body["theme_slug"].as_str()),
    )
    .await?;
    // Same reasoning as `create_card`: check every field that can carry a catalogue template,
    // never just the first one that happens to be present.
    for candidate in [
        body["template_type"].as_str(),
        body["type"].as_str(),
        body["card_type"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        crate::features::enforce_template_access(&state, tenant_id, Some(candidate)).await?;
    }
    // kanban t_114b706b — same honest keys as `create_card` (shared helpers, so the two routes
    // cannot drift): blocks come from `layout_blocks`, and the six social columns the editor has
    // always sent are finally written (they were in NEITHER statement before).
    // Free text is scrubbed, never refused (measured live 2026-11-26 — see `create_card`): a NUL in
    // bio / tagline / meta_description / layout_blocks answered 500 and lost the whole card edit.
    let blocks = blocks_from_body(&body).map(|b| crate::security::lead_fields::strip_nul_json(&b));
    // Same refusal as `create_card`, on the EDIT path: the page type is the one this write is
    // about to store — the body's when it names one, otherwise the row's stored value.
    if let Some(sent_blocks) = blocks.as_ref() {
        let mut page_type = body["template_type"]
            .as_str()
            .or_else(|| body["type"].as_str())
            .or_else(|| body["card_type"].as_str())
            .map(|t| t.to_string());
        if page_type.is_none() {
            page_type = sqlx::query_scalar::<_, Option<String>>(
                "SELECT template_type FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
            )
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
        }
        if crate::card_blocks::inline_lead_form_on_business_card(sent_blocks, page_type.as_deref())
        {
            return Err(AppError::UnprocessableEntity(
                crate::card_blocks::INLINE_FORM_ON_CARD_REFUSAL.to_string(),
            ));
        }
        if let Err(sentence) = crate::card_blocks::validate_blocks(sent_blocks) {
            return Err(AppError::UnprocessableEntity(sentence));
        }
    }
    let bio = body["bio"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let tagline = body["tagline"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let meta_desc = body["meta_description"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    // Per-page SEO (kanban t_c2b6713d). An ABSENT key leaves the column alone (COALESCE below), an
    // explicit empty string clears it, so the Search tab can blank a field without a second call.
    let seo_title = body["seo_title"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let seo_description = body["seo_description"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let seo_image = body["seo_image"].as_str();
    let seo_keywords = body["seo_keywords"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    // Custom code (header / footer / body) — same VERBATIM-store shape as create (scripts allowed,
    // NUL-stripped only). An ABSENT key leaves the column alone (COALESCE below) and an explicit ""
    // clears it, so the Custom code tab can blank one field without a second call. kanban t_7c3a96d3.
    let header_code = body["header_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let footer_code = body["footer_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let body_code = body["body_code"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    // Plan gate for custom code (the same flag the render re-checks): a non-empty code block can
    // only be written by a plan granting `custom_code`. Clearing or leaving the fields untouched is
    // never gated, so a downgraded plan can still edit its other card fields. kanban t_7c3a96d3.
    if header_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || footer_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || body_code.as_deref().is_some_and(|s| !s.trim().is_empty())
    {
        crate::features::enforce_feature_flag(&state, tenant_id, "custom_code", "Custom code")
            .await?;
    }
    let seo_noindex_change: Option<bool> = match body.get("seo_noindex") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "seo_noindex must be true or false".into(),
            ))
        }
    };
    // Per-card cookie banner (kanban t_8ed82814). An ABSENT key leaves the column alone (COALESCE
    // below); an explicit value sets it. The privacy URL, when supplied, must be http(s) so a
    // stored value can never render a `javascript:` link onto the public page.
    let cookie_banner_enabled: Option<bool> = match body.get("cookie_banner_enabled") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "cookie_banner_enabled must be true or false".into(),
            ))
        }
    };
    // ADASwift accessibility integration (2026-12-30), per page: the visitor toolbar (loader.js)
    // and the "WCAG 2.1 AA Checked by ADASwift" badge. Absent leaves the column alone; anything
    // other than true/false is a 400 rather than a silent default.
    let ada_toolbar: Option<bool> = match body.get("ada_toolbar") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "ada_toolbar must be true or false".into(),
            ))
        }
    };
    let ada_badge: Option<bool> = match body.get("ada_badge") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "ada_badge must be true or false".into(),
            ))
        }
    };
    let cookie_banner_privacy_url: Option<String> = match body.get("cookie_banner_privacy_url") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let v = s.trim();
            if v.is_empty() {
                Some(String::new()) // explicit clear
            } else if safe_redirect_target(v).is_some() {
                Some(v.to_string())
            } else {
                return Err(AppError::BadRequest(
                    "cookie_banner_privacy_url must be an http:// or https:// URL".into(),
                ));
            }
        }
        Some(_) => {
            return Err(AppError::BadRequest(
                "cookie_banner_privacy_url must be a string".into(),
            ))
        }
    };
    let video_id = body["video_id"]
        .as_str()
        .map(crate::security::lead_fields::strip_nul);
    let socials = social_column_values(&body);
    // kanban t_8151c83f — TWO columns this screen edits were not writable through this route:
    //  * `template_type` was missing from the SET list entirely, so the editor's Template Type select
    //    could never change it (measured: PUT {"template_type":"hero"} left the row at business_card).
    //  * `video_provider` used COALESCE, and `body["video_provider"].as_str()` is None for BOTH "the
    //    key is absent" (leave the column) and "the client sent null" (the editor's None option ->
    //    CLEAR it), so a provider could be set but never cleared (measured: PUT {"video_provider":null}
    //    left the row at vimeo).
    // Both are written only when the body carries them: an ABSENT key leaves the column alone, an
    // explicit null (or the trimmed "" a select sends) clears `video_provider`. Note the micro-page
    // plan gate stays on CREATE only — gating here would make an already-stored micro page card
    // unsavable for a plan that no longer grants the feature.
    // kanban t_747b4dd6: an explicit `template_type` is normalised to the canonical card type
    // (`crate::card_types`) before it is written, so the editor cannot re-introduce the hyphenated
    // card-kind vocabulary either; a value that is neither canonical nor a known alias is written
    // verbatim. An ABSENT key still leaves the column alone (COALESCE below).
    let template_type = body["template_type"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|raw| crate::card_types::canonical(raw).unwrap_or(raw));
    let vp_change: Option<Option<String>> = match body.get("video_provider") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.trim().to_string()).filter(|v| !v.is_empty())),
        Some(_) => {
            return Err(AppError::BadRequest(
                "video_provider must be a string or null".into(),
            ))
        }
    };
    // THE WAY BACK FROM ARCHIVE (kanban t_c9f67241). `archive_page` sets `is_active = false` and
    // tells the caller un-archiving is a console edit; until this column joined the SET list the
    // only route back was raw SQL, so an archive was one-way through both the API and the console.
    // An ABSENT key leaves the column alone (a plain card save must never re-publish the card).
    let is_active_change: Option<bool> = match body.get("is_active") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "is_active must be true or false".into(),
            ))
        }
    };
    // PUBLISHING NEEDS AN ADDRESS (David, 2026-12-09 — kanban t_25c4a0d0). Every card link is public,
    // so a card cannot go (or come back) live at a name the account has not chosen. The refusal is a
    // sentence the console prints verbatim, never a generic 400: it names the step that is missing.
    if is_active_change == Some(true) && live_subdomain(&state, tenant_id).await.is_none() {
        return Err(AppError::Conflict(
            "Choose your address before publishing — every card link starts with it, and this account has not picked one yet.".into(),
        ));
    }
    // ── Colour-scheme model + surface treatments (David 2026-12-05) — same vocabulary as create ──
    // An ABSENT key leaves the column alone (COALESCE below) and an explicit "" or null CLEARS it,
    // exactly like every other optional field on this route. Binding "" for an absent key wiped a
    // card's gradient and pattern on any partial update — measured live 2026-12-05: `PUT
    // {"title":...}` turned gradient_type "linear" and pattern "dots" into "", so a caller editing a
    // title silently lost the card's whole surface treatment (and the brand records with it).
    let scheme = body
        .get("scheme")
        .and_then(Value::as_str)
        .map(crate::color_scheme::normalise_scheme);
    let base_color = body
        .get("base_color")
        .and_then(Value::as_str)
        .map(|v| v.trim().to_string());
    let gradient_type = body
        .get("gradient_type")
        .and_then(Value::as_str)
        .map(crate::color_scheme::normalise_gradient);
    let gradient_from = body
        .get("gradient_from")
        .and_then(Value::as_str)
        .map(str::trim);
    let gradient_to = body
        .get("gradient_to")
        .and_then(Value::as_str)
        .map(str::trim);
    let pattern = body
        .get("pattern")
        .and_then(Value::as_str)
        .map(crate::color_scheme::normalise_pattern);
    // The card's own MOTION choice (kanban t_c0327f61). Same shape as the treatments above: an
    // ABSENT key leaves the column alone (a title edit must never silently re-animate a page the
    // owner stilled), while any value the editor sends — including the empty string a cleared
    // select produces — folds onto the three-value vocabulary, with unreadable input becoming the
    // default `subtle`.
    let motion = body
        .get("motion")
        .and_then(Value::as_str)
        .map(crate::color_scheme::normalise_motion);
    for (field, value) in [
        ("base_color", base_color.as_deref()),
        ("gradient_from", gradient_from),
        ("gradient_to", gradient_to),
    ] {
        if let Some(value) = value {
            if !value.is_empty() && !crate::color_scheme::valid_hex(value) {
                return Err(AppError::UnprocessableEntity(format!(
                    "{} must be a colour like #1f2937, not \u{201c}{}\u{201d}.",
                    field.replace('_', " "),
                    value
                )));
            }
        }
    }
    // THE ADDRESS THE EDITOR SENDS, CHECKED BEFORE IT IS WRITTEN (measured live 2026-11-16). This
    // route wrote `body["slug"]` straight into a UNIQUE column: a taken address answered 500
    // "Database error", and any text was stored verbatim — `My Card/2026` left the card's own page
    // reachable only by a percent-encoded URL. The create arm has reserved a free address since
    // 2026-11-15; here the customer is TYPING one, so a clash is refused in their words and a free
    // alternative is named rather than silently renaming their page.
    let slug_change: Option<String> = match body.get("slug").and_then(Value::as_str) {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => {
            let want = normalise_card_slug(raw);
            if want.chars().count() < 3 {
                return Err(AppError::Validation(
                    "A card address needs at least three letters or numbers \u{2014} try your name, like /k/jane-doe.".into(),
                ));
            }
            let other: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM kinetic_cards WHERE slug = $1 AND id <> $2 AND tenant_id = $3",
            )
            .bind(&want)
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?;
            if other.is_some() {
                let mut suggestion = want.clone();
                for n in 2..=20u32 {
                    let candidate = format!("{want}-{n}");
                    let taken: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2)",
                    )
                    .bind(&candidate)
                    .bind(tenant_id)
                    .fetch_one(&state.pool)
                    .await?;
                    if !taken {
                        suggestion = candidate;
                        break;
                    }
                }
                return Err(AppError::Conflict(format!(
                    "/k/{want} already belongs to another card, so nothing was changed. Pick another address \u{2014} /k/{suggestion} is free."
                )));
            }
            Some(want)
        }
    };
    // THE ADDRESS THIS CARD ANSWERS ON BEFORE THE UPDATE, so a rename can keep the old one alive
    // (migration 136). Read as its own statement: the UPDATE below is one big COALESCE list and
    // cannot return the pre-image.
    let slug_before: Option<String> =
        sqlx::query_scalar("SELECT slug FROM kinetic_cards WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?;
    // Guardrail: refuse an unreadable card on the EFFECTIVE colours — what this write would leave
    // behind. A partial update that does not touch a colour re-checks the stored value, and a
    // deliberately clashing pair is refused in words before any write. (David 2026-12-05.)
    let current: (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT bg_color, accent_color, text_color, button_bg_color, button_text_color \
             FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or_default();
    let eff_bg = body["bg_color"]
        .as_str()
        .or(current.0.as_deref())
        .unwrap_or("#0f172a");
    let eff_accent = body["accent_color"]
        .as_str()
        .or(current.1.as_deref())
        .unwrap_or("#6366f1");
    let eff_text = body["text_color"]
        .as_str()
        .or(current.2.as_deref())
        .unwrap_or("#ffffff");
    let eff_bbg = body["button_bg_color"]
        .as_str()
        .or_else(|| body["sub_color"].as_str())
        .or(current.3.as_deref())
        .unwrap_or("#1e293b");
    let eff_btc = body["button_text_color"]
        .as_str()
        .or_else(|| body["btn_color"].as_str())
        .or(current.4.as_deref())
        .unwrap_or("#ffffff");
    crate::color_scheme::check_readable(eff_bg, eff_text, eff_accent, eff_bbg, eff_btc)
        .map_err(AppError::UnprocessableEntity)?;
    // Colour controls (David 2026-12-30): ABSENT key = leave the column alone; null or "" clears
    // it; a value must be one hex colour (sliders: whole number in range).
    let colour_change = |key: &str| -> AppResult<Option<Option<String>>> {
        match body.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(_) => Ok(Some(colour_opt(&body, key)?)),
        }
    };
    let glow_a_c = colour_change("glow_a")?;
    let glow_b_c = colour_change("glow_b")?;
    let button_2_c = colour_change("button_2_color")?;
    let border_c = colour_change("border_color")?;
    let slider_change = |key: &str, lo: i64, hi: i64| -> AppResult<Option<Option<i16>>> {
        match body.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(_) => Ok(Some(slider_opt(&body, key, lo, hi)?)),
        }
    };
    let panel_opacity_c = slider_change("panel_opacity", 40, 100)?;
    let shadow_c = slider_change("shadow", 0, 100)?;
    let ignore_palette_change: Option<bool> = match body.get("ignore_palette") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(AppError::BadRequest(
                "ignore_palette must be true or false".into(),
            ))
        }
    };
    // PER-PAGE LEGAL FOOTER SWITCH (David, 2026-12-28: "the switch should not be account wide it
    // should be per page"). `legal_overrides` maps a doc key to replacement text, or to the
    // boolean `false` to HIDE that document on this card only. Absent key = leave the column alone.
    let legal_overrides: Option<Value> = body
        .get("legal_overrides")
        .filter(|v| !v.is_null())
        .cloned();
    let result = sqlx::query_scalar::<_, String>("UPDATE kinetic_cards SET title=COALESCE($3,title), bio=COALESCE($4,bio), bg_color=COALESCE($5,bg_color), accent_color=COALESCE($6,accent_color), text_color=COALESCE($7,text_color), button_bg_color=COALESCE($8,button_bg_color), button_text_color=COALESCE($9,button_text_color), avatar_url=COALESCE($10,avatar_url), layout_blocks=COALESCE($11,layout_blocks), tagline=COALESCE($12,tagline), meta_description=COALESCE($13,meta_description), video_id=COALESCE($14,video_id), slug=COALESCE($15,slug), theme=COALESCE($16,theme), template_type=COALESCE($17::varchar,template_type), video_provider=CASE WHEN $18 THEN $19::varchar ELSE video_provider END, linkedin_url=COALESCE($20,linkedin_url), twitter_url=COALESCE($21,twitter_url), instagram_url=COALESCE($22,instagram_url), tiktok_url=COALESCE($23,tiktok_url), youtube_url=COALESCE($24,youtube_url), facebook_url=COALESCE($25,facebook_url), is_active=COALESCE($26,is_active), scheme=COALESCE($27,scheme), base_color=COALESCE($28,base_color), gradient_type=COALESCE($29,gradient_type), gradient_from=COALESCE($30,gradient_from), gradient_to=COALESCE($31,gradient_to), pattern=COALESCE($32,pattern), motion=COALESCE($33::varchar,motion), seo_title=COALESCE($34,seo_title), seo_description=COALESCE($35,seo_description), seo_image=COALESCE($36,seo_image), seo_keywords=COALESCE($37,seo_keywords), seo_noindex=COALESCE($38,seo_noindex), header_code=COALESCE($39,header_code), footer_code=COALESCE($40,footer_code), body_code=COALESCE($41,body_code), cookie_banner_enabled=COALESCE($42,cookie_banner_enabled), cookie_banner_privacy_url=COALESCE($43,cookie_banner_privacy_url), legal_overrides=COALESCE($44::jsonb,legal_overrides), reward_campaign_slug=CASE WHEN $45::text IS NULL THEN reward_campaign_slug ELSE NULLIF($45::text,'') END, reward_campaign_name=CASE WHEN $46::text IS NULL THEN reward_campaign_name ELSE NULLIF($46::text,'') END , ada_toolbar=COALESCE($47,ada_toolbar), ada_badge=COALESCE($48,ada_badge), glow_a=CASE WHEN $49 THEN $50::varchar ELSE glow_a END, glow_b=CASE WHEN $51 THEN $52::varchar ELSE glow_b END, button_2_color=CASE WHEN $53 THEN $54::varchar ELSE button_2_color END, border_color=CASE WHEN $55 THEN $56::varchar ELSE border_color END, panel_opacity=CASE WHEN $57 THEN $58::smallint ELSE panel_opacity END, shadow=CASE WHEN $59 THEN $60::smallint ELSE shadow END, ignore_palette=CASE WHEN $61 THEN $62 ELSE ignore_palette END WHERE id=$1 AND tenant_id=$2 RETURNING slug")
        .bind(id).bind(tenant_id)
        .bind(body["title"].as_str())
        .bind(bio)
        .bind(body["bg_color"].as_str()).bind(body["accent_color"].as_str())
        .bind(body["text_color"].as_str())
        .bind(body["button_bg_color"].as_str().or_else(|| body["sub_color"].as_str()))
        .bind(body["button_text_color"].as_str().or_else(|| body["btn_color"].as_str()))
        .bind(body["avatar_url"].as_str())
        .bind(&blocks)
        .bind(tagline)
        .bind(meta_desc)
        .bind(video_id)
        // `cta_text` was dropped: `kinetic_cards` has no such column and nothing reads one —
        // the footer CTA is the plan feature `kinetic_cta_text` and per-block CTAs live inside
        // `layout_blocks`. Naming it made this UPDATE fail 42703 on every card edit.
        .bind(slug_change.as_deref())
        .bind(body["theme_slug"].as_str().or_else(|| body["theme"].as_str()))
        .bind(template_type)
        .bind(vp_change.is_some())
        .bind(vp_change.flatten())
        .bind(&socials[0]).bind(&socials[1]).bind(&socials[2]).bind(&socials[3]).bind(&socials[4]).bind(&socials[5])
        .bind(is_active_change)
        .bind(scheme).bind(base_color).bind(gradient_type).bind(gradient_from).bind(gradient_to).bind(pattern)
        .bind(motion)
        .bind(seo_title).bind(seo_description).bind(seo_image).bind(seo_keywords).bind(seo_noindex_change)
        .bind(header_code).bind(footer_code).bind(body_code)
        .bind(cookie_banner_enabled).bind(cookie_banner_privacy_url.as_deref())
        .bind(legal_overrides)
        .bind(body["reward_campaign_slug"].as_str())
        .bind(body["reward_campaign_name"].as_str())
        .bind(ada_toolbar).bind(ada_badge)
        .bind(glow_a_c.is_some()).bind(glow_a_c.clone().flatten())
        .bind(glow_b_c.is_some()).bind(glow_b_c.clone().flatten())
        .bind(button_2_c.is_some()).bind(button_2_c.clone().flatten())
        .bind(border_c.is_some()).bind(border_c.clone().flatten())
        .bind(panel_opacity_c.is_some()).bind(panel_opacity_c.flatten())
        .bind(shadow_c.is_some()).bind(shadow_c.flatten())
        .bind(ignore_palette_change.is_some()).bind(ignore_palette_change.unwrap_or(false))
        .fetch_optional(&state.pool).await;
    // THE ADDRESS WAS TAKEN BETWEEN THE CHECK AND THE WRITE (measured live 2026-11-17).
    // The pre-check above reads a free address and then this UPDATE writes it, so two saves that
    // pick the same address in the same instant both pass the check and the loser meets the UNIQUE
    // index: a raw `500 {"error":"Database error"}` for a customer who typed a name, with no way to
    // tell what to do next. Reproduced deterministically with two workspaces renaming their cards to
    // one fresh address at once (8 of 8 rounds: one 200, one 500). Answer it in the customer's words,
    // naming a free alternative — the same shape the pre-check already uses — and let a genuine
    // database failure through unchanged.
    let result = match result {
        Ok(r) => r,
        Err(sqlx::Error::Database(db))
            if db.code().as_deref() == Some("23505")
                || db.message().contains("kinetic_cards_tenant_slug_key")
                || db.message().contains("kinetic_cards_slug_key") =>
        {
            let want = slug_change.clone().unwrap_or_default();
            let mut suggestion = want.clone();
            for n in 2..=20u32 {
                let candidate = format!("{want}-{n}");
                let taken: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2)",
                )
                .bind(&candidate)
                .bind(tenant_id)
                .fetch_one(&state.pool)
                .await?;
                if !taken {
                    suggestion = candidate;
                    break;
                }
            }
            return Err(AppError::Conflict(format!(
                "/k/{want} was taken while you were saving, so nothing was changed. Try again — /k/{suggestion} is free."
            )));
        }
        Err(e) => return Err(e.into()),
    };
    // The address the row ACTUALLY holds, so the editor can print the page link it just saved
    // instead of echoing what was typed (`/k/<returned>`).
    let saved_slug = result.ok_or_else(|| AppError::NotFound("Card not found".into()))?;
    // ADASwift accessibility check (2026-12-30). Every save of a LIVE card asks ADASwift for a
    // fresh scan of its public page — the snapshot in `ada_scan` is what the badge requires, so it
    // must follow the page's last edit. An inactive card is skipped: its address serves no page.
    if let Ok(Some((is_live, scan_slug))) = sqlx::query_as::<_, (bool, String)>(
        "SELECT is_active, slug FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    {
        if is_live {
            crate::ada_scan::spawn_scan_request(
                state.pool.clone(),
                tenant_id,
                id,
                scan_slug,
                state.internal_sync_key.clone(),
            );
        }
    }
    // A RENAMED CARD KEEPS ITS OLD ADDRESS ALIVE (migration 136). Every business card, QR code and
    // social post already printed with the previous /k/<slug> would otherwise answer "Card not
    // found" the moment this save landed. `render_card` answers a 302 to the card's CURRENT slug for
    // any retired address that no other card owns. The alias write can never fail the save: the
    // rename itself is already committed, so a failure here is logged and the customer is told the
    // truth about the address they now have.
    if let Some(before) = slug_before.as_deref() {
        if before != saved_slug {
            if let Err(e) = sqlx::query(
                "INSERT INTO kinetic_card_slug_aliases (old_slug, card_id, tenant_id) \
                 VALUES ($1, $2, $3) \
                 ON CONFLICT (tenant_id, old_slug) \
                 DO UPDATE SET card_id = EXCLUDED.card_id, created_at = now()",
            )
            .bind(before)
            .bind(id)
            .bind(tenant_id)
            .execute(&state.pool)
            .await
            {
                tracing::error!(
                    "card rename could not record the retired address '{}' -> '{}' (migration 136): {}",
                    before, saved_slug, e
                );
            }
        }
    }
    // kanban t_47d24788 — the same one-round-trip check as create: when this save carried blocks,
    // say how many are now stored, so a caller never has to guess whether its array was understood.
    let mut answer = json!({"message": "Card updated", "slug": saved_slug});
    if let Some(count) = blocks.as_ref().and_then(Value::as_array).map(Vec::len) {
        answer["blocks"] = json!(count);
    }
    Ok(Json(answer))
}

#[derive(Deserialize)]
pub struct PreviewBlocksBody {
    pub blocks: Option<Value>,
    pub accent: Option<String>,
    pub card_id: Option<Uuid>,
    /// The card's slug, so the previewed form posts to the SAME path the public page uses.
    pub slug: Option<String>,
    /// The page type being previewed (`business_card` draws a lead form as the pop-up whatever the
    /// block says). Absent means "look it up from `card_id`", which is what the editor sends.
    pub template_type: Option<String>,
}

/// `POST /api/v1/kinetic/cards/:id/palette` — derive a complete colour scheme from ONE base colour
/// and SAVE it (David's four-gate rule, 2026-12-05: every endpoint is on the UI, the API and MCP).
///
/// The editor used to derive monochromatic/analogous palettes client-side only, so the choice was
/// worth nothing to an API or MCP caller and could not be replayed. Here the SAME derivation runs
/// on the server (`crate::color_scheme::derive_palette`), the readback is what the public page
/// renders, and the existing contrast guard decides — an unreadable result is refused in words
/// (422) with NO partial write.
///
/// Body: `{ "base": "#6366f1", "mode": "monochromatic" | "analogous",
///          "gradient_type": "linear" | "radial" (optional, default linear),
///          "bg_color" | "text_color" | "accent_color" | "button_bg_color" | "button_text_color"
///          (optional overrides, validated by the same guard) }`.
///
/// Scoped like every other card write: the tenant comes from the credential, and another
/// workspace's card answers 404 exactly like a missing row.
pub async fn apply_palette(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let base = body["base"].as_str().map(str::trim).unwrap_or("");
    if base.is_empty() {
        return Err(AppError::UnprocessableEntity(
            "Choose a base colour to derive the scheme from.".into(),
        ));
    }
    if !crate::color_scheme::valid_hex(base) {
        return Err(AppError::UnprocessableEntity(format!(
            "Base colour must be a colour like #1f2937, not \u{201c}{base}\u{201d}."
        )));
    }
    let mode = body["mode"].as_str().map(str::trim).unwrap_or("");
    let palette = crate::color_scheme::derive_palette(base, mode).ok_or_else(|| {
        AppError::UnprocessableEntity("Choose a scheme: monochromatic or analogous.".to_string())
    })?;
    // A caller may pin one colour on top of the derived palette (API/MCP): the derivation is a
    // starting point, the contrast guard is the rule. Anything pinned is validated with the rest.
    let pinned = |key: &str, derived: &str| -> String {
        body[key]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(derived)
            .to_string()
    };
    let bg = pinned("bg_color", &palette.bg_color);
    let accent = pinned("accent_color", &palette.accent_color);
    let text = pinned("text_color", &palette.text_color);
    let button_bg = pinned("button_bg_color", &palette.button_bg_color);
    let button_text = pinned("button_text_color", &palette.button_text_color);
    crate::color_scheme::check_readable(&bg, &text, &accent, &button_bg, &button_text)
        .map_err(AppError::UnprocessableEntity)?;
    let gradient_type = match body["gradient_type"].as_str().map(str::trim) {
        Some("radial") => "radial",
        _ => "linear",
    };
    // The stops follow the FINAL accent/background, so a pinned colour cannot leave a gradient
    // blending into a colour that is no longer on the card.
    let row: Option<(
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    )> = sqlx::query_as(
        "UPDATE kinetic_cards SET bg_color = $3, accent_color = $4, text_color = $5, \
             button_bg_color = $6, button_text_color = $7, scheme = $8, base_color = $9, \
             gradient_type = $10, gradient_from = $4, gradient_to = $3 \
           WHERE id = $1 AND tenant_id = $2 \
           RETURNING bg_color, accent_color, text_color, button_bg_color, button_text_color, \
                     scheme, base_color, gradient_type, gradient_from, gradient_to",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(&bg)
    .bind(&accent)
    .bind(&text)
    .bind(&button_bg)
    .bind(&button_text)
    .bind(mode)
    .bind(base)
    .bind(gradient_type)
    .fetch_optional(&state.pool)
    .await?;
    let Some(r) = row else {
        return Err(AppError::NotFound("Card not found".into()));
    };
    let ratio = |a: &str, b: &str| {
        crate::color_scheme::contrast_ratio(a, b)
            .map(|v| (v * 10.0).round() / 10.0)
            .unwrap_or(0.0)
    };
    Ok(Json(json!({
        "card_id": id,
        "scheme": r.5,
        "base_color": r.6,
        "gradient_type": r.7,
        "gradient_from": r.8,
        "gradient_to": r.9,
        "bg_color": r.0,
        "accent_color": r.1,
        "text_color": r.2,
        "button_bg_color": r.3,
        "button_text_color": r.4,
        "contrast": {
            "text_on_bg": ratio(&r.2, &r.0),
            "button_text_on_button": ratio(&r.4, &r.3),
            "text_on_accent": ratio(&r.2, &r.1),
            "accent_on_bg": ratio(&r.1, &r.0),
        },
        "message": "Colour scheme applied and saved."
    })))
}

/// `POST /api/v1/kinetic/preview-blocks` — render the blocks the card editor is CURRENTLY holding
/// with the SAME renderer the public page uses (kanban t_114b706b).
///
/// Before this, the editor's only block preview was the template-gallery wireframe
/// (`blk.type==="lead_form"` → a grey rounded bar), so a block change could not be seen before it
/// was public. This endpoint exists so the editor's preview cannot drift from the served page: it
/// calls `crate::card_blocks::render`, the same function `render_card` calls, with the editor's
/// UNSAVED blocks and accent, and returns a FRAGMENT (`css` + `html`) rather than a page. Every
/// value still passes the renderer's escaping, href allowlist and CSS-fragment check.
///
/// Bounded on purpose: the route sits inside the authenticated router (a valid `AuthUser` is
/// required), the block array is capped, and a non-array body is a 400.
pub async fn preview_blocks(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<PreviewBlocksBody>,
) -> AppResult<Json<Value>> {
    let blocks = body.blocks.unwrap_or(Value::Null);
    if !(blocks.is_null() || blocks.is_array()) {
        return Err(AppError::BadRequest("blocks must be an array".into()));
    }
    if blocks.as_array().map(|a| a.len()).unwrap_or(0) > 64 {
        return Err(AppError::BadRequest("too many blocks (max 64)".into()));
    }
    // The card's saved CTA buttons belong in the preview too — they are rendered on the public page
    // beside these blocks, so leaving them out would preview something the visitor never sees.
    // A digital business card draws its lead form as the pop-up, so the preview must be told which
    // page type it is previewing or it would show an inline form the saved card will never render.
    let mut preview_page_type = body.template_type.clone();
    if preview_page_type.is_none() {
        if let Some(card_id) = body.card_id {
            let tenant_id: Uuid = auth
                .tenant_id
                .parse()
                .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
            preview_page_type = sqlx::query_scalar::<_, Option<String>>(
                "SELECT template_type FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
            )
            .bind(card_id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
        }
    }
    let mut card_buttons: Vec<crate::card_blocks::CardButton> = Vec::new();
    if let Some(card_id) = body.card_id {
        let tenant_id: Uuid = auth
            .tenant_id
            .parse()
            .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
        use sqlx::Row;
        // Same JOIN as `list_buttons`: `kinetic_buttons` has no tenant column of its own, so the
        // card is what scopes the read to the caller's tenant.
        let rows = sqlx::query(
            "SELECT b.label, COALESCE(b.destination_url,'') AS destination_url, b.action_type FROM kinetic_buttons b JOIN kinetic_cards c ON c.id = b.card_id WHERE b.card_id=$1 AND c.tenant_id=$2 ORDER BY b.sort_order, b.created_at",
        )
        .bind(card_id)
        .bind(tenant_id)
        .fetch_all(&state.pool)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("preview_blocks buttons query failed for card '{}': {}", card_id, e);
            Vec::new()
        });
        card_buttons = rows
            .iter()
            .map(|b| crate::card_blocks::CardButton {
                label: b.try_get::<String, _>("label").unwrap_or_default(),
                url: b
                    .try_get::<String, _>("destination_url")
                    .unwrap_or_default(),
                action_type: b.try_get::<String, _>("action_type").unwrap_or_default(),
            })
            .collect();
    }
    let block_accent = crate::card_blocks::safe_css_fragment(body.accent.as_deref().unwrap_or(""))
        .unwrap_or_else(|| "#6366f1".to_string());
    // The previewed form posts to the card's real path when the editor names the slug, so the
    // preview cannot disagree with the page. The value lands in an HTML attribute, so it is
    // restricted to the slug charset and length; anything else falls back to a dead `#`.
    let lead_action = match body.slug.as_deref().map(str::trim) {
        Some(s)
            if !s.is_empty()
                && s.len() <= 60
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
        {
            format!("/k/{s}/lead")
        }
        _ => "#".to_string(),
    };
    // A `calendar_link` block with no URL of its own links to the workspace's CoreSwift booking
    // page (David, 2027-01-01) — resolved here so the preview shows the same link the live page
    // will. No calendar_link block (or one that already has its own link) → no lookup at all.
    let mut preview_calendar_url = String::new();
    if let Some(hint) = crate::card_blocks::core_calendar_needed(&blocks) {
        if let Ok(tenant_id) = auth.tenant_id.parse::<Uuid>() {
            if let Some(u) =
                crate::coreswift::booking_page_url(&state.pool, tenant_id, hint.as_deref()).await
            {
                preview_calendar_url = u;
            }
        }
    }
    let rendered = crate::card_blocks::render(
        &blocks,
        &card_buttons,
        &crate::card_blocks::BlockOptions {
            accent: &block_accent,
            bg: "",
            text: "",
            lead_action: &lead_action,
            // The preview shows the same button the live page will, reusing the slug already
            // validated for the form's action; with no usable slug there is no route to offer.
            vcard_href: &if lead_action == "#" {
                String::new()
            } else {
                lead_action.replace("/lead", "/vcard")
            },
            business_card: preview_page_type
                .as_deref()
                .map(crate::card_types::is_business_card)
                .unwrap_or(false),
            card_name: "",
            card_avatar: "",
            company: "",
            turnstile_widget: "",
            calendar_url: &preview_calendar_url,
        },
    );
    Ok(Json(json!({
        "css": rendered.css,
        "html": rendered.section,
        "rendered": rendered.rendered,
        "has_lead_form": rendered.has_lead_form,
        // How many blocks will actually animate. The editor warns past two (warn, never refuse),
        // and this is the number it warns with — read from the same pass that drew the preview.
        "animated_blocks": rendered.animated,
    })))
}

/// `GET /api/v1/kinetic/block-palette` — every block the renderer can draw, grouped and described
/// (David, 2026-12-12: "a BLOCK PALETTE, so 'build from scratch' is real").
///
/// The list is built from `card_blocks::CATALOGUE_BLOCK_TYPES` — the constant the renderer's own
/// dispatcher is compiled from — plus the hand-shaped entries in `BLOCK_PALETTE`, so the palette
/// and the page cannot drift: a block offered here is one `renders_type` answers true for, and the
/// unit tests refuse both directions. `animations` is the per-block motion vocabulary, served from
/// the same source the renderer folds against.
pub async fn block_palette() -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "groups": crate::card_blocks::PALETTE_GROUPS,
        "blocks": crate::card_blocks::block_palette(),
        "animations": crate::card_blocks::BLOCK_ANIMATIONS,
    })))
}

pub async fn delete_card(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let result = sqlx::query("DELETE FROM kinetic_cards WHERE id=$1 AND tenant_id=$2")
        .bind(id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Card not found".into()));
    }
    Ok(Json(json!({"message": "Card deleted"})))
}

pub async fn list_buttons(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(card_id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // `kinetic_buttons` has no `url` column — migration 0017 declares `destination_url` plus a
    // NOT NULL `action_type`. The statement named `url`, so this reader raised ERROR 42703 and
    // `.unwrap_or_default()` turned it into "No buttons yet." for every card. Errors now
    // propagate (the reason this defect could hide in the first place).
    let rows = sqlx::query(
        "SELECT b.id, b.card_id, b.label, b.destination_url, b.action_type, b.sort_order, b.created_at FROM kinetic_buttons b JOIN kinetic_cards c ON c.id = b.card_id WHERE b.card_id=$1 AND c.tenant_id=$2 ORDER BY b.sort_order"
    ).bind(card_id).bind(tenant_id).fetch_all(&state.pool).await?;
    use sqlx::Row;
    let buttons: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<Uuid, _>("id").unwrap_or_default().to_string(),
                "card_id": r.try_get::<Uuid, _>("card_id").unwrap_or_default().to_string(),
                "label": r.try_get::<String, _>("label").unwrap_or_default(),
                "url": r.try_get::<Option<String>, _>("destination_url").unwrap_or_default().unwrap_or_default(),
                "destination_url": r.try_get::<Option<String>, _>("destination_url").unwrap_or_default().unwrap_or_default(),
                "action_type": r.try_get::<String, _>("action_type").unwrap_or_default(),
                "sort_order": r.try_get::<i32, _>("sort_order").unwrap_or(0),
                "created_at": r
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|t| t.to_rfc3339())
                    .unwrap_or_default()
            })
        })
        .collect();
    Ok(Json(json!(buttons)))
}

pub async fn create_button(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(card_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // Verify the card belongs to this tenant before attaching a button.
    let owns_card: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !owns_card {
        return Err(AppError::NotFound("Card not found".into()));
    }
    crate::features::enforce_action_button_limit(&state, tenant_id, card_id).await?;
    let id = Uuid::new_v4();
    let label = body["label"].as_str().unwrap_or("Button");
    // `kinetic_buttons` columns are `destination_url` and a NOT NULL `action_type` (migration
    // 0017: 'url' | 'lead_form' | 'sms' — no default). The old statement named `url` (42703) and
    // omitted `action_type` (23502), so no button could ever be created. The SPA posts
    // {label, url}; the DB names are accepted too.
    let url = body["url"]
        .as_str()
        .or_else(|| body["destination_url"].as_str())
        .unwrap_or("");
    let action_type = body["action_type"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("url");
    let sort = body["sort_order"].as_i64().unwrap_or(0) as i32;
    sqlx::query(
        "INSERT INTO kinetic_buttons (id, card_id, label, action_type, destination_url, sort_order, tenant_id) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(id)
    .bind(card_id)
    .bind(label)
    .bind(action_type)
    .bind(url)
    .bind(sort)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))))
}

/// Set / clear a card's viewer password (plan feature `has_card_gating`).
///
/// `{"password": "..."}` stores an argon2 PHC hash; an empty or absent password
/// clears the gate (NULL). The stored hash is what `render_card` compares against
/// at serve time and what `card_unlock_token` binds the unlock cookie to, so
/// rotating the password invalidates every outstanding unlock cookie.
pub async fn set_card_password(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(card_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // Selling point of Suite/Agency — a plan without it gets 402 UpgradeRequired
    // rather than a silently ignored write.
    crate::features::enforce_feature_flag(&state, tenant_id, "has_card_gating", "Card gating")
        .await?;
    // Same ownership check create_button uses: never touch another tenant's card.
    let owns_card: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !owns_card {
        return Err(AppError::NotFound("Card not found".into()));
    }

    let password = body["password"].as_str().unwrap_or("").trim();
    let new_hash: Option<String> = if password.is_empty() {
        None
    } else {
        if password.chars().count() < 8 {
            return Err(AppError::BadRequest(
                "Password must be at least 8 characters".into(),
            ));
        }
        // Same hashing scheme as tenant/user auth (argon2 PHC string).
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
            .to_string();
        Some(hash)
    };

    sqlx::query("UPDATE kinetic_cards SET password_hash = $3 WHERE id = $1 AND tenant_id = $2")
        .bind(card_id)
        .bind(tenant_id)
        .bind(new_hash.as_deref())
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({
        "id": card_id,
        "password_protected": new_hash.is_some(),
        "message": if new_hash.is_some() { "Card password set" } else { "Card password cleared" }
    })))
}

pub async fn delete_button(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let result = sqlx::query(
        "DELETE FROM kinetic_buttons b USING kinetic_cards c WHERE b.id=$1 AND b.card_id = c.id AND c.tenant_id=$2",
    )
    .bind(id)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Button not found".into()));
    }
    Ok(Json(json!({"message": "Deleted"})))
}

/// `GET /api/v1/kinetic/metrics` — this workspace's own card activity: total views, total clicks,
/// and the leads its cards captured.
///
/// This answered a HARD-CODED `{"views":0,"clicks":0,"leads":0}` for every caller while README.md
/// advertised the route as "Card metrics", so an API consumer read fabricated zeros for ever — the
/// same "a 200 is not an effect" class as the retired `/track/click` stub (kanban t_65849ce9).
/// Measured live 2026-10-13: a probe workspace with 2 tracked views, 1 tracked click and 1 card lead
/// in the database still received `{"views":0,"clicks":0,"leads":0}`.
///
/// The numbers come from the same tables the paid analytics pane reads, so the two can never
/// disagree: `kinetic_card_daily_stats` (the rollup the public tracker `POST /card/:id/track`
/// upserts) and the `leads` rows a card captured (`source='kinetic_card'`, written by
/// `submit_lead`). No new plan gate is added: the route carried none before, and inventing one here
/// would be a pricing decision, not a bug fix.
pub async fn get_metrics(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let views: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(views), 0) FROM kinetic_card_daily_stats WHERE tenant_id = $1",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let clicks: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(clicks), 0) FROM kinetic_card_daily_stats WHERE tenant_id = $1",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let leads: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM leads WHERE tenant_id = $1 AND source = 'kinetic_card'",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    Ok(Json(
        json!({"views": views, "clicks": clicks, "leads": leads}),
    ))
}

pub async fn get_subdomain(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // NOTE: this used to read a `settings` table that does not exist in this database
    // ('relation "settings" does not exist'), so GET and PUT both 500'd and no tenant could
    // ever claim a subdomain. tenant_settings is the real table; value is jsonb.
    let row = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(value #>> '{}', '') FROM tenant_settings WHERE tenant_id=$1 AND key='subdomain'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(Json(json!({
        "subdomain": row.clone().unwrap_or_default(),
        "username": row.clone().unwrap_or_default(),
        "url": if row.as_deref().unwrap_or("").is_empty() { Value::Null } else { json!(format!("https://kntcrd.com/{}", row.as_deref().unwrap_or(""))) }
    })))
}
/// The ONE validator for a tenant's `kntcrd.com` card subdomain.
///
/// There are TWO writers of the `subdomain` setting: this module's
/// `PUT /api/v1/kinetic/subdomain`, and the generic `PUT /api/v1/settings {key:"subdomain"}`
/// (`settings_handler::update_settings`). Only the first one used to check anything.
/// Measured 2026-10-25: the generic door answered `200 {"message":"Setting updated"}` for
/// `www` — an infrastructure hostname this app reserves — and for the 2-character
/// placeholder `ss`, while this door refused both (`409` reserved / `400` too short). So a
/// tenant could claim another tenant's card host, or shadow `www.kntcrd.com`, by using the
/// Settings screen instead of the Kinetic Cards screen.
///
/// `settings_handler` therefore calls THIS function for the `subdomain` key, so the rules
/// (length, charset, reserved list, uniqueness) cannot drift apart again.
pub(crate) async fn normalize_subdomain(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    raw: &str,
) -> Result<String, AppError> {
    let val = raw.trim().to_lowercase();
    if val.is_empty() {
        return Err(AppError::BadRequest("Subdomain is required".into()));
    }
    if val.len() < 3
        || val.len() > 63
        || !val
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || val.starts_with('-')
        || val.ends_with('-')
    {
        return Err(AppError::BadRequest(
            "Subdomain must be 3-63 chars of lowercase letters, numbers, or hyphens (cannot start or end with a hyphen)".into(),
        ));
    }
    // Reserved names: hostnames that already mean something on kntcrd.com (or would break the
    // zone) must never be claimable by a tenant — otherwise a user could take `www`/`admin`
    // and shadow infrastructure hostnames.
    const RESERVED: [&str; 28] = [
        "www",
        "admin",
        "api",
        "app",
        "mail",
        "smtp",
        "imap",
        "ftp",
        "ns",
        "ns1",
        "ns2",
        "cdn",
        "static",
        "assets",
        "dashboard",
        "portal",
        "support",
        "help",
        "billing",
        "status",
        "test",
        "dev",
        "kntcrd",
        "funnelswift",
        // The product domain's own MAIL and console hosts (kanban t_25c4a0d0): claiming one would
        // shadow a hostname the fleet already answers on (the private inbox, the mail UI and the
        // mailgun CNAME), so they are reserved exactly like `www` and `app`.
        "inbox",
        "pmail",
        "email",
        // The demo host (kanban t_d5896f32): `demo.kntcrd.com` is the predictable address David
        // shares to onboard prospects. A demo card lives in the admin workspace (slug prefix
        // `demo-`, title prefix "Demo —"). Reserving the label means a customer workspace can
        // never claim `demo` and shadow that address.
        "demo",
    ];
    if RESERVED.contains(&val.as_str()) {
        return Err(AppError::Conflict(format!(
            "'{val}' is reserved — pick another subdomain"
        )));
    }
    // Reject if another tenant already claimed this subdomain.
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM tenant_settings WHERE key = 'subdomain' AND value #>> '{}' = $1 AND tenant_id != $2)",
    )
    .bind(&val)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    if taken {
        return Err(AppError::Conflict("Subdomain already in use".into()));
    }
    // A USERNAME MUST NOT SHADOW ANOTHER WORKSPACE'S OLD CARD LINK (David's username model,
    // 2026-12-30): `kntcrd.com/<segment>` resolves a claimed username FIRST (it is the home path),
    // so a name that already equals some other workspace's card slug would silently send that
    // card's printed links to the new account's home card instead. Refuse it, with the reason.
    let shadows_card: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE lower(slug) = $1 AND tenant_id <> $2) \
            OR EXISTS(SELECT 1 FROM kinetic_card_slug_aliases WHERE lower(old_slug) = $1)",
    )
    .bind(&val)
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    if shadows_card {
        return Err(AppError::Conflict(format!(
            "'{val}' is already used by a card link — pick another username"
        )));
    }
    // A RETIRED ADDRESS IS STILL SOMEBODY'S (kanban t_25c4a0d0): a rename keeps the old address
    // answering for 12 months, so another workspace cannot take it during that window — the old
    // links would silently start rendering a different account's page. Re-claiming YOUR OWN retired
    // address is fine and is handled by the caller (it clears the alias row).
    let retired: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM tenant_address_aliases WHERE host = $1 AND tenant_id <> $2)",
    )
    .bind(address_host(&val))
    .bind(tenant_id)
    .fetch_one(pool)
    .await?;
    if retired {
        return Err(AppError::Conflict(format!(
            "'{val}' belonged to another account in the last 12 months — pick another address"
        )));
    }
    Ok(val)
}

pub async fn set_subdomain(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let val = normalize_subdomain(
        &state.pool,
        tenant_id,
        body["subdomain"].as_str().unwrap_or(""),
    )
    .await?;
    // THE PREVIOUS ADDRESS IS RETIRED, NOT DELETED (David, 2026-12-09 — kanban t_25c4a0d0). A rename
    // keeps the old hostname answering for 12 months: a card printed, a DM sent or a QR code taped to
    // a counter outlives a rename by years, and each of those is a stranger following a link. The row
    // is what `host_claim` reads to resolve the old host to THIS workspace so the visitor can be sent
    // on to the address that is live now.
    let previous: Option<String> = sqlx::query_scalar::<_, String>(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'subdomain' AND COALESCE(value #>> '{}', '') <> ''",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    if let Some(old) = previous.as_deref() {
        if old != val {
            sqlx::query(
                "INSERT INTO tenant_address_aliases (host, tenant_id, kind, expires_at) \
                 VALUES ($1, $2, 'subdomain', now() + interval '12 months') \
                 ON CONFLICT (host) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, \
                     expires_at = EXCLUDED.expires_at",
            )
            .bind(address_host(old))
            .bind(tenant_id)
            .execute(&state.pool)
            .await?;
        }
    }
    // Re-claiming THIS workspace's own retired name revives it; the alias row would otherwise keep
    // redirecting the live address to itself.
    sqlx::query("DELETE FROM tenant_address_aliases WHERE host = $1 AND tenant_id = $2")
        .bind(address_host(&val))
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
         VALUES ($1,$2,'subdomain', to_jsonb($3::text), NOW(), NOW())
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($3::text), updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(&val)
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({
        "message": "Saved",
        "subdomain": val,
        "username": val,
        // The account's ONE public link (David's username model, 2026-12-30): kntcrd.com/<username>
        // is the account's home path (it sends a visitor to the home card), and every card nests
        // under it at kntcrd.com/<username>/<card-slug>. The old label hosts keep redirecting here.
        "url": format!("https://kntcrd.com/{val}"),
        "home_url": format!("https://kntcrd.com/{val}"),
        "cards_base": format!("https://kntcrd.com/{val}/"),
        "workspace_url": format!("https://kntcrd.com/{val}"),
        "card_domain_url": format!("https://{val}.kntcrd.com"),
        "previous": previous.filter(|p| *p != val),
        "retired_for_months": 12,
        "published_ready": true
    })))
}

/// `GET /api/v1/kinetic/subdomain/availability?value=<label>` — the onboarding step's live check.
///
/// The SAME validator the save uses (`normalize_subdomain`), so the screen can never say "available"
/// for a name the save would then refuse: reserved words, the 3-63 charset rule, another workspace's
/// live address and another workspace's 12-month retired address all answer here in one sentence.
pub async fn check_subdomain_availability(
    auth: AuthUser,
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let raw = q.get("value").map(String::as_str).unwrap_or("");
    match normalize_subdomain(&state.pool, tenant_id, raw).await {
        Ok(val) => Ok(Json(json!({
            "available": true,
            "subdomain": val,
            "username": val,
            "url": format!("https://kntcrd.com/{val}"),
            "home_url": format!("https://kntcrd.com/{val}"),
            "workspace_url": format!("https://kntcrd.com/{val}")
        }))),
        // "Not available" is an ANSWER, not a server fault: 200 with the sentence, so a live-preview
        // field can render it as it types instead of treating every keystroke as an error.
        Err(AppError::Conflict(reason)) => Ok(Json(json!({
            "available": false,
            "reason": reason
        }))),
        Err(AppError::BadRequest(reason)) => Ok(Json(json!({
            "available": false,
            "reason": reason
        }))),
        Err(other) => Err(other),
    }
}

/// `GET /api/v1/public/username-availability?value=<name>` — the SIGNUP form's live check, with
/// no account yet (David's username model, 2026-12-30: the username is claimed at signup, free).
/// Same validator as the save (`normalize_subdomain`, with no tenant to exclude), same answer
/// shape as the signed-in check: 200 `{available, username, url}` or `{available:false, reason}`.
pub async fn public_username_availability(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let raw = q
        .get("value")
        .or_else(|| q.get("username"))
        .map(String::as_str)
        .unwrap_or("");
    match normalize_subdomain(&state.pool, Uuid::nil(), raw).await {
        Ok(val) => Ok(Json(json!({
            "available": true,
            "username": val,
            "url": format!("https://kntcrd.com/{val}")
        }))),
        Err(AppError::Conflict(reason)) | Err(AppError::BadRequest(reason)) => {
            Ok(Json(json!({"available": false, "reason": reason})))
        }
        Err(other) => Err(other),
    }
}

/// `GET /api/v1/kinetic/home-card` / `PUT /api/v1/kinetic/home-card` — the workspace's HOME CARD
/// (David, 2026-12-30): the card `kntcrd.com/<username>` sends a visitor to. Default = the
/// workspace's first card; the owner can pick another, and the pick is remembered by card id
/// (`tenant_settings.home_card_id`) so renaming the card never breaks it.
pub async fn get_home_card(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    Ok(Json(home_card_json(&state, tenant_id).await?))
}

async fn home_card_json(state: &AppState, tenant_id: Uuid) -> AppResult<Value> {
    let username = tenant_username(state, tenant_id).await.unwrap_or_default();
    let stored_id: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(value #>> '{}', '') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'home_card_id'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .filter(|s: &String| !s.is_empty());
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, slug, COALESCE(title, '') FROM kinetic_cards \
         WHERE tenant_id = $1 AND is_active ORDER BY created_at ASC, id ASC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    let picked = stored_id
        .as_deref()
        .and_then(|id| rows.iter().find(|r| r.0.to_string() == id))
        .or_else(|| rows.first());
    let home_id = picked.map(|r| r.0.to_string());
    let home_slug = picked.map(|r| r.1.clone());
    let card_url = |slug: &str| -> String {
        if username.is_empty() {
            format!("https://kntcrd.com/{slug}")
        } else {
            format!("https://kntcrd.com/{username}/{slug}")
        }
    };
    let cards: Vec<Value> = rows
        .iter()
        .map(|(id, slug, title)| {
            json!({
                "id": id.to_string(),
                "slug": slug,
                "title": title,
                "is_home": home_id.as_deref() == Some(id.to_string().as_str()),
                "url": card_url(slug)
            })
        })
        .collect();
    let home_url = if username.is_empty() {
        Value::Null
    } else {
        json!(format!("https://kntcrd.com/{username}"))
    };
    Ok(json!({
        "username": if username.is_empty() { Value::Null } else { json!(username) },
        "home_url": home_url,
        "home_card_id": home_id,
        "home_card_slug": home_slug,
        "home_card_url": home_slug.as_deref().map(card_url),
        "is_default": stored_id.is_none(),
        "cards": cards
    }))
}

pub async fn set_home_card(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let raw = body
        .get("card_id")
        .or_else(|| body.get("home_card_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if raw.is_empty() || body.get("card_id") == Some(&Value::Null) {
        // Clearing the pick returns the workspace to its default (its first card).
        sqlx::query("DELETE FROM tenant_settings WHERE tenant_id = $1 AND key = 'home_card_id'")
            .bind(tenant_id)
            .execute(&state.pool)
            .await?;
        return Ok(Json(home_card_json(&state, tenant_id).await?));
    }
    let card_id = Uuid::parse_str(raw)
        .map_err(|_| AppError::BadRequest("card_id must be a card id".into()))?;
    let owns: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2 AND is_active)",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await?;
    if !owns {
        return Err(AppError::NotFound("Card not found".into()));
    }
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at) \
         VALUES ($1, $2, 'home_card_id', to_jsonb($3::text), NOW(), NOW()) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($3::text), updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(card_id.to_string())
    .execute(&state.pool)
    .await?;
    Ok(Json(home_card_json(&state, tenant_id).await?))
}

/// `GET /api/v1/kinetic/cards/availability?slug=<slug>&id=<card-id>` — the page editor's live
/// check for a card's own address (kanban t_c2b6713d). The SAME normalisation `create_card` /
/// `update_card` use, so the panel can never say "available" for a name the save would refuse.
/// `id` is optional: when editing, the card's own current address must not make itself unavailable.
pub async fn check_card_slug_availability(
    auth: AuthUser,
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let raw = q.get("slug").map(String::as_str).unwrap_or("");
    let slug = normalise_card_slug(raw);
    if slug.chars().count() < 3 {
        return Ok(Json(json!({
            "available": false,
            "reason": "An address needs at least 3 letters or numbers."
        })));
    }
    // Only count a holder that is NOT this very card, so saving an edit never marks its own
    // address taken (and a renamed card sees the rename as free until the write).
    let exclude: Option<Uuid> = q.get("id").and_then(|v| Uuid::parse_str(v).ok());
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE slug = $1 AND tenant_id = $2 AND ($3::uuid IS NULL OR id <> $3))",
    )
    .bind(&slug)
    .bind(tenant_id)
    .bind(exclude)
    .fetch_one(&state.pool)
    .await?;
    if taken {
        Ok(Json(json!({
            "available": false,
            "reason": "That address is already taken on your account. Try another spelling."
        })))
    } else {
        let username = tenant_username(&state, tenant_id).await.unwrap_or_default();
        Ok(Json(json!({
            "available": true,
            "slug": slug,
            "url": if username.is_empty() {
                format!("https://kntcrd.com/{slug}")
            } else {
                format!("https://kntcrd.com/{username}/{slug}")
            }
        })))
    }
}

/// `GET /api/v1/kinetic/address` — the ONE read the onboarding step and the Settings screen share.
///
/// It answers the whole address story in a single round trip: the workspace's chosen label, the URL
/// to print, whether it is set, a suggestion derived from the workspace name (so a new account is one
/// click from a sane address), the custom domain and its verification state, and what is still
/// missing before a card can be published.
pub async fn get_address(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let settings = sqlx::query_as::<_, (String, String)>(
        "SELECT key, COALESCE(value #>> '{}', '') FROM tenant_settings WHERE tenant_id = $1 \
         AND key IN ('subdomain','custom_domain','custom_domain_status','custom_domain_checked_at')",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    let get = |k: &str| {
        settings
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    // The suggestion is the workspace's own name, folded to the address shape the validator accepts
    // (lower case, runs of anything else → one hyphen, 3-40 chars, never a reserved word — a reserved
    // result falls back to `<slug>-hq` and finally to a neutral label).
    let name: String = sqlx::query_scalar("SELECT name FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    let mut suggested: String = normalise_card_slug(&name).chars().take(40).collect();
    if suggested.chars().count() < 3 {
        suggested = "my-account".to_string();
    }
    if normalize_subdomain(&state.pool, tenant_id, &suggested)
        .await
        .is_err()
    {
        let alt = format!("{suggested}-hq");
        if normalize_subdomain(&state.pool, tenant_id, &alt)
            .await
            .is_ok()
        {
            suggested = alt;
        }
    }
    let subdomain = get("subdomain");
    let custom = get("custom_domain");
    let custom_status = match get("custom_domain_status").as_str() {
        "verified" => "verified",
        "failed" => "failed",
        "" if custom.is_empty() => "none",
        _ => "pending",
    };
    // The home card (David, 2026-12-30): kntcrd.com/<username> sends a visitor to the picked card,
    // default the workspace's first card. Read via the ONE resolver the public redirect uses, so
    // the address screen can never show a card the redirect does not serve.
    let home_slug = home_card_slug(&state, tenant_id).await;
    let cards: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, slug, COALESCE(title, '') FROM kinetic_cards \
         WHERE tenant_id = $1 AND is_active ORDER BY created_at ASC, id ASC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    let card_list: Vec<Value> = cards
        .iter()
        .map(|(id, slug, title)| {
            json!({
                "id": id.to_string(),
                "slug": slug,
                "title": title,
                "is_home": home_slug.as_deref() == Some(slug.as_str()),
                "url": if subdomain.is_empty() {
                    format!("https://kntcrd.com/{slug}")
                } else {
                    format!("https://kntcrd.com/{subdomain}/{slug}")
                }
            })
        })
        .collect();
    Ok(Json(json!({
        "subdomain": subdomain,
        "username": subdomain,
        "url": if subdomain.is_empty() { Value::Null } else { json!(format!("https://kntcrd.com/{subdomain}")) },
        "home_url": if subdomain.is_empty() { Value::Null } else { json!(format!("https://kntcrd.com/{subdomain}")) },
        "cards_base": if subdomain.is_empty() { Value::Null } else { json!(format!("https://kntcrd.com/{subdomain}/")) },
        "workspace_url": if subdomain.is_empty() { Value::Null } else { json!(format!("https://kntcrd.com/{subdomain}")) },
        "card_domain_url": if subdomain.is_empty() { Value::Null } else { json!(format!("https://{subdomain}.kntcrd.com")) },
        "home_card_slug": home_slug,
        "cards": card_list,
        "is_set": !subdomain.is_empty(),
        "suggested": suggested,
        "product_domain": "kntcrd.com",
        "custom_domain": if custom.is_empty() { Value::Null } else { json!(custom) },
        "custom_domain_status": custom_status,
        "custom_domain_checked_at": get("custom_domain_checked_at"),
        "can_publish": !subdomain.is_empty(),
        "publish_blocked_reason": if subdomain.is_empty() {
            json!("Choose your address first — every card link starts with it.")
        } else { Value::Null }
    })))
}
pub async fn get_custom_domain(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // tenant_settings, not the non-existent `settings` table (same bug as the subdomain pair).
    let row = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(value #>> '{}', '') FROM tenant_settings WHERE tenant_id=$1 AND key='custom_domain'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(Json(json!({"custom_domain": row.unwrap_or_default()})))
}
pub async fn set_custom_domain(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // `max_custom_domains` counts the tenant's custom-domain SETTING, and that setting is a
    // singleton row (`tenant_settings` key='custom_domain'), so the count is 0 or 1 — never a
    // collection. Enforcing the limit unconditionally refused the tenant's own second write:
    // measured on the pre-fix binary, a kinetic-pro tenant (max_custom_domains=1) that had claimed
    // its one domain got 402 `Custom domains limit reached (1/1)` when CHANGING it and when
    // CLEARING it, so the setting was frozen for as long as the plan lasted. The limit is a
    // first-claim gate, the same shape WorkflowSwift's `set_account_industry` already uses
    // (`if is_new { enforce… }`): it applies only while this tenant has no domain to manage.
    let has_domain: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM tenant_settings WHERE tenant_id=$1 AND key='custom_domain' AND value IS NOT NULL)",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await?;
    if !has_domain {
        crate::features::enforce_feature_limit(
            &state,
            tenant_id,
            "max_custom_domains",
            "Custom domains",
        )
        .await?;
    }
    let val = body["custom_domain"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if !val.is_empty()
        && (val.contains("://")
            || val.contains('/')
            || !val.contains('.')
            || val.starts_with('.')
            || val.ends_with('.')
            || val.parse::<std::net::IpAddr>().is_ok()
            || !val
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.'))
    {
        return Err(AppError::BadRequest("Invalid custom domain".into()));
    }
    // OUR OWN HOSTS ARE NOT A CUSTOMER'S TO CLAIM (kanban t_25c4a0d0): a workspace cannot point
    // `funnelswift.net` or the card domain at itself — those are the fleet's addresses, and the
    // reconciler would try to write a DNS record over the zone that serves this app.
    if val == PRODUCT_DOMAIN
        || val.ends_with(&format!(".{PRODUCT_DOMAIN}"))
        || val == "kntcrd.com"
        || val.ends_with(".kntcrd.com")
    {
        return Err(AppError::Conflict(
            "That address belongs to FunnelSwift — use a domain you own.".into(),
        ));
    }
    // ONE DOMAIN, ONE ACCOUNT (kanban t_25c4a0d0). Without this, a second workspace could type the
    // first one's LIVE domain: the cron would see the name already points here, and the second
    // account would start receiving the first one's card traffic. First claim wins; the row is the
    // guard (the partial unique index in migration 168 backs it against a race).
    if !val.is_empty() {
        let held: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM tenant_settings WHERE key = 'custom_domain' \
             AND lower(value #>> '{}') = $1 AND tenant_id <> $2)",
        )
        .bind(&val)
        .bind(tenant_id)
        .fetch_one(&state.pool)
        .await?;
        if held {
            return Err(AppError::Conflict(
                "That domain already belongs to another account.".into(),
            ));
        }
    }
    if val.is_empty() {
        // CLEARING is a legitimate edit: the domain leaves the account and nothing else changes.
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
             VALUES ($1,$2,'custom_domain', to_jsonb(''::text), NOW(), NOW())
             ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb(''::text), updated_at = NOW()",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
        for key in [
            "custom_domain_status",
            "custom_domain_token",
            "custom_domain_checked_at",
        ] {
            sqlx::query(
                "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
                 VALUES ($1,$2,$3, to_jsonb(''::text), NOW(), NOW())
                 ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb(''::text), updated_at = NOW()",
            )
            .bind(Uuid::new_v4())
            .bind(tenant_id)
            .bind(key)
            .execute(&state.pool)
            .await?;
        }
        return Ok(Json(
            json!({"message": "Custom domain cleared", "custom_domain": ""}),
        ));
    }
    // A pending claim starts UNVERIFIED, with its own token: verification is a live HTTPS read of
    // `https://<domain>/api/v1/public/address-token` (see `verify_custom_domain`), which proves DNS,
    // TLS and this workspace's routing in one request. Nothing about the card changes until it passes.
    let token = format!("fsv-{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
         VALUES ($1,$2,'custom_domain', to_jsonb($3::text), NOW(), NOW())
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($3::text), updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(&val)
    .execute(&state.pool)
    .await?;
    for (key, value) in [
        ("custom_domain_status", "pending"),
        ("custom_domain_token", token.as_str()),
        ("custom_domain_checked_at", ""),
    ] {
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
             VALUES ($1,$2,$3, to_jsonb($4::text), NOW(), NOW())
             ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($4::text), updated_at = NOW()",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .bind(key)
        .bind(value)
        .execute(&state.pool)
        .await?;
    }
    Ok(Json(json!({
        "message": "Saved — now point the domain here, then press Verify",
        "custom_domain": val,
        "status": "pending",
        // What the customer (or the fleet's own reconciler, when the zone is in our Cloudflare
        // account) must make true before Verify can pass.
        "records": {
            "a": {"type": "A", "name": val, "value": "209.222.97.179", "proxied": true},
            "note": "If this domain's DNS is managed by us, we add the record for you. Otherwise add the A record above, wait for DNS, then press Verify."
        }
    })))
}

/// `POST /api/v1/kinetic/custom-domain/verify` — prove the domain points HERE, live.
///
/// DNS alone cannot answer this on this fleet: every customer zone is Cloudflare-proxied, so an A
/// lookup returns Cloudflare's edge, not this box. The honest proof is the round trip: fetch
/// `https://<domain>/api/v1/public/address-token` and check it carries THIS workspace's token. That
/// single request proves the name resolves to us, TLS to the visitor is valid, the vhost serves the
/// app, and the app resolved the workspace from that hostname.
pub async fn verify_custom_domain(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let domain: Option<String> = sqlx::query_scalar(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
         WHERE tenant_id = $1 AND key = 'custom_domain' AND COALESCE(value #>> '{}', '') <> ''",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(domain) = domain else {
        return Err(AppError::BadRequest(
            "Add your domain first, then press Verify.".into(),
        ));
    };
    let mut token: Option<String> = sqlx::query_scalar(
        "SELECT value #>> '{}' FROM tenant_settings WHERE tenant_id = $1 AND key = 'custom_domain_token'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    if token.as_deref().unwrap_or("").is_empty() {
        let fresh = format!("fsv-{}", Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
             VALUES ($1,$2,'custom_domain_token', to_jsonb($3::text), NOW(), NOW())
             ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($3::text), updated_at = NOW()",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .bind(&fresh)
        .execute(&state.pool)
        .await?;
        token = Some(fresh);
    }
    let expected = token.unwrap_or_default();
    let url = format!("https://{domain}/api/v1/public/address-token");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()?;
    let answer = client.get(&url).send().await;
    let (status, detail) = match answer {
        Ok(resp) if resp.status().is_success() => {
            let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            if body["token"].as_str() == Some(expected.as_str()) {
                ("verified", "Your domain answers here with this workspace's token.")
            } else {
                (
                    "failed",
                    "The domain answers, but it is serving a different workspace. Check that it is added in this account only.",
                )
            }
        }
        Ok(resp) => (
            "failed",
            match resp.status().as_u16() {
                404 => "The domain answers, but not with this workspace. Wait for DNS/our setup, then try again.",
                _ => "The domain answered, but not with this workspace's address service. Try again in a few minutes.",
            },
        ),
        Err(_) => (
            "failed",
            "The domain is not answering yet. Point it here (or wait for our automatic setup), then press Verify again.",
        ),
    };
    let checked_at = chrono::Utc::now().to_rfc3339();
    for (key, value) in [
        ("custom_domain_status", status),
        ("custom_domain_checked_at", checked_at.as_str()),
    ] {
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at)
             VALUES ($1,$2,$3, to_jsonb($4::text), NOW(), NOW())
             ON CONFLICT (tenant_id, key) DO UPDATE SET value = to_jsonb($4::text), updated_at = NOW()",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .bind(key)
        .bind(value)
        .execute(&state.pool)
        .await?;
    }
    Ok(Json(json!({
        "status": status,
        "detail": detail,
        "custom_domain": domain,
        // The product-domain address starts redirecting to the custom domain the moment this says
        // `verified` — that is the whole point of adding one.
        "subdomain_redirects": status == "verified"
    })))
}

/// The verification token, served on every host that claims a workspace
/// (`GET /api/v1/public/address-token`). Public BY CONSTRUCTION and deliberately small: the value is
/// an opaque random token for the workspace the request host belongs to, and knowing it proves
/// nothing except that the caller can reach that hostname. The custom-domain verifier compares it
/// to the token stored for the claiming workspace.
pub async fn address_token(
    axum::extract::Host(host): axum::extract::Host,
    State(state): State<AppState>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if let Some((tenant_id, _)) = host_claim(&state, &host).await {
        if let Ok(Some(token)) = sqlx::query_scalar::<_, String>(
            "SELECT value #>> '{}' FROM tenant_settings \
             WHERE tenant_id = $1 AND key = 'custom_domain_token' AND COALESCE(value #>> '{}', '') <> ''",
        )
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await
        {
            return axum::Json(json!({"token": token})).into_response();
        }
    }
    (
        StatusCode::NOT_FOUND,
        axum::Json(json!({"error": "No address service here"})),
    )
        .into_response()
}

pub async fn get_site_meta(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let row = sqlx::query_as::<_, (Value,)>(
        "SELECT value FROM tenant_settings WHERE tenant_id=$1 AND key='site_meta'",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(Json(row.map(|r| r.0).unwrap_or(json!({}))))
}

pub async fn set_site_meta(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let allowed_keys = [
        "og_title",
        "og_description",
        "og_image",
        "favicon_url",
        "twitter_handle",
        "google_analytics_id",
        "facebook_pixel_id",
        "theme_color",
    ];
    let mut cleaned = serde_json::Map::new();
    if let Some(obj) = body.as_object() {
        for k in allowed_keys {
            if let Some(v) = obj.get(k) {
                cleaned.insert(k.to_string(), v.clone());
            }
        }
    }
    let val = serde_json::Value::Object(cleaned);
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1,$2,'site_meta',$3) ON CONFLICT (tenant_id, key) DO UPDATE SET value=$3"
    ).bind(Uuid::new_v4()).bind(tenant_id).bind(&val).execute(&state.pool).await?;
    Ok(Json(json!({"message": "Saved"})))
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// RECORDED DECISION (kanban t_80649ea9): the STATUS of this public page tracks whether the row
// exists. Before this change every not-found arm answered HTTP 200 with the 353-byte
// "Card not found" page, so an indexer read a dead public URL as a live page and a client could
// not tell a served card from a missing one by the status alone. The arms are now
//   200 — the card row exists (its password / consent / age gate pages included: the card IS
//         there, the visitor just has to pass the gate),
//   404 — the lookup ran and found no row. NOT 410: a slug is a live namespace (the same slug can
//         be created again after a delete) and 410 tells a crawler to drop the URL for good,
//         which would suppress a later card at that slug,
//   500 — the lookup itself failed (DB unreachable / schema drift), deliberately separate from
//         404: if a database blip answered 404 then every live card would look deleted to every
//         crawler at once.
// The not-found BODY is byte-identical to the pre-change one (only the status moves), so nothing
// user-visible changes. Measured live on the container and both public hosts:
// /opt/swift/audits/t_80649ea9/.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The public "card not found" page, served with the status the caller decides.
/// The BODY is the pre-existing one, byte for byte — the plane change is the status alone — and
/// keeping it in ONE place is what stops the 404 (no such card) and 500 (the lookup failed) arms
/// from drifting apart (kanban t_80649ea9).
const CARD_NOT_FOUND_HTML: &str = "<html><body style='background:#0f172a;color:#fff;display:flex;align-items:center;justify-content:center;height:100vh;font-family:sans-serif'><div style='text-align:center'><h1 style='font-size:48px;margin-bottom:8px'>404</h1><p>Card not found</p><a href='https://funnelswift.net/kinetic' style='color:#a855f7'>Create your own →</a></div></body></html>";

fn card_not_found_page(status: StatusCode) -> axum::response::Response {
    (status, axum::response::Html(CARD_NOT_FOUND_HTML)).into_response()
}

/// Build ONE `<iframe sandbox>` for a custom-code block (kanban t_7c3a96d3).
///
/// The code is injected VERBATIM into a minimal document — scripts are ALLOWED (the chatbot/ADA
/// widget use case) — and the WHOLE document is then HTML-attribute-escaped for `srcdoc`. The
/// `sandbox` set carries NO `allow-same-origin`, so the frame gets an OPAQUE origin: its scripts run
/// but cannot reach the parent page, other cards, the console or the parent domain (no parent DOM,
/// no same-origin cookies/storage). `allow-scripts` (the widget must run), `allow-forms` (ADA widgets
/// have forms) and `allow-popups`/`allow-modals` are the only permissions granted. An empty block
/// returns the empty string, so a card with no code renders exactly as it always did.
fn sandboxed_code_frame(code: &str, slot: &str) -> String {
    if code.trim().is_empty() {
        return String::new();
    }
    let doc = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><style>html,body{{margin:0;padding:0;background:transparent;font-family:sans-serif}}</style></head><body>{}</body></html>",
        code
    );
    let escaped = html_escape(&doc);
    let height = if slot == "body" { "360px" } else { "120px" };
    format!(
        "<iframe class=\"cc-embed cc-{slot}\" sandbox=\"allow-scripts allow-forms allow-popups allow-modals\" srcdoc=\"{escaped}\" title=\"custom code\" style=\"width:100%;min-height:{height};border:0;display:block;background:transparent\"></iframe>"
    )
}

pub async fn render_card(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    OriginalUri(uri): OriginalUri,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> axum::response::Response {
    // THE ADDRESS ANSWERS ON THE HOST IT WAS CHOSEN FOR (kanban t_25c4a0d0). Two redirects, both
    // about the workspace's address rather than the card: a retired address sends the visitor to the
    // address that is live now, and a verified CUSTOM DOMAIN takes precedence over the product-domain
    // one (the subdomain's job becomes "point at the customer's own domain"). Neither fires on a
    // custom domain's own traffic or on any fleet host, so there is no way to bounce off canonical.
    if let Some((status, target)) = account_redirect(&state, &host, &uri.to_string()).await {
        let mut resp = axum::response::Response::builder()
            .status(status)
            .header(axum::http::header::LOCATION, target)
            .body(axum::body::Body::empty())
            .unwrap_or_else(|_| axum::response::Response::new(axum::body::Body::empty()));
        // A short-lived redirect must not be cached by the edge for the hours Cloudflare keeps a 301.
        resp.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
        return resp;
    }
    // Extract URL prefix (k/b/c/m/f/h) from the request path
    let path = uri.path().to_string();
    let prefix = path.split('/').nth(1).unwrap_or("k");
    let prefix = if prefix.is_empty() || prefix == slug {
        "k"
    } else {
        prefix
    };
    // kntcrd.com/<username> — THE ACCOUNT'S HOME PATH (David, 2026-12-30). A single path segment on
    // the cards host is a username when a workspace has claimed it; the visitor is sent to that
    // workspace's HOME CARD (the owner's pick, default its first card). A segment that names no
    // username keeps the old single-slug behaviour below so every printed link still resolves.
    let host_clean = clean_host(&host);
    if (host_clean == "kntcrd.com" || host_clean == "www.kntcrd.com") && prefix == "k" {
        if let Some((tid, live)) = username_tenant(&state, &slug).await {
            match home_card_slug(&state, tid).await {
                Some(home) => {
                    let mut loc = format!("https://kntcrd.com/{}/{}", live, home);
                    if let Some(q) = uri.query() {
                        loc.push('?');
                        loc.push_str(q);
                    }
                    return redirect_no_store(StatusCode::FOUND, &loc);
                }
                None => return card_not_found_page(StatusCode::NOT_FOUND),
            }
        }
    }
    render_card_inner(state, host, uri, headers, slug, prefix, None).await
}

/// `GET /u/:username/:slug` — the canonical nested card address `kntcrd.com/<username>/<slug>`
/// (the kntcrd.com vhost rewrites the two-segment path here). The username scopes the lookup to its
/// workspace, so the same card slug in two workspaces is unambiguous at last.
pub async fn render_user_card(
    axum::extract::Path((username, slug)): axum::extract::Path<(String, String)>,
    axum::extract::Host(host): axum::extract::Host,
    OriginalUri(uri): OriginalUri,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> axum::response::Response {
    let username = username.trim().to_lowercase();
    let Some((tid, live)) = username_tenant(&state, &username).await else {
        return card_not_found_page(StatusCode::NOT_FOUND);
    };
    if live != username {
        // A retired username → the live one, so an old nested link keeps reaching its card.
        let mut loc = format!("https://kntcrd.com/{}/{}", live, slug);
        if let Some(q) = uri.query() {
            loc.push('?');
            loc.push_str(q);
        }
        return redirect_no_store(StatusCode::FOUND, &loc);
    }
    render_card_inner(state, host, uri, headers, slug, "k", Some(tid)).await
}

/// The one renderer both card entry points share. `nested_scope` is `Some(tenant)` when the request
/// came through the canonical nested address `kntcrd.com/<username>/<slug>` (the lookup is pinned to
/// that workspace and no old-address redirect fires); `None` is the old single-address route.
async fn render_card_inner(
    state: AppState,
    host: String,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    slug: String,
    prefix: &str,
    nested_scope: Option<Uuid>,
) -> axum::response::Response {
    use sqlx::Row;
    let nested = nested_scope.is_some();
    // THE ADDRESS IS SCOPED TO THE WORKSPACE THE HOST BELONGS TO (kanban t_89f6de9c).
    // Measured 2026-11-28: `c.zaarhub.com/david` answered a card owned by the Swift Admin's
    // Workspace, because this lookup matched the slug on the whole install (`WHERE k.slug = $1`)
    // while a card belongs to a WORKSPACE. The workspace that CLAIMED the host now decides first;
    // only when it holds no such slug does the account-wide card answer (a link printed before
    // this change keeps working) and that fallback is logged below, never silent.
    let scope = match nested_scope {
        Some(t) => Some(t),
        None => request_scope(&state, &host, &headers).await,
    };
    let row = sqlx::query(
        // tenant_plan_subscriptions is the real table — this query used to join a
        // `tenant_plans` table that does not exist, and the error was swallowed by
        // `.unwrap_or(None)` that used to sit below, so EVERY card page rendered "Card not found"
        // (with HTTP 200) and no Kinetic card has ever been publicly viewable.
        //
        // AN ARCHIVED CARD IS NOT A PUBLIC PAGE (kanban t_01430679). Measured live 2026-11-28:
        // `archive_page` set is_active = false and answered "the public page no longer serves",
        // while this page kept answering 200 with the card's full blocks — this statement never
        // read the column, so every agent believed a takedown had happened that had not. The
        // filter below makes an archived card fall through the same arms as a missing one: the
        // retired-address table is consulted (that query filters is_active too) and otherwise the
        // answer is 404 — the status IS the takedown. `src/mcp_guard.rs` fails the build if either
        // half is dropped.
        //
        // NO CROSS-WORKSPACE FALLBACK ON A CLAIMED HOST (2026-12-11). The account-wide fallback above
        // meant that on tenant A's own domain, `/slug-b` rendered tenant B's card when A had no such
        // slug — a cross-tenant read with a guessed slug. The scope is now a filter, not a sort key:
        // a claimed host answers only its own workspace's cards, and anything else is 404. The
        // fallback still applies where there is no scope at all (the product domain), which is the
        // only place it was ever meant to keep a printed link working.
        "SELECT k.id, k.layout_version, k.content_v2, k.password_hash, k.consent_required, k.age_gate_type, k.age_gate_message, k.consent_decline_redirect, k.tenant_id, k.user_id, k.legal_overrides, k.title, k.slug, k.bio, k.bg_color, k.accent_color, k.text_color, k.button_bg_color, k.button_text_color, k.glow_a, k.glow_b, k.button_2_color, k.border_color, k.panel_opacity, k.shadow, k.ignore_palette, k.scheme, k.base_color, k.gradient_type, k.gradient_from, k.gradient_to, k.pattern, k.tagline, k.meta_description, k.seo_title, k.seo_description, k.seo_image, k.seo_noindex, k.seo_keywords, k.avatar_url, k.template_type, k.video_provider, k.video_id, k.layout_blocks, k.linkedin_url, k.twitter_url, k.instagram_url, k.tiktok_url, k.youtube_url, k.facebook_url, k.created_at, k.updated_at, k.is_active, k.motion, k.header_code, k.footer_code, k.body_code, k.cookie_banner_enabled, k.cookie_banner_privacy_url, k.ada_toolbar, k.ada_badge, k.ada_scan, t.affiliate_code, t.settings as tenant_settings, COALESCE(p.features->>'white_label','false') as white_label, COALESCE(p.features->>'remove_branding','false') as remove_branding, EXISTS(SELECT 1 FROM tenant_logos tl WHERE tl.tenant_id = k.tenant_id) AS has_logo FROM kinetic_cards k LEFT JOIN tenants t ON t.id = k.tenant_id LEFT JOIN tenant_plan_subscriptions tp ON tp.tenant_id = k.tenant_id AND tp.status = 'active' LEFT JOIN plans p ON p.id = tp.plan_id WHERE k.slug = $1 AND k.is_active AND ($2::uuid IS NULL OR k.tenant_id = $2) ORDER BY (k.tenant_id = $2) DESC NULLS LAST, k.created_at ASC, k.id LIMIT 1"
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await;
    let row = match row {
        Ok(row) => row,
        Err(e) => {
            // Never swallow this again: a failed lookup used to render exactly like a missing
            // card on the public page, which is how the phantom-table bug hid. It stays logged
            // AND is answered 500 — see the decision block above the function: a database
            // failure must not teach crawlers that live cards are gone.
            tracing::error!("render_card lookup failed for slug '{}': {}", slug, e);
            return card_not_found_page(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    // ── Load global SEO settings for SSO injection ──
    // site_settings.value is NULLABLE with no DEFAULT and this tuple's element is a plain
    // String, so a single NULL row broke the whole read (silently: unwrap_or_default).
    // kanban t_98f5292f.
    let seo_rows: Vec<(String, Value)> = sqlx::query_as::<_, (String, String)>(
        "SELECT COALESCE(key, ''), COALESCE(value::text, '') FROM site_settings WHERE key LIKE 'seo_%'",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("render_card seo settings query failed: {:?}", e))
    .unwrap_or_default()
    .into_iter()
    .map(|(k, raw)| {
        (
            k,
            crate::handlers::site_settings_handler::value_from_text(&raw),
        )
    })
    .collect();
    let mut seo_meta = String::new();
    let mut seo_scripts = String::new();
    for (k, v) in &seo_rows {
        let short = k.strip_prefix("seo_").unwrap_or(k);
        match short {
            "site_name" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!(
                        "<meta property=\"og:site_name\" content=\"{}\">\n",
                        s
                    ));
                }
            }
            "description" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!("<meta name=\"description\" content=\"{}\">\n", s));
                    seo_meta.push_str(&format!(
                        "<meta property=\"og:description\" content=\"{}\">\n",
                        s
                    ));
                }
            }
            "keywords" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!("<meta name=\"keywords\" content=\"{}\">\n", s));
                }
            }
            "og_image" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!("<meta property=\"og:image\" content=\"{}\">\n", s));
                    seo_meta.push_str(&format!(
                        "<meta property=\"twitter:image\" content=\"{}\">\n",
                        s
                    ));
                }
            }
            "twitter_handle" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!("<meta name=\"twitter:site\" content=\"{}\">\n", s));
                    seo_meta.push_str(&format!(
                        "<meta name=\"twitter:creator\" content=\"{}\">\n",
                        s
                    ));
                }
            }
            "site_verification" => {
                if let Some(s) = v.as_str() {
                    seo_meta.push_str(&format!(
                        "<meta name=\"google-site-verification\" content=\"{}\">\n",
                        s
                    ));
                }
            }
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
            "schema_type" => {
                let schema_json = serde_json::to_string(v).unwrap_or_default();
                seo_scripts.push_str(&format!(
                    "<script type=\"application/ld+json\">{}</script>\n",
                    schema_json
                ));
            }
            _ => {}
        }
    }
    // Twitter card type always set
    seo_meta.push_str("<meta property=\"twitter:card\" content=\"summary_large_image\">\n");
    // The canonical URL is emitted once the row is known: on the username model it names the
    // card's workspace (`https://kntcrd.com/<username>/<slug>`), which only the row's tenant can
    // say. It is written right after the row resolves below.

    // Font preconnect for speed
    seo_meta.push_str("<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">\n<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>\n");

    if row.is_none() {
        // A nested kntcrd.com/<username>/<slug> names its workspace, so there is no retired-alias
        // arm for it: a missing card there is simply 404.
        if nested {
            return card_not_found_page(StatusCode::NOT_FOUND);
        }
        // A RETIRED ADDRESS STILL FINDS ITS CARD (migration 136). A customer who renames their card
        // keeps every link already in the world: look the old address up in the alias table and send
        // the reader to the card's CURRENT address. The live lookup above ran FIRST, so an address a
        // DIFFERENT card now owns serves that card and is never hijacked by this arm.
        let retired: Option<(String, Uuid)> = sqlx::query_as(
            "SELECT c.slug, c.tenant_id FROM kinetic_card_slug_aliases a \
             JOIN kinetic_cards c ON c.id = a.card_id \
             WHERE a.old_slug = $1 AND c.is_active \
             ORDER BY (c.tenant_id = $2) DESC NULLS LAST, a.created_at DESC LIMIT 1",
        )
        .bind(&slug)
        .bind(scope)
        .fetch_optional(&state.pool)
        .await
        .unwrap_or(None);
        if let Some((target, alias_tenant)) = retired {
            if let Some(scope) = scope {
                if alias_tenant != scope {
                    tracing::warn!(
                        "card scope fallback (retired address): host '{}' asked for '/{}/{}' but its \
                         workspace {} holds no such retired address; redirecting to the account-wide \
                         card owned by workspace {}",
                        host,
                        prefix,
                        slug,
                        scope,
                        alias_tenant
                    );
                }
            }
            if !target.is_empty() && target != slug {
                // 302, not 301: a retired address may be claimed by a different card later, and a
                // browser must ask again rather than cache this hop for ever. The query string rides
                // along so `?preview=1` and campaign parameters survive the rename. The target is
                // the card's 200 address for THIS host (kanban t_c4fcafa7): the short form on every
                // card vhost, the prefixed form on the funnelswift.net shells that do not route it.
                let alias_username = tenant_username(&state, alias_tenant).await;
                let mut loc = match alias_username.as_deref().filter(|u| !u.is_empty()) {
                    Some(u) if is_product_card_host(&host) => {
                        format!("https://kntcrd.com/{}/{}", u, target)
                    }
                    _ => retired_address_target(&host, prefix, &target),
                };
                if let Some(q) = uri.query() {
                    loc.push('?');
                    loc.push_str(q);
                }
                return (StatusCode::FOUND, [(axum::http::header::LOCATION, loc)]).into_response();
            }
        }
        // 404, not 200 (kanban t_80649ea9): the lookup ran and found no card, so this IS a
        // missing resource. Same bytes as before — only the status moves, so nothing
        // user-visible changes except that a crawler stops treating a dead URL as a live page.
        return card_not_found_page(StatusCode::NOT_FOUND);
    }

    let r = row.unwrap();
    let served_tenant: Uuid = r.try_get::<Uuid, _>("tenant_id").unwrap_or_default();
    let owner_username = tenant_username(&state, served_tenant).await;
    // OLD CARD ADDRESSES KEEP WORKING AS REDIRECTS (David, 2026-12-30). A card's canonical address
    // is now kntcrd.com/<username>/<slug>; every older spelling on a product domain — kntcrd.com/
    // <slug>, the /k /b /c /m /f /h /thank paths, <label>.kntcrd.com/<slug>,
    // <label>.funnelswift.net/<slug> and funnelswift.net/<prefix>/<slug> — 301s there. A verified
    // custom domain is unchanged and keeps serving its own /<slug>.
    if !nested && is_product_card_host(&host) {
        if let Some(uname) = owner_username.as_deref().filter(|u| !u.is_empty()) {
            let mut loc = format!("https://kntcrd.com/{}/{}", uname, slug);
            if let Some(q) = uri.query() {
                loc.push('?');
                loc.push_str(q);
            }
            let mut resp = axum::response::Response::builder()
                .status(StatusCode::MOVED_PERMANENTLY)
                .header(axum::http::header::LOCATION, loc)
                .body(axum::body::Body::empty())
                .unwrap_or_else(|_| axum::response::Response::new(axum::body::Body::empty()));
            resp.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("public, max-age=300"),
            );
            return resp;
        }
    }
    let canonical = html_escape(&canonical_with_username(
        &host,
        prefix,
        &slug,
        owner_username.as_deref(),
    ));
    seo_meta.push_str(&format!(
        "<link rel=\"canonical\" href=\"{}\">\n",
        canonical
    ));
    // KINETIC CARDS V2 DISPATCH (crates/kinetic-cards): a card that has migrated content
    // (layout_version >= 2 with a `content_v2` document) renders on the locked v2 layout instead
    // of the legacy block renderer. Legacy cards (layout_version 1) keep the renderer below, so a
    // pre-backfill install serves every card exactly as it did.
    if r.try_get::<Option<i16>, _>("layout_version")
        .unwrap_or(None)
        .unwrap_or(1)
        >= 2
        && r.try_get::<Option<serde_json::Value>, _>("content_v2")
            .unwrap_or(None)
            .is_some()
    {
        let query = uri
            .query()
            .map(|qs| {
                serde_urlencoded::from_str::<std::collections::HashMap<String, String>>(qs)
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        if let Some(resp) = crate::kinetic_v2::render_v2(&r, &query, &headers, &canonical).await {
            return resp;
        }
    }
    // SAY SO WHEN A BRANDED DOMAIN IS ANSWERING ANOTHER WORKSPACE'S CARD (t_89f6de9c). The
    // fallback exists so links printed before addresses were scoped keep working; it must never
    // be silent, or the same cross-workspace render is rediscovered as a fresh defect.
    let served_tenant: Uuid = r.try_get::<Uuid, _>("tenant_id").unwrap_or_default();
    if let Some(scope) = scope {
        if served_tenant != scope {
            tracing::warn!(
                "card scope fallback: host '{}' asked for '/{}/{}' but its workspace {} holds no \
                 such card; serving the account-wide card owned by workspace {}",
                host,
                prefix,
                slug,
                scope,
                served_tenant
            );
        }
    }
    // ── Custom code (header / footer / body) — kanban t_7c3a96d3 ──
    // Scripts ARE allowed, so the stored code is verbatim. It renders ONLY when BOTH gates pass:
    //   (1) the plan grants the `custom_code` flag, and (2) this request is on the card's VERIFIED
    //   custom domain — never a *.kntcrd.com subdomain, never the shared funnelswift redirect host.
    // On any fallback host the code is NEITHER rendered NOR dropped: it stays on the row and the
    // editor explains why it is not visible there. Each block renders in its OWN <iframe sandbox>
    // (opaque origin — no allow-same-origin), so a malicious script cannot reach this page, other
    // cards, the console or the parent domain.
    let header_code: Option<String> = r.try_get("header_code").unwrap_or(None);
    let footer_code: Option<String> = r.try_get("footer_code").unwrap_or(None);
    let body_code: Option<String> = r.try_get("body_code").unwrap_or(None);
    let has_custom_code = header_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || footer_code.as_deref().is_some_and(|s| !s.trim().is_empty())
        || body_code.as_deref().is_some_and(|s| !s.trim().is_empty());
    let public_host = clean_host(
        headers
            .get("x-forwarded-host")
            .and_then(|v| v.to_str().ok())
            .filter(|h| !h.trim().is_empty())
            .unwrap_or(&host),
    );
    let on_custom_domain = has_custom_code
        && verified_custom_domain(&state, served_tenant)
            .await
            .is_some_and(|domain| domain == public_host);
    let render_custom_code = on_custom_domain
        && crate::features::enforce_feature_flag(
            &state,
            served_tenant,
            "custom_code",
            "Custom code",
        )
        .await
        .is_ok();
    // Each block renders in its OWN sandboxed frame (or the empty string), so a card with no code —
    // or one served on a fallback host — renders exactly as it always did.
    let (custom_header_html, custom_body_html, custom_footer_html) = if render_custom_code {
        (
            sandboxed_code_frame(header_code.as_deref().unwrap_or(""), "header"),
            sandboxed_code_frame(body_code.as_deref().unwrap_or(""), "body"),
            sandboxed_code_frame(footer_code.as_deref().unwrap_or(""), "footer"),
        )
    } else {
        (String::new(), String::new(), String::new())
    };

    // ── Load tenant-level site meta (overrides card-level OG tags for their subdomain) ──
    let tenant_id_for_meta: Uuid = r.try_get::<Uuid, _>("tenant_id").unwrap_or_default();
    let tenant_site_meta: Value = sqlx::query_as::<_, (Value,)>(
        "SELECT value FROM tenant_settings WHERE tenant_id=$1 AND key='site_meta'",
    )
    .bind(tenant_id_for_meta)
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None)
    .map(|r| r.0)
    .unwrap_or(json!({}));
    // kanban t_747b4dd6: the card TYPE (`kinetic_cards.template_type`) decides no LAYOUT in this
    // renderer — the page draws from `theme` / the colour columns / `layout_blocks`, and the
    // per-archetype styling lives in the served SPA's editor preview. It IS read now for one
    // non-layout decision (kanban t_e669b079): a digital business card has a fixed shape, so its
    // lead form is always drawn as the pop-up and never inline (David, 2026-12-11).
    // Branding badge logic (ARCHITECTURE 4.18): the badge is PLAN-GATED, not toggle-gated. A
    // workspace whose plan includes branding removal (`remove_branding`, or the `white_label`
    // superset) serves NO badge — the markup is simply absent, so hiding it with CSS is impossible.
    // Every other plan (the free tiers, Capture Starter) keeps the badge.
    let page_template_type: String = r.try_get("template_type").unwrap_or_default();
    // A DIGITAL BUSINESS CARD is the canonical `business_card` type OR the legacy theme id
    // `biz_executive` (three live /david cards). Both render the same fixed card shape and get the
    // docked "Save contact" button + always-on call-back form (David, 2026-12-28).
    let is_business_card = crate::card_types::is_business_card(&page_template_type);
    let is_white_label: String = r.try_get("white_label").unwrap_or_else(|_| "false".into());
    let has_remove_branding: String = r
        .try_get("remove_branding")
        .unwrap_or_else(|_| "false".into());
    let plan_hides_badge = is_white_label == "true" || has_remove_branding == "true";
    // THE TENANT'S OWN CHOICE (David, 2026-12-28: "the user should be able to toggle that powered
    // by"). The badge stays plan-gated by default — a branding-removal plan serves none — but a
    // workspace on such a plan can choose to SHOW it, and a workspace that shows it can switch it
    // off only when its plan allows branding removal. The choice is the `hide_branding_badge`
    // tenant setting (a plain boolean) that the Settings screen writes:
    //   true  -> hidden (needs the plan's remove_branding/white_label; a free plan cannot hide it)
    //   false -> shown, even on a branding-removal plan
    //   absent-> the plan decides (byte-identical to the behaviour before this arm existed)
    let hide_branding_badge: Option<bool> = sqlx::query_scalar::<_, String>(
        "SELECT lower(value #>> '{}') FROM tenant_settings \
          WHERE tenant_id = $1 AND key = 'hide_branding_badge'",
    )
    .bind(tenant_id_for_meta)
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None)
    .map(|v| v == "true" || v == "1");
    let show_branding = match hide_branding_badge {
        Some(true) => !plan_hides_badge,
        Some(false) => true,
        None => !plan_hides_badge,
    };
    let affiliate_code: Option<String> = r.try_get("affiliate_code").unwrap_or(None);
    let title: String = html_escape(&r.try_get::<String, _>("title").unwrap_or_default());
    let bio: String = html_escape(&r.try_get::<String, _>("bio").unwrap_or_default());
    let bg: String = r.try_get("bg_color").unwrap_or_default();
    let accent: String = r.try_get("accent_color").unwrap_or_default();
    let text: String = r.try_get("text_color").unwrap_or_default();
    let gradient_type: String = r.try_get("gradient_type").unwrap_or_default();
    let gradient_from: String = r.try_get("gradient_from").unwrap_or_default();
    let gradient_to: String = r.try_get("gradient_to").unwrap_or_default();
    // ── Colour controls (David, 2026-12-30) ─────────────────────────────────────────────────
    // glow_a / glow_b: the two glows behind the card. button_2_color: where the main button
    // fades to. border_color: the outline of panels and rows. panel_opacity: 40 see-through to
    // 100 solid. shadow: 0..100. ignore_palette opts this card out of the workspace brand
    // palette (tenant_settings key brand_palette), which fills the colours the card itself has
    // not set (a value still at the column default counts as not set).
    let card_tenant_id: Uuid = r.try_get("tenant_id").unwrap_or_default();
    let stored_colour = |key: &str| -> Option<String> {
        r.try_get::<Option<String>, _>(key)
            .unwrap_or(None)
            .map(|v| v.trim().to_string())
            .filter(|v| crate::color_scheme::valid_hex(v))
    };
    let ignore_palette: bool = r
        .try_get::<Option<bool>, _>("ignore_palette")
        .unwrap_or(None)
        .unwrap_or(false);
    let palette: Vec<String> = if ignore_palette {
        Vec::new()
    } else {
        brand_palette_for(&state, card_tenant_id).await
    };
    let pal_main = palette
        .first()
        .and_then(|h| kinetic_cards::theme::Rgb::parse(h));
    let pal_second = palette
        .get(1)
        .and_then(|h| kinetic_cards::theme::Rgb::parse(h));
    // The workspace brand palette, when saved and this card has not opted out (ignore_palette),
    // drives the card's accent and the colours the card has not set itself (glow colours, button
    // fade, outline) — "Use on all my cards" then shows on every card that has not ticked "This
    // card uses its own colours". A colour the card picked in the Colours panel (glow_a / glow_b
    // / button_2_color / border_color stored non-NULL) still wins.
    let mut accent = accent;
    if let Some(main) = pal_main {
        accent = main.hex();
    }
    let button_2: Option<String> =
        stored_colour("button_2_color").or_else(|| pal_second.map(|s| s.hex()));
    let glow_a: String = stored_colour("glow_a")
        .or_else(|| pal_main.map(|m| m.hex()))
        .unwrap_or_else(|| accent.clone());
    let glow_b: String = stored_colour("glow_b")
        .or_else(|| pal_second.map(|s| s.hex()))
        .unwrap_or_else(|| accent.clone());
    let border_color: Option<String> = stored_colour("border_color").or_else(|| {
        // The palette's outline: the page's surface leaned 45% toward the second brand colour.
        pal_second.map(|second| {
            kinetic_cards::theme::Rgb::parse(&bg)
                .unwrap_or(kinetic_cards::theme::Rgb(18, 18, 18))
                .mix(second, 0.45)
                .hex()
        })
    });
    let panel_opacity: Option<i16> = r
        .try_get::<Option<i16>, _>("panel_opacity")
        .unwrap_or(None)
        .map(|o| o.clamp(kinetic_cards::theme::PANEL_MIN as i16, 100));
    let shadow: Option<i16> = r
        .try_get::<Option<i16>, _>("shadow")
        .unwrap_or(None)
        .map(|sh| sh.clamp(0, 100));
    // Glow strength: as strong as it can be while text over the glow still reads at 4.5:1
    // (26% on dark pages, 10% on light ones, lowered as needed) — the theme's own rule.
    let g_rgb = |h: &str| kinetic_cards::theme::Rgb::parse(h);
    let page_top = g_rgb(&bg).unwrap_or(kinetic_cards::theme::Rgb(18, 18, 18));
    let page_ink = g_rgb(&text).unwrap_or(kinetic_cards::theme::Rgb(255, 255, 255));
    let ga = g_rgb(&glow_a).unwrap_or(page_ink);
    let gb = g_rgb(&glow_b).unwrap_or(page_ink);
    let glow_pct =
        kinetic_cards::theme::glow_safe(page_top, page_ink, ga, gb, page_top.luminance() > 0.5);
    let alpha_hex = |pct: f64| -> String {
        format!(
            "{:02x}",
            (pct * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8
        )
    };
    let glow_css = format!(
        "radial-gradient(circle at 30% 35%, {}{} 0%, transparent 62%),radial-gradient(circle at 72% 68%, {}{} 0%, transparent 60%)",
        ga.hex(),
        alpha_hex(f64::from(glow_pct)),
        gb.hex(),
        alpha_hex(f64::from(glow_pct) * 0.8)
    );
    // The main button fades from its colour to the fade colour when one is set.
    let cta_bg = match button_2.as_deref() {
        Some(b2) if !b2.is_empty() => format!("linear-gradient(135deg,{accent} 0%,{b2} 100%)"),
        _ => accent.clone(),
    };
    let pattern: String = r.try_get("pattern").unwrap_or_default();
    let avatar_raw: Option<String> = r
        .try_get::<Option<String>, _>("avatar_url")
        .unwrap_or(None)
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty());
    let avatar: Option<String> = r
        .try_get::<Option<String>, _>("avatar_url")
        .unwrap_or(None)
        .map(|a| html_escape(&a));
    let tagline: Option<String> = r
        .try_get::<Option<String>, _>("tagline")
        .unwrap_or(None)
        .map(|t| html_escape(&t));
    let card_id: Uuid = r.try_get("id").unwrap_or_default();

    // ── Card-level password gate (plan feature `has_card_gating`) ──────────────────
    // Migration 024 added kinetic_cards.password_hash / consent_required / age_gate_*,
    // but nothing ever read them: the "Card Gating" feature sold on Suite + Agency was
    // never delivered. This honours the password half of it.
    // NULL or empty (the default for every pre-existing card) => no gate, so behaviour
    // is byte-identical for cards that never set a password.
    // NOTE: the *setter* (and the editor UI) is still open — see
    // /opt/swift/audits/funnelswift/FunnelSwift-feature-verification-2026-09-20.md.
    // The plan flag is enforced by the setter; rendering honours any hash that exists.
    let card_password_hash: Option<String> = r
        .try_get::<Option<String>, _>("password_hash")
        .unwrap_or(None)
        .filter(|h| !h.trim().is_empty());
    if let Some(phc) = card_password_hash.as_deref() {
        let cookie_name = format!("kc_gate_{}", card_id.simple());
        let expected = card_unlock_token(&state.jwt_secret, &card_id, phc);
        let presented = headers
            .get(axum::http::header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| cookie_lookup(raw, &cookie_name));
        if presented.as_deref() != Some(expected.as_str()) {
            return axum::response::Html(render_password_gate(&title)).into_response();
        }
    }

    // ── Consent + age gate — the other half of the same `has_card_gating` feature ──
    // Migration 024 added consent_required / age_gate_type / age_gate_message /
    // consent_decline_redirect and nothing ever read them either, so the feature sold on
    // Suite + Agency shipped with only its password half. Every pre-existing card has
    // consent_required = false and age_gate_type NULL, which is why this whole block is
    // skipped for them and their pages render exactly as before.
    // Consent is evaluated first and the age gate only after it passes, so a card with
    // both is two sequential interstitials (consent -> reload -> age -> reload -> card).
    let consent_required: bool = r
        .try_get::<Option<bool>, _>("consent_required")
        .unwrap_or(None)
        .unwrap_or(false);
    let age_gate_type: String = r
        .try_get::<Option<String>, _>("age_gate_type")
        .unwrap_or(None)
        .unwrap_or_default()
        .trim()
        .to_string();
    // Per-page "hide from search" (kanban t_c2b6713d). NOT NULL DEFAULT false, so a plain bool;
    // read here so the noindex decision below can fold it into the gated-page rule.
    let seo_noindex: bool = r.try_get::<bool, _>("seo_noindex").unwrap_or(false);
    // The only message column migration 024 defined; shown on whichever interstitial
    // renders when the owner set one, with a per-gate default otherwise.
    let gate_message: String = r
        .try_get::<Option<String>, _>("age_gate_message")
        .unwrap_or(None)
        .unwrap_or_default();
    // Never trust a stored redirect: `safe_redirect_target` accepts only http(s), so a
    // javascript:/data: value that somehow reached the column is rendered as "no target".
    let decline_redirect: String = r
        .try_get::<Option<String>, _>("consent_decline_redirect")
        .unwrap_or(None)
        .unwrap_or_default();
    let decline_target: Option<&str> = safe_redirect_target(&decline_redirect);

    // Interstitial copy: the owner's message when they set one, otherwise the per-gate
    // default (18+ and 21+ get their own wording).
    let consent_msg = if gate_message.trim().is_empty() {
        "We need your consent before showing this page.".to_string()
    } else {
        gate_message.clone()
    };
    let age_msg = if gate_message.trim().is_empty() {
        age_gate_default_message(&age_gate_type).to_string()
    } else {
        gate_message.clone()
    };

    // Consent gate — cookie value is bound to the gate's *configuration* (the configured
    // decline target), so reconfiguring the gate invalidates outstanding consent cookies
    // exactly like rotating a password invalidates the password cookie.
    if consent_required {
        let cookie_name = format!("kc_consent_{}", card_id.simple());
        let expected = card_unlock_token(
            &state.jwt_secret,
            &card_id,
            &consent_gate_signature(&decline_redirect),
        );
        let presented = headers
            .get(axum::http::header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| cookie_lookup(raw, &cookie_name));
        if presented.as_deref() != Some(expected.as_str()) {
            let action = format!("/api/v1/kinetic/cards/{}/gate", card_id);
            return axum::response::Html(render_gate_interstitial(
                &title,
                "consent",
                &consent_msg,
                &action,
                decline_target,
                "No problem — this page will not be shown.",
            ))
            .into_response();
        }
    }

    // Age gate — 'none' (the default) and any unexpected value mean "no age gate", so a
    // bad value can never silently keep rendering an interstitial.
    if is_age_gate_type(&age_gate_type) {
        let cookie_name = format!("kc_age_{}", card_id.simple());
        let expected = card_unlock_token(
            &state.jwt_secret,
            &card_id,
            &age_gate_signature(&age_gate_type),
        );
        let presented = headers
            .get(axum::http::header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| cookie_lookup(raw, &cookie_name));
        if presented.as_deref() != Some(expected.as_str()) {
            let action = format!("/api/v1/kinetic/cards/{}/gate", card_id);
            return axum::response::Html(render_gate_interstitial(
                &title,
                "age",
                &age_msg,
                &action,
                decline_target,
                &age_msg,
            ))
            .into_response();
        }
    }

    // A PROTECTED PAGE IS NEVER INDEXABLE (David, 2026-12-11 — kanban t_78c342b5). A page behind
    // a password, a consent ask or an age gate is not public content: a search result that opens
    // into a gate wastes the crawl and can surface a private link's title. The gate screens
    // already carry noindex; this makes the REAL page carry it too, whichever gate is configured.
    if card_password_hash.is_some()
        || consent_required
        || is_age_gate_type(&age_gate_type)
        || seo_noindex
    {
        seo_meta.push_str("<meta name=\"robots\" content=\"noindex,nofollow\">\n");
    }

    let _video_provider: Option<String> = r.try_get("video_provider").unwrap_or(None);
    let _video_id: Option<String> = r.try_get("video_id").unwrap_or(None);

    // Powered-by badge (ARCHITECTURE 4.18). Two lines — "Powered by FunnelSwift" + "Claim your own
    // <surface>" — where <surface> is the CARD'S TYPE (bio link / digital business card / micro
    // page / kinetic card), and the whole badge links to the signup page (with the workspace's
    // `?ref=` affiliate code when one is set). The markup is built by ONE function and emitted
    // only when the plan/tenant says so (see `show_branding` above) — absent markup, never a
    // CSS-hidden one.
    let branding_html = if show_branding {
        let url = if let Some(ref code) = affiliate_code {
            format!("https://funnelswift.net/signup?ref={}", code)
        } else {
            "https://funnelswift.net/signup".to_string()
        };
        branding_badge_html(surface_for_card_type(&page_template_type), &url)
    } else {
        String::new()
    };

    let av_html = if let Some(ref a) = avatar {
        if a.is_empty() {
            String::new()
        } else {
            // The pulsing glow is a wrapper `::after`, not a box-shadow animation on the image:
            // a keyframed box-shadow repaints on every frame, while this one moves by `transform`
            // and `opacity` only — the compositor's own work (kanban t_c0327f61's performance guard).
            format!(
                "<span class='av-wrap'><img src='{}' class='av' alt='' onerror=\"this.style.display='none'\"></span>",
                a
            )
        }
    } else {
        String::new()
    };
    let tag_html = if let Some(ref t) = tagline {
        if t.is_empty() {
            String::new()
        } else {
            format!("<p class='tag'>{}</p>", t)
        }
    } else {
        String::new()
    };
    let bio_html = if !bio.is_empty() {
        format!("<p class='bio'>{}</p>", bio)
    } else {
        String::new()
    };
    // ── layout_blocks → REAL server-side markup (kanban t_f1a4f9df) ────────────────
    // Before this, both `cta_html` and `social_html` were built as `String::new()` with the
    // comment "pulled from layout_blocks by front-end JS". There is no such JS — the page's only
    // `<script>` is the inline tracker — so a card whose blocks carry a configured `lead_form`
    // served a page with zero `<form>`/`<input>`/`<button>`, while the served guide promises
    // "Kinetic Card Forms — Visitors submit their info directly through the card".
    // `crate::card_blocks::render` is strictly additive: a card with no renderable block gets
    // three empty strings, so its page is byte-identical to what it was before.
    let mut layout_blocks: Value = r
        .try_get::<Option<Value>, _>("layout_blocks")
        .unwrap_or(None)
        .unwrap_or(Value::Null);
    // THE PROFILE PICTURE FOLLOWS THE BUSINESS-CARD BLOCK (David, 2026-12-28: "I want to be able
    // to put my profile picture there"). The console's "Avatar/Logo URL" field writes the card's
    // `avatar_url`, which the page header used to render. A card whose layout carries a
    // business_card block has no page header any more (the block IS the card), so the picture
    // would vanish — hand the card's picture to the block, which reads its own `avatar_url`.
    if let (Some(a), Some(arr)) = (avatar_raw.as_ref(), layout_blocks.as_array_mut()) {
        for b in arr.iter_mut() {
            if b.get("type").and_then(|t| t.as_str()) == Some("business_card") {
                let has = b
                    .get("avatar_url")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !has {
                    if let Some(o) = b.as_object_mut() {
                        o.insert("avatar_url".to_string(), json!(a));
                    }
                }
            }
        }
    }
    // The card's own CTA buttons. `kinetic_buttons` is the only button writer the product gives an
    // owner a UI for (the editor's "CTA buttons" box POSTs {label,url}); its rows had no renderer
    // on the public page either. Measured 0 rows on 2026-09-26, so this is additive for every
    // live card, and an error here must not take the page down with it.
    let button_rows = sqlx::query(
        "SELECT label, COALESCE(destination_url, '') AS destination_url, action_type FROM kinetic_buttons WHERE card_id = $1 ORDER BY sort_order, created_at",
    )
    .bind(card_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_else(|e| {
        tracing::error!("render_card buttons query failed for card '{}': {}", card_id, e);
        Vec::new()
    });
    let card_buttons: Vec<crate::card_blocks::CardButton> = button_rows
        .iter()
        .map(|b| crate::card_blocks::CardButton {
            label: b.try_get::<String, _>("label").unwrap_or_default(),
            url: b
                .try_get::<String, _>("destination_url")
                .unwrap_or_default(),
            action_type: b.try_get::<String, _>("action_type").unwrap_or_default(),
        })
        .collect();
    // The block CSS is derived from the card's own accent; a blank/invalid value falls back to the
    // app's default accent rather than emitting a broken declaration.
    let block_accent =
        crate::card_blocks::safe_css_fragment(&accent).unwrap_or_else(|| "#6366f1".to_string());
    // The person's name (the card title) and the company (the avatar block's catchphrase, which
    // moves off the circle and onto the role line on a business card) — handed to the block
    // renderer so the photo circle falls back to INITIALS and the role line reads "Title · Company".
    let card_name = r.try_get::<String, _>("title").unwrap_or_default();
    let card_company = layout_blocks
        .as_array()
        .and_then(|a| {
            a.iter().find(|b| {
                matches!(
                    b.get("type").and_then(|t| t.as_str()),
                    Some("avatar") | Some("logo_mark")
                )
            })
        })
        .and_then(|b| {
            ["catchphrase", "name"]
                .iter()
                .find_map(|k| b.get(*k).and_then(|v| v.as_str()))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default();
    // The card's own sub-paths (Save contact, lead form) on the address the visitor is using:
    // a nested kntcrd.com/<username>/<slug> page keeps them under that address (David, 2026-12-30).
    let public_base = if nested && is_product_card_host(&host) {
        match owner_username.as_deref().filter(|u| !u.is_empty()) {
            Some(u) => format!("/{}/{}", u, slug),
            None => format!("/k/{}", slug),
        }
    } else {
        format!(
            "/{}/{}",
            if matches!(prefix, "k" | "b" | "m" | "c" | "f" | "h") {
                prefix
            } else {
                "k"
            },
            slug
        )
    };
    // TURNSTILE (kanban t_567b4c37): a FIRST-PARTY legacy card page (funnelswift.net,
    // app.funnelswift.net, kntcrd.com, swiftsoftware.net) carries the Turnstile widget INSIDE its
    // lead form, so the widget's hidden `cf-turnstile-response` input is posted with the form and
    // the card script sends it as `turnstile_token` (`kinetic_v2::lead_route` verifies it). A
    // custom-domain card is not on the sitekey's domain list, so it renders NO widget and relies
    // on the honeypot, the submit timer and the per-IP limit.
    let turnstile_widget = if crate::form_guard::host_is_first_party(&host) {
        crate::form_guard::turnstile_widget_html()
    } else {
        String::new()
    };
    // A `calendar_link` block with no URL of its own links to the workspace's CoreSwift booking
    // page (David, 2027-01-01: the block goes DIRECTLY to CoreSwift — one path, no third-party
    // calendar to paste). Resolved only when such a block is on the card; `booking_page_url`
    // caches the answer for five minutes so a public page view is not a CoreSwift call each time.
    let mut calendar_url = String::new();
    if let Some(hint) = crate::card_blocks::core_calendar_needed(&layout_blocks) {
        if let Some(u) =
            crate::coreswift::booking_page_url(&state.pool, served_tenant, hint.as_deref()).await
        {
            calendar_url = u;
        }
    }
    let blocks = crate::card_blocks::render(
        &layout_blocks,
        &card_buttons,
        &crate::card_blocks::BlockOptions {
            calendar_url: &calendar_url,
            accent: &block_accent,
            bg: &bg,
            text: &text,
            business_card: is_business_card,
            card_name: &card_name,
            card_avatar: avatar_raw.as_deref().unwrap_or(""),
            company: &card_company,
            turnstile_widget: &turnstile_widget,
            // The "Save contact" button downloads from the page's OWN address, exactly as the lead
            // form posts to it (nested card addresses keep their own sub-paths).
            vcard_href: &format!("{public_base}/vcard"),
            // The form posts to the page's OWN prefix (`/k/<slug>/lead` on a `/k/` page), which is
            // the route that page was served from — all six prefixes are registered and proven.
            // `/thank/:slug` renders this same card but has NO `:slug/lead` route of its own, so it
            // uses the canonical `/k/` one: `submit_lead` resolves the card from the SLUG, and a
            // form that posts to an unregistered path would 404 the visitor's submission.
            lead_action: &format!("{public_base}/lead"),
        },
    );
    if !blocks.rendered.is_empty() {
        // The audit trail for "the served page renders the card's blocks": one line naming the
        // block types that actually produced markup for this card.
        tracing::debug!(
            "render_card '{}': rendered blocks {:?} (lead_form: {})",
            slug,
            blocks.rendered,
            blocks.has_lead_form
        );
    }
    let blocks_section = blocks.section;
    let mut blocks_css = blocks.css;
    blocks_css.push_str(&crate::card_blocks::depth_css(
        &block_accent,
        &bg,
        &crate::card_blocks::DepthStyle {
            button_2: button_2.clone(),
            border: border_color.clone(),
            panel_opacity,
            shadow,
        },
    ));
    let blocks_script = blocks.script;
    // Both of these stay empty on purpose: the block markup above is the thing that fills the
    // CTA/social slots the page used to leave to a front-end renderer that never existed.
    let cta_html = String::new();

    let bg_gradient = crate::color_scheme::background_css(
        &gradient_type,
        &gradient_from,
        &gradient_to,
        &accent,
        &bg,
    );
    // The chosen low-opacity surface treatment. `pattern_css` returns the background-image plus the
    // fixed, deliberately faint opacity it must render at (patterns never fight the text).
    let (pattern_bg, pattern_opacity) = crate::color_scheme::pattern_css(&pattern);
    let pattern_rule = if pattern_bg.is_empty() {
        String::new()
    } else {
        format!(
            ".pattern{{position:fixed;inset:0;z-index:0;opacity:{};background-image:{};background-size:24px 24px;pointer-events:none}}",
            pattern_opacity, pattern_bg
        )
    };

    // ── The owner's MOTION choice (kanban t_c0327f61) ──────────────────────────────────────────
    // Movement on the public page is the CARD's own data, so switching it needs no deploy:
    //   off    — a still page, no keyframes and no transitions at all;
    //   subtle — the look every card served before this column existed (fade-in + the 60ms
    //            entrance stagger), which is why it is the default;
    //   lively — subtle plus a very slow, transform-only gradient drift behind the card.
    // The visitor's own `prefers-reduced-motion: reduce` always wins, whatever this says: that is
    // an accessibility requirement, not a setting (see the stylesheet below).
    let motion = crate::color_scheme::normalise_motion(
        &r.try_get::<Option<String>, _>("motion")
            .unwrap_or(None)
            .unwrap_or_default(),
    );

    // kanban t_114b706b — the card's OWN social links. `kinetic_cards` has six `*_url` columns,
    // the editor has always sent all six on every save, and NOTHING bound or read any of them:
    // this slot was hard-coded empty while `.socials`/`.s-icon` CSS sat in the page waiting for
    // content. The columns are the social links now, and the (legacy) `social_links` request key
    // no longer has anything to do with them.
    let mut social_items: Vec<Value> = Vec::new();
    for (col, label) in SOCIAL_COLUMNS.iter() {
        if let Some(v) = r
            .try_get::<Option<String>, _>(*col)
            .ok()
            .flatten()
            .filter(|v| !v.trim().is_empty())
        {
            social_items.push(json!({ "platform": label, "url": v }));
        }
    }
    let social_html = crate::card_blocks::social_links_row(&social_items);

    // A BUSINESS-CARD BLOCK IS THE CARD (David, 2026-12-28: "It has my name twice and it looks
    // tacky"). The page-level header printed the same name a second time above a block that
    // already renders the name, title, bio, contact rows and Save contact. When the layout
    // carries a business_card block, that block IS the card: the duplicate header shell is not
    // emitted at all.
    let has_business_card_block = layout_blocks
        .as_array()
        .map(|a| {
            a.iter()
                .any(|b| b.get("type").and_then(|t| t.as_str()) == Some("business_card"))
        })
        .unwrap_or(false);
    let page_head = if has_business_card_block {
        String::new()
    } else {
        format!(
            "<div class=\"card\">\n{av_html}\n<h1>{title}</h1>\n{tag_html}\n{bio_html}\n{cta_html}\n{social_html}\n</div>"
        )
    };

    // SAVE CONTACT, DOCKED (David, 2026-12-28). A full-width button pinned to the bottom of the
    // page column, fading into the page colour behind it, that saves the person's contact file.
    // Every business card gets it (both the `business_card` block shape and the legacy block
    // cards), so tapping "Save contact" on a phone opens Add-contact with the fields filled.
    let save_contact_dock = if is_business_card {
        let dock_href = format!("{public_base}/vcard");
        format!(
            "<div class=\"kc-dock\"><a class=\"kc-save-btn\" href=\"{}\" download>Save contact</a></div>",
            html_escape(&dock_href)
        )
    } else {
        String::new()
    };

    // ── Tenant site meta overrides for OG tags ──
    // MEASURED 2026-11-28: all four live cards served `og:description content=""` while the page
    // itself printed the card's tagline, so every share of a card went out with no description at
    // all. Two causes, both here:
    //   * the chain stopped at `meta_description` (which these cards never set) and never looked at
    //     the tagline/bio the page already renders; and
    //   * `title`/`meta_desc` arrive ALREADY html-escaped — they are escaped for the page body a few
    //     lines above — and both were escaped a SECOND time into the meta tags, so a title carrying
    //     `&` reached the crawler as `&amp;`.
    // Both fixed in one place: read RAW values, walk meta → tagline → bio → a neutral sentence that
    // names the card, and escape exactly once.
    let raw_title = r.try_get::<String, _>("title").unwrap_or_default();
    let raw_meta_description = r
        .try_get::<Option<String>, _>("meta_description")
        .unwrap_or(None)
        .unwrap_or_default();
    let raw_tagline = r
        .try_get::<Option<String>, _>("tagline")
        .unwrap_or(None)
        .unwrap_or_default();
    let raw_bio = r.try_get::<String, _>("bio").unwrap_or_default();
    // Per-page SEO (kanban t_c2b6713d): the page's OWN search title/description/share-image/keywords.
    // An empty field is NOT a value — each falls back to the page's own content below, so an
    // untouched page still ships real tags rather than empty ones.
    let raw_seo_title = r
        .try_get::<Option<String>, _>("seo_title")
        .unwrap_or(None)
        .unwrap_or_default();
    let raw_seo_description = r
        .try_get::<Option<String>, _>("seo_description")
        .unwrap_or(None)
        .unwrap_or_default();
    let raw_seo_image = r
        .try_get::<Option<String>, _>("seo_image")
        .unwrap_or(None)
        .unwrap_or_default();
    let raw_seo_keywords = r
        .try_get::<Option<String>, _>("seo_keywords")
        .unwrap_or(None)
        .unwrap_or_default();
    // The share-image fallback chain's page image (the card's avatar) and account logo, for
    // seo_image -> page photo -> page image -> account logo -> tenant og_image -> generated preview
    // (see the chain where og:image is built below).
    let raw_avatar = r
        .try_get::<Option<String>, _>("avatar_url")
        .unwrap_or(None)
        .unwrap_or_default();
    let has_logo: bool = r.try_get::<bool, _>("has_logo").unwrap_or(false);
    let tenant_id: Option<Uuid> = r.try_get("tenant_id").ok();
    // Legal Library (fleet standard 2026-12-15): the card's own override (legal_overrides jsonb) and
    // its owner (user_id) feed the ONE resolver; the footer resolves at RUNTIME, so editing the
    // account default updates every card that has not overridden it, with no redeploy.
    let card_user_id: Option<Uuid> = r.try_get("user_id").ok().flatten();
    let card_legal_overrides: Option<Value> = r.try_get("legal_overrides").ok().flatten();
    let legal_footer = match tenant_id {
        Some(tid) => {
            crate::handlers::legal_library::legal_footer(
                &state.pool,
                tid,
                card_legal_overrides.as_ref(),
                card_user_id,
            )
            .await
        }
        None => String::new(),
    };
    // Per-card cookie banner (kanban t_8ed82814). Rendered ONLY when the card's toggle is on; the
    // wording + privacy link resolve from the same Legal Library + card fields as the footer, and
    // the visitor's choice is remembered per card/tenant in localStorage (no cross-card bleed).
    let cookie_banner_enabled: bool = r
        .try_get::<Option<bool>, _>("cookie_banner_enabled")
        .unwrap_or(None)
        .unwrap_or(false);
    let cookie_banner_privacy_url: Option<String> = r
        .try_get::<Option<String>, _>("cookie_banner_privacy_url")
        .unwrap_or(None);
    let cookie_banner = if cookie_banner_enabled {
        match tenant_id {
            Some(tid) => {
                crate::handlers::legal_library::cookie_banner(
                    &state.pool,
                    tid,
                    &card_id.to_string(),
                    card_legal_overrides.as_ref(),
                    card_user_id,
                    cookie_banner_privacy_url.as_deref(),
                )
                .await
            }
            None => String::new(),
        }
    } else {
        String::new()
    };
    // ADASwift accessibility integration (2026-12-30). `ada_toolbar` loads ADASwift's assistive
    // toolbar on this page (the platform client for funnelswift.net; visitors get contrast, text
    // size, reading guide, text-to-speech). `ada_badge` draws the "WCAG 2.1 AA Checked by
    // ADASwift" pill ONLY when the card's latest scan is FINISHED with ZERO violations — a missing,
    // queued or failed scan, or any finding, shows nothing.
    let ada_toolbar_on: bool = r
        .try_get::<Option<bool>, _>("ada_toolbar")
        .unwrap_or(None)
        .unwrap_or(false);
    let ada_badge_on: bool = r
        .try_get::<Option<bool>, _>("ada_badge")
        .unwrap_or(None)
        .unwrap_or(false);
    let ada_scan: Option<Value> = r.try_get::<Option<Value>, _>("ada_scan").unwrap_or(None);
    let ada_scan_passed = ada_scan
        .as_ref()
        .map(|s| {
            s.get("status").and_then(|v| v.as_str()) == Some("done")
                && s.get("violations").and_then(|v| v.as_i64()) == Some(0)
        })
        .unwrap_or(false);
    let ada_toolbar_html = if ada_toolbar_on {
        "<script src=\"https://app.adaswift.com/widget/loader.js\" data-domain=\"funnelswift.net\" async></script>"
            .to_string()
    } else {
        String::new()
    };
    let ada_badge_html = if ada_badge_on && ada_scan_passed {
        "<div class=\"ada-checked-wrap\" style=\"position:relative;z-index:3;display:flex;justify-content:center;margin:14px auto 0\"><a href=\"https://adaswift.com/\" target=\"_blank\" rel=\"noopener\" aria-label=\"WCAG 2.1 AA checked by ADASwift\" style=\"display:inline-flex;align-items:center;gap:6px;padding:7px 12px;border-radius:999px;border:1px solid currentColor;color:inherit;opacity:.8;text-decoration:none;font-size:11px;font-weight:600;letter-spacing:.2px\"><span aria-hidden=\"true\">&#10003;</span><span>WCAG 2.1 AA Checked by ADASwift</span></a></div>"
            .to_string()
    } else {
        String::new()
    };
    let account_logo = if has_logo {
        tenant_id
            .map(|t| format!("/api/v1/branding/logo/{t}"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    // Per-page search title wins over the tenant's site-wide title, which wins over the card title.
    let og_title = html_escape(if !raw_seo_title.trim().is_empty() {
        &raw_seo_title
    } else {
        tenant_site_meta
            .get("og_title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&raw_title)
    });
    let tenant_og_desc = tenant_site_meta
        .get("og_description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    // Per-page search description -> tenant site description -> legacy meta_description -> tagline -> bio.
    let described = if !raw_seo_description.trim().is_empty() {
        &raw_seo_description
    } else if !tenant_og_desc.trim().is_empty() {
        tenant_og_desc
    } else if !raw_meta_description.trim().is_empty() {
        &raw_meta_description
    } else if !raw_tagline.trim().is_empty() {
        &raw_tagline
    } else {
        &raw_bio
    };
    let og_desc = html_escape(&if described.trim().is_empty() {
        // Type-aware neutral sentence (kanban t_974569ad): a card with no description at all must
        // still ship a sensible one-liner that names what the page IS, never a generic filler.
        // A micro page names the phrase once; the other types keep their own shape.
        let neutral_type = crate::card_types::canonical(page_template_type.as_str())
            .unwrap_or(page_template_type.as_str());
        match neutral_type {
            crate::card_types::MICRO_PAGE => format!(
                "{} — a micro page. A single focused page (hero or offer style) that sends a visitor to one action.",
                raw_title.trim()
            ),
            "bio_link" => format!(
                "{} — a bio link. All the links, in one place.",
                raw_title.trim()
            ),
            _ => format!(
                "{} — a digital business card. Save the contact, send a message, or open the website.",
                raw_title.trim()
            ),
        }
    } else {
        meta_summary(described, 160)
    });
    // Share-image fallback chain, resolved against the page's own canonical origin so a relative
    // path (the editor stores `/api/v1/public/block-image/<id>`) becomes an absolute URL a crawler
    // can fetch on the SAME origin that serves the page.
    //
    // THE CHAIN (kanban t_94bee226, David 2026-12-30: "they should be able to show their own
    // image"):
    //   1. the owner's "Share image" (`seo_image`) — ALWAYS wins;
    //   2. the page's own photo — the first image / hero block the card carries (`card_blocks::share_image`);
    //   3. the card's profile picture (`avatar_url`);
    //   4. the account logo;
    //   5. the workspace's site social image (`site_meta.og_image`);
    //   6. an AUTO-GENERATED preview of the card itself (`/api/v1/public/card-preview/<slug>.png`) —
    //      a 1200x630 picture drawn from the card's own title, colours and profile picture, so a
    //      card with no image anywhere STILL previews as itself. Never FunnelSwift's marketing art.
    let canonical_origin = kinetic_cards::render::origin_of(&canonical_with_username(
        &host,
        prefix,
        &slug,
        owner_username.as_deref(),
    ));
    let page_photo = crate::card_blocks::share_image(&layout_blocks);
    // `?t=` names the workspace (a card slug is unique inside a workspace only — measured: `david`
    // exists in five); `?v=` is the card's save stamp, so a saved change is a NEW og:image URL that
    // the social networks re-scrape instead of keeping the old picture.
    let card_slug = r
        .try_get::<String, _>("slug")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| slug.clone());
    let preview_stamp = r
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("updated_at")
        .ok()
        .flatten()
        .map(|d| d.timestamp())
        .unwrap_or(0);
    let generated_preview = match tenant_id {
        Some(tid) => format!(
            "/api/v1/public/card-preview/{}.png?t={}&v={}",
            card_slug, tid, preview_stamp
        ),
        None => String::new(),
    };
    // The chain itself lives in ONE helper — `kinetic_cards::render::pick_share_image` — so the
    // legacy renderer (here) and the v2 crate renderer (`render.rs::share_image_for`) cannot
    // drift; kanban t_d8d5aa4b. Order: share image → page photo → avatar → account logo → site
    // social image → generated preview, each resolved on the card's canonical origin.
    let share_image: Option<String> = kinetic_cards::render::pick_share_image(
        &canonical_origin,
        &[
            raw_seo_image.trim(),
            page_photo.as_deref().unwrap_or(""),
            raw_avatar.trim(),
            account_logo.as_str(),
            tenant_site_meta
                .get("og_image")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim(),
            generated_preview.as_str(),
        ],
    );
    // NO PRODUCT MARKETING ARTWORK AS A FALLBACK (David, 2026-12-28: "FunnelSwift's marketing page
    // shows up whenever someone's kinetic card or biolink is displayed"). The old fallback bound
    // funnelswift.net/assets/og-funnelswift-card.png on every card that had no image of its own.
    // That advert is gone for good: the last link in the chain is now the card's OWN generated
    // preview (step 6 above), and a card with no workspace at all ships no og:image rather than
    // somebody else's artwork.
    let og_image_html = match share_image {
        Some(img) => format!(
            "<meta property=\"og:image\" content=\"{img}\">\n<meta name=\"twitter:image\" content=\"{img}\">\n"
        ),
        None => String::new(),
    };
    // Optional, low-weight keywords — only ever the page's OWN, never auto-stuffed.
    let keywords_html = if raw_seo_keywords.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<meta name=\"keywords\" content=\"{}\">\n",
            html_escape(&raw_seo_keywords)
        )
    };
    let favicon_html = tenant_site_meta
        .get("favicon_url")
        .and_then(|v| v.as_str())
        .map(|s| format!("<link rel=\"icon\" href=\"{}\">\n", s))
        .unwrap_or_default();
    let ga_html = tenant_site_meta.get("google_analytics_id")
        .and_then(|v| v.as_str())
        .map(|s| format!("<script async src=\"https://www.googletagmanager.com/gtag/js?id={0}\"></script><script>window.dataLayer=window.dataLayer||[];function gtag(){{dataLayer.push(arguments);}}gtag('js',new Date());gtag('config','{0}');</script>\n", s))
        .unwrap_or_default();
    let fb_html = tenant_site_meta.get("facebook_pixel_id")
        .and_then(|v| v.as_str())
        .map(|s| format!("<script>!function(f,b,e,v,n,t,s){{if(f.bq)return;n=f.bq=function(){{n.callMethod?n.callMethod.apply(n,arguments):n.queue.push(arguments)}};if(!f._fbq)f._fbq=n;n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}}(window,document,'script','https://connect.facebook.net/en_US/fbevents.js');fbq('init','{0}');fbq('track','PageView');</script><noscript><img height=\"1\" width=\"1\" src=\"https://www.facebook.com/tr?id={0}&ev=PageView&noscript=1\"/></noscript>\n", s))
        .unwrap_or_default();
    let twitter_site_meta = tenant_site_meta.get("twitter_handle")
        .and_then(|v| v.as_str())
        .map(|s| format!("<meta name=\"twitter:site\" content=\"@{}\">\n<meta name=\"twitter:creator\" content=\"@{}\">\n", s, s))
        .unwrap_or_default();
    let theme_color_meta = tenant_site_meta
        .get("theme_color")
        .and_then(|v| v.as_str())
        .map(|s| format!("<meta name=\"theme-color\" content=\"{}\">\n", s))
        .unwrap_or_default();

    let page_title_display = og_title.to_string();

    // ── The served page ────────────────────────────────────────────────────────────────────
    // Three ADDITIVE injection points, each the empty string unless the card has renderable
    // blocks: `blocks_css` at the end of <style>, `blocks_section` right after the card's
    // `</div>`, `blocks_script` before `</body>`.
    // kanban t_f1a4f9df/1 — the inline tracker below was UNBALANCED: its IIFE was missing the
    // brace that closes the function body after the catch block, so every one of the 27 card
    // pages threw "Unexpected token ')'" on load and the tracker never ran a single line (no
    // view and no click event could ever be recorded). Found by this card's browser proof; the
    // script now passes `node --check` on the served page and the page loads with zero uncaught
    // errors.
    axum::response::Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{page_title_display}</title>
<meta name="description" content="{og_desc}">
<meta property="og:title" content="{page_title_display}">
<meta property="og:description" content="{og_desc}">
<meta property="og:type" content="website">
<meta property="og:url" content="{canonical}">
{og_image_html}
{favicon_html}
{twitter_site_meta}
{theme_color_meta}
{keywords_html}
{seo_meta}
<style>
*{{margin:0;padding:0;box-sizing:border-box}}
body{{font-family:'Plus Jakarta Sans','Inter',system-ui,-apple-system,sans-serif;display:flex;flex-direction:column;align-items:center;justify-content:center;min-height:100vh;min-height:100dvh;padding:24px 16px;color:{text};background:{bg};overflow-x:hidden}}
.bg{{position:fixed;inset:0;z-index:-1;background:{bg_gradient}}}
.noise{{position:fixed;inset:0;z-index:0;opacity:.035;background-image:url("data:image/svg+xml,%3Csvg viewBox='0 0 256 256' xmlns='http://www.w3.org/2000/svg'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.8' numOctaves='4' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E");pointer-events:none}}
.glow{{position:fixed;top:50%;left:50%;transform:translate(-50%,-50%);width:min(92vmax,820px);height:min(92vmax,820px);border-radius:50%;background:{glow_css};pointer-events:none;z-index:0}}
{pattern_rule}
.card{{position:relative;z-index:2;max-width:360px;width:100%;text-align:center;display:flex;flex-direction:column;align-items:center;gap:12px}}
.kc-dock{{position:sticky;bottom:0;z-index:5;width:100%;max-width:360px;padding:20px 0 14px;margin-top:16px;background:linear-gradient(to bottom,rgba(0,0,0,0),{bg} 55%)}}
.kc-save-btn{{display:block;width:100%;margin:0 auto;padding:14px 22px;border-radius:14px;background:{cta_bg};color:#fff;font-size:15px;font-weight:700;text-decoration:none;text-align:center;box-shadow:0 8px 24px rgba(0,0,0,.35)}}
.kc-save-btn:active{{transform:translateY(1px)}}
.av{{width:80px;height:80px;border-radius:50%;object-fit:cover;box-shadow:0 0 0 4px {accent},0 0 24px {accent}66}}
.av-wrap{{position:relative;display:inline-flex;border-radius:50%}}
.av-wrap::after{{content:"";position:absolute;inset:0;border-radius:50%;box-shadow:0 0 0 4px {accent},0 0 24px {accent}66;pointer-events:none;opacity:.85}}
h1{{font-size:26px;font-weight:800;text-shadow:0 2px 8px rgba(0,0,0,.3)}}
.tag{{font-size:14px;color:{accent};font-weight:600;letter-spacing:.5px}}
.bio{{font-size:14px;line-height:1.6;opacity:.92;max-width:300px}}
.cta{{display:inline-block;padding:14px 36px;background:{cta_bg};color:{text};border-radius:14px;font-size:15px;font-weight:700;text-decoration:none;box-shadow:0 4px 18px {accent}44;transition:transform .2s,box-shadow .2s;margin-top:4px}}
.cta:hover{{transform:translateY(-2px);box-shadow:0 6px 24px {accent}66}}
.cta:active{{transform:translateY(0) scale(.98);box-shadow:0 2px 10px {accent}44}}
.socials{{display:flex;gap:10px;flex-wrap:wrap;justify-content:center;margin-top:4px}}
.s-icon{{display:inline-flex;align-items:center;gap:4px;padding:7px 16px;background:rgba(255,255,255,.08);backdrop-filter:blur(10px);-webkit-backdrop-filter:blur(10px);border:1px solid rgba(255,255,255,.12);border-radius:20px;font-size:12px;color:{text};text-decoration:none;transition:background-color .2s,border-color .2s}}
.s-icon:hover{{background:rgba(255,255,255,.15);border-color:rgba(255,255,255,.25)}}
.s-icon:active{{background:rgba(255,255,255,.2)}}
.branding-badge{{position:fixed;bottom:16px;right:16px;font-size:11px;padding:8px 14px;border-radius:12px;background:rgba(255,255,255,.1);backdrop-filter:blur(12px);-webkit-backdrop-filter:blur(12px);border:1px solid rgba(255,255,255,.15);color:{text};text-decoration:none;z-index:10;transition:transform .2s,background-color .2s,border-color .2s,color .2s,box-shadow .2s;font-weight:600;letter-spacing:.3px;display:flex;flex-direction:column;align-items:center;gap:3px;text-align:center;line-height:1.3}}
.branding-badge .branding-powered{{font-size:9px;font-weight:700;text-transform:uppercase;letter-spacing:1.2px;opacity:.7}}
.branding-badge .branding-cta{{font-size:11px;font-weight:600}}
.branding-badge:hover{{background:rgba(255,255,255,.18);border-color:{accent};color:{accent};transform:translateY(-1px);box-shadow:0 4px 16px {accent}33}}
/* ── MOTION (kanban t_c0327f61) ──────────────────────────────────────────────────────────────
   The card's own `motion` setting picks how much movement THIS page makes:
     .m-off     nothing moves — no keyframes, no transitions;
     .m-subtle  the look every card served before the setting existed: a fade-in and a 60ms
                entrance stagger down the socials and the blocks;
     .m-lively  subtle, plus a very slow gradient drift behind the card.
   Every rule below animates `transform` / `opacity` ONLY, so the browser hands the work to the
   compositor: no layout is read or written per frame, hence no layout shift and no jank. */
.m-subtle .card,.m-lively .card{{animation:fadeIn .6s ease-out both}}
.m-subtle .av-wrap::after,.m-lively .av-wrap::after{{animation:ringPulse 2.5s ease-in-out infinite}}
.m-subtle .socials .s-icon,.m-lively .socials .s-icon{{animation:fadeIn .5s ease-out both}}
.m-subtle .socials .s-icon:nth-child(2),.m-lively .socials .s-icon:nth-child(2){{animation-delay:.06s}}
.m-subtle .socials .s-icon:nth-child(3),.m-lively .socials .s-icon:nth-child(3){{animation-delay:.12s}}
.m-subtle .socials .s-icon:nth-child(4),.m-lively .socials .s-icon:nth-child(4){{animation-delay:.18s}}
.m-subtle .socials .s-icon:nth-child(5),.m-lively .socials .s-icon:nth-child(5){{animation-delay:.24s}}
.m-subtle .socials .s-icon:nth-child(6),.m-lively .socials .s-icon:nth-child(6){{animation-delay:.30s}}
.m-subtle .kblocks .kblock,.m-lively .kblocks .kblock{{animation:fadeIn .45s ease-out both}}
.m-subtle .kblocks .kblock:nth-child(2),.m-lively .kblocks .kblock:nth-child(2){{animation-delay:.06s}}
.m-subtle .kblocks .kblock:nth-child(3),.m-lively .kblocks .kblock:nth-child(3){{animation-delay:.12s}}
.m-subtle .kblocks .kblock:nth-child(4),.m-lively .kblocks .kblock:nth-child(4){{animation-delay:.18s}}
.m-subtle .kblocks .kblock:nth-child(5),.m-lively .kblocks .kblock:nth-child(5){{animation-delay:.24s}}
.m-subtle .kblocks .kblock:nth-child(6),.m-lively .kblocks .kblock:nth-child(6){{animation-delay:.30s}}
.m-off .card,.m-off .av-wrap::after,.m-off .socials .s-icon,.m-off .kblocks .kblock{{animation:none}}
.m-off .cta,.m-off .s-icon,.m-off .branding-badge{{transition:none}}
.drift{{position:fixed;inset:-25%;z-index:-1;opacity:0;pointer-events:none;will-change:transform;background:radial-gradient(circle at 30% 30%,{accent}55 0%,transparent 55%),radial-gradient(circle at 70% 70%,{accent}33 0%,transparent 60%)}}
.m-lively .drift{{opacity:.5;animation:drift 24s ease-in-out infinite}}
/* Respect the visitor's own motion setting: an accessibility requirement, not an option.
   It wins over every motion class above — including Lively — so a device that asked for less
   motion gets a still page whatever the card's owner chose. */
@media (prefers-reduced-motion: reduce){{
  .card,.av-wrap::after,.socials .s-icon,.kblocks .kblock,.drift{{animation:none!important}}
  .drift{{opacity:0!important}}
  .cta,.s-icon,.branding-badge{{transition:none!important}}
  .cta:hover,.cta:active{{transform:none}}
}}
@keyframes fadeIn{{from{{transform:translateY(16px)}}to{{transform:translateY(0)}}}}
@keyframes ringPulse{{0%,100%{{transform:scale(1);opacity:.85}}50%{{transform:scale(1.07);opacity:.35}}}}
@keyframes drift{{0%,100%{{transform:translate3d(-4%,-3%,0) scale(1.05)}}50%{{transform:translate3d(4%,3%,0) scale(1.12)}}}}
{blocks_css}</style>
{seo_scripts}
{ga_html}
{fb_html}
<link href="https://fonts.googleapis.com/css2?family=Plus+Jakarta+Sans:wght@400;600;700;800&display=swap" rel="stylesheet">
</head>
<body class="m-{motion}">
<div class="bg" aria-hidden="true"></div>
<div class="drift" aria-hidden="true"></div>
<div class="noise" aria-hidden="true"></div>
<div class="glow" aria-hidden="true"></div>
<div class="pattern" aria-hidden="true"></div>
{custom_header}
<main style="display:flex;flex-direction:column;align-items:center;width:100%">
{page_head}{blocks_section}{save_contact_dock}
{custom_body}
</main>
<script>
(function(){{try{{var c="{card_id_tracker}";if(!c||c.length<10)return;var a="";var u=navigator.userAgent||"";if(/bot|crawler|spider/i.test(u))return;var s=(function(){{try{{var k="fs_sid",v=sessionStorage.getItem(k);if(!v){{v=Date.now().toString(36)+Math.random().toString(36).slice(2,10);sessionStorage.setItem(k,v)}}return v}}catch(e){{return""}}}})();function t(e,x){{var b={{event_type:e||"view",session_id:s.substring(0,64),user_agent:u.substring(0,500),referrer_url:document.referrer||"",device_type:screen.width<768?"mobile":screen.width<1024?"tablet":"desktop",screen_size:(screen.width||0)+"x"+(screen.height||0)}};var p=new URLSearchParams(location.search);["utm_source","utm_medium","utm_campaign","utm_content","utm_term"].forEach(function(k){{var v=p.get(k);if(v)b[k]=v}});if(x)Object.assign(b,x);try{{if(window.fetch){{fetch(a+"/card/"+c+"/track",{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify(b),keepalive:!0}});return}}}}catch(e){{}}var r=new XMLHttpRequest();r.open("POST",a+"/card/"+c+"/track",!0);r.setRequestHeader("Content-Type","application/json");r.send(JSON.stringify(b))}}setTimeout(function(){{t("view")}},100);var lv=0;document.addEventListener("visibilitychange",function(){{if(document.visibilityState==="hidden"&&!lv){{lv=1;t("leave")}}}});document.querySelectorAll("a[href]").forEach(function(e){{e.addEventListener("click",function(){{t("click",{{click_label:(e.textContent||"").trim().substring(0,100),click_url:e.getAttribute("href")||""}})}})}})}}catch(e){{}}}})();
</script>{blocks_script}
<footer style="display:flex;flex-direction:column;align-items:center;width:100%">{ada_badge_html}{legal_footer}{cookie_banner}{branding_html}{ada_toolbar_html}{custom_footer}</footer>
</body>
</html>"#,
        page_title_display = page_title_display,
        og_desc = og_desc,
        text = text,
        bg = bg,
        bg_gradient = bg_gradient,
        pattern_rule = pattern_rule,
        accent = accent,
        card_id_tracker = card_id,
        canonical = canonical,
        seo_meta = seo_meta,
        seo_scripts = seo_scripts,
        og_image_html = og_image_html,
        favicon_html = favicon_html,
        twitter_site_meta = twitter_site_meta,
        theme_color_meta = theme_color_meta,
        keywords_html = keywords_html,
        ga_html = ga_html,
        fb_html = fb_html,
        page_head = page_head,
        blocks_section = blocks_section,
        save_contact_dock = save_contact_dock,
        blocks_css = blocks_css,
        blocks_script = blocks_script,
        branding_html = branding_html,
        ada_toolbar_html = ada_toolbar_html,
        ada_badge_html = ada_badge_html,
        motion = motion,
        legal_footer = legal_footer,
        cookie_banner = cookie_banner,
        custom_header = custom_header_html,
        custom_body = custom_body_html,
        custom_footer = custom_footer_html
    ))
    .into_response()
}
/// A trimmed, non-empty string field of a card form submission.
fn card_lead_field(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `GET /{k,b,m,c,f,h}/:slug/vcard` — the card as a downloadable contact file.
///
/// WHY (2026-11-27): the product's own marketing says a Kinetic card lets a visitor "tap to save
/// contact" (`www/kinetic.html`) and six shipped themes advertise a `download:` action, but no card
/// could produce a contact file: the contact rows are `tel:`/`mailto:` links and nothing wrote a
/// vCard. This serves the file the card page's "Save contact" button offers, built from the
/// `business_card` block the page already renders — never from the owner's `users` row, so a
/// public card cannot publish an address its owner did not put on it.
///
/// A card with no contact block answers 404 rather than an empty vCard (an empty contact in a
/// phone's address book is worse than a refusal), and an unknown slug answers 404 like the page.
/// `GET /u/:username/:slug/vcard` — Save contact from the nested card address (David, 2026-12-30).
pub async fn download_vcard_nested(
    Path((_username, slug)): Path<(String, String)>,
    host: axum::extract::Host,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> AppResult<axum::response::Response> {
    download_vcard(Path(slug), host, headers, State(state)).await
}

pub async fn download_vcard(
    Path(slug): Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> AppResult<axum::response::Response> {
    // The card's address on the host the visitor actually used (the same host that rendered the
    // page), so the saved contact links back to the live card. A proxied request carries the
    // public name in `x-forwarded-host`; `Host` is the extractor's fallback.
    let public_host = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .filter(|h| !h.trim().is_empty())
        .unwrap_or(&host)
        .trim()
        .to_string();
    // A saved contact must describe the card the visitor is looking at, i.e. the one scoped to
    // this host's workspace (t_89f6de9c) — not any install-wide holder of the same address.
    let scope = request_scope(&state, &public_host, &headers).await;
    let row: Option<(String, serde_json::Value, Option<String>, Uuid)> = sqlx::query_as(
        "SELECT COALESCE(title, ''), COALESCE(layout_blocks, '[]'::jsonb), avatar_url, tenant_id \
           FROM kinetic_cards WHERE slug = $1 AND is_active \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await?;
    let Some((title, blocks, avatar_url, card_tenant)) = row else {
        return Err(AppError::NotFound("Card not found".into()));
    };

    // The card's own public address, in the spelling that answers 200 on this host (the same one
    // the page emits as its canonical): a saved contact must not carry a redirect.
    let card_username = tenant_username(&state, card_tenant).await;
    let card_url = canonical_with_username(&public_host, "k", &slug, card_username.as_deref());

    let Some(vcard) = crate::card_blocks::vcard_for(
        &blocks,
        &title,
        &card_url,
        avatar_url.as_deref().unwrap_or(""),
    ) else {
        return Err(AppError::NotFound(
            "This card has no contact details to save.".into(),
        ));
    };

    let disposition = format!("attachment; filename=\"{}.vcf\"", slug.replace('"', ""));
    Ok((
        StatusCode::OK,
        [
            ("content-type", "text/vcard; charset=utf-8".to_string()),
            ("content-disposition", disposition),
            ("cache-control", "public, max-age=300".to_string()),
        ],
        vcard,
    )
        .into_response())
}

/// Public card lead capture — `POST /{k,b,m,c,f,h}/:slug/lead`.
///
/// kanban t_c7673a05. This used to be a no-op constant that bound neither the state nor the
/// body — `Json(json!({"message":"Lead submitted","slug":slug}))` — so every submission from a
/// card's `lead_form` block answered a success and was never recorded, while the live
/// funnelswift.net vhost proxies this path (`location ~ ^/(k|b|c|f|m|h)/`) and five live cards
/// already carry a configured `lead_form` layout block. It is now implemented against the app's
/// real public capture path (`web_to_lead_handler::handle_web_to_lead`): the durable row lands
/// in `leads` with `source = 'kinetic_card'`, the raw card event lands in `lead_events`
/// (migration 0017's card-lead event table: `card_id` + `lead_id` + `event_type='form_submit'`),
/// and the tenant's inbound CoreSwift push is fired.
///
/// The card — and with it the tenant — is resolved from the slug, never from the body: all six
/// prefixes render the same card, so a body-supplied `tenant_id` would be a cross-tenant write.
/// `leads.created_by` takes the card owner, which is the affiliate attribution anchor
/// (`leads.created_by -> affiliates.user_id`), so a card lead attributes to the card's owner.
///
/// `leads.name` is NOT NULL: the display name comes from `name`, else `first_name`/`last_name`,
/// else the email local part (one shipped `lead_form` template configures an email-only waitlist
/// form), and a submission with no identity at all is refused with a 400 rather than stored as a
/// nameless row. No plan gate and no duplicate-email refusal, deliberately: the sibling public
/// capture path (`/api/v1/web-to-lead`) has neither, and a public form that silently refuses a
/// visitor because of a quota is the same defect class this card closes.
pub async fn submit_lead(
    Path(slug): Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    // WHICH CARD THIS LEAD BELONGS TO IS DECIDED THE SAME WAY THE PAGE WAS (t_89f6de9c): the
    // workspace that claimed the request host first, account-wide only when it holds no such
    // address. Before this, two workspaces holding one slug would have written the visitor's
    // details onto whichever card the database happened to return first — a cross-workspace write,
    // not just a wrong page.
    let scope = request_scope(&state, &host, &headers).await;
    let card: Option<(Uuid, Uuid, Uuid, String, serde_json::Value)> = sqlx::query_as(
        "SELECT id, tenant_id, user_id, COALESCE(title, ''), COALESCE(layout_blocks, '[]'::jsonb) \
           FROM kinetic_cards WHERE slug = $1 AND is_active \
         ORDER BY (tenant_id = $2) DESC NULLS LAST, created_at ASC, id LIMIT 1",
    )
    .bind(&slug)
    .bind(scope)
    .fetch_optional(&state.pool)
    .await?;
    let Some((card_id, tenant_id, owner_id, card_title, layout_blocks)) = card else {
        return Err(AppError::NotFound("Card not found".into()));
    };

    // A BOT THAT FILLS THE HIDDEN FIELD IS NOT A VISITOR (2026-11-24). The card page renders one
    // off-screen input named `website` (see `card_blocks::lead_form_html`) that no person can see or
    // tab to; a scripted form filler fills it because it reads as a real contact field. Such a
    // submission is answered with the SAME 201 a real visitor gets — a bot told it failed simply
    // retries with a different payload — but nothing is written: no `leads` row, no `lead_events`
    // row, no `lead.created` webhook, no activity entry and no owner mail. This is the same guard the
    // funnel door (`/funnel/<slug>/submit`) carries; the card is this app's front door, so leaving it
    // open made that protection half a fix.
    //
    // Checked BEFORE field validation and before the plan ceiling, so junk can never consume a
    // customer's lead allowance. A card whose own lead form declares a `website` field keeps it as a
    // REAL field: the page then renders no trap and this check is skipped for that card, using the
    // identical rule `lead_form_html` applies, so the two can never disagree.
    let form_declares_website = layout_blocks
        .as_array()
        .map(|blocks| {
            blocks.iter().any(|b| {
                b.get("type").and_then(|t| t.as_str()) == Some("lead_form")
                    && b.get("fields")
                        .and_then(|f| f.as_array())
                        .map(|fields| {
                            fields
                                .iter()
                                .any(|f| f.get("name").and_then(|n| n.as_str()) == Some("website"))
                        })
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if !form_declares_website && card_lead_field(&body, "website").is_some() {
        tracing::info!(
            card = %card_id,
            "card submission DROPPED — the hidden bot-trap field was filled"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }
    // SUBMIT TIMER (kanban t_78dcb220): the rendered form stamps `form_ts` (ms epoch). Absent
    // passes (legacy embeds); younger than 3 s or older than 2 h is answered with the same 201 a
    // real visitor gets and stores nothing — a bot told it failed retries with a new payload.
    if !crate::form_guard::form_ts_ok(
        crate::form_guard::ts_from_json(body.get("form_ts")).as_deref(),
    ) {
        tracing::info!(
            card = %card_id,
            "card submission DROPPED — the submit timer was missing a human fill time"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }

    // CONTRACT CONSTANT (2026-12-07): harvest the posted body through `security::lead_capture`.
    // A bad email/phone/name is refused with the fleet's sentence (422) while the visitor is still
    // on the page (an address no mail system could deliver used to be stored — measured 2026-10-29:
    // this form took `"email":"not-an-email"` and wrote the row). The card's own named fields are the
    // standard five; every OTHER posted key is kept at the ROOT of `custom_fields` under its own
    // label (no more `extra` nesting), never dropped.
    let body_obj = body.as_object().cloned().unwrap_or_default();
    let crate::security::lead_capture::Harvest {
        first_name,
        last_name,
        email,
        phone,
        business_name,
        website,
        mut custom_fields,
    } = crate::security::lead_capture::harvest(
        &body_obj,
        &[
            "website",
            "message",
            "notes",
            "utm_source",
            "utm_medium",
            "utm_campaign",
            "referrer_url",
            "marketing_consent",
        ],
    )
    .map_err(|(_, sentence)| AppError::UnprocessableEntity(sentence))?;
    // DISPOSABLE EMAIL (kanban t_78dcb220): a throwaway inbox now lands HELD in the Spam view
    // (below) instead of a 422, so the visitor gets the ordinary success shape and the owner sees
    // it under Spam — never in the lead list, never alerted, never synced. The fleet's own probe
    // domains (maxxspace.com, fldubai.com, euploading.com) are never blocked by the score.
    let name = match (first_name, last_name) {
        (Some(first), Some(last)) => Some(format!("{first} {last}")),
        (Some(first), None) => Some(first),
        (None, _) => email.as_deref().and_then(|e| {
            e.split('@')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        }),
    };
    let Some(name) = name else {
        return Err(AppError::Validation(
            "A card lead needs a name or an email".into(),
        ));
    };
    // The plan's lead ceiling binds the CARD's capture door as well (`lead_handler` gates the panel's
    // create, this public form was ungated). Measured live 2026-10-17 before this line: a tenant on
    // `capture-free` (max_leads 100) holding 100 leads answered `POST /k/<slug>/lead` **201** and
    // wrote a 101st row. The ceiling binds here, but the READER is a stranger holding the customer's
    // card, so the refusal must not carry the owner's plan sentence: `enforce_public_lead_limit`
    // answers a neutral 503 instead (the owner's own doors keep the 402 upsell).
    crate::features::enforce_public_lead_limit(&state, tenant_id, "max_leads").await?;
    // A stranger filled this public form, so every text value is trimmed to the width its column
    // holds instead of the capture dying on a raw 500 (`security::lead_fields::fit`).
    // `leads.name`/`email`/`company` are `varchar(255)` and `phone` is `varchar(50)`; measured live
    // 2026-10-17, an 80-character phone on the panel's create answered 500 with the same columns
    // unguarded.
    let name = crate::security::lead_fields::fit(&name, crate::security::lead_fields::TEXT_CHARS);
    let email = crate::security::lead_fields::fit_opt(
        email.as_deref(),
        crate::security::lead_fields::TEXT_CHARS,
    );
    let phone = crate::security::lead_fields::fit_opt(
        phone.as_deref(),
        crate::security::lead_fields::PHONE_CHARS,
    );
    let company = crate::security::lead_fields::fit_opt(
        business_name.as_deref(),
        crate::security::lead_fields::TEXT_CHARS,
    );
    // The business domain (kanban t_74ce2031): a card's real "business domain"/"website url" field.
    // Bare "website" stays reserved (the card's hidden bot trap), so it never lands here.
    let website = crate::security::lead_fields::fit_opt(
        website.as_deref(),
        crate::security::lead_fields::WEBSITE_CHARS,
    );
    // A NUL byte in a visitor's message is not storable (Postgres answers `invalid byte sequence for
    // encoding "UTF8": 0x00`) and used to drop the whole capture as a raw 500; stripped so the card
    // form still records the lead with the words the visitor typed.
    let notes = card_lead_field(&body, "message")
        .or_else(|| card_lead_field(&body, "notes"))
        .map(|s| crate::security::lead_fields::strip_nul(&s));
    let utm_source = card_lead_field(&body, "utm_source");
    let utm_medium = card_lead_field(&body, "utm_medium");
    let utm_campaign = card_lead_field(&body, "utm_campaign");
    let referrer_url = card_lead_field(&body, "referrer_url");

    // SPAM HOLD (kanban t_78dcb220): 2+ links, a throwaway email domain or repeated text saves
    // the lead FLAGGED for the Spam view — no alert, no webhook, no activity entry, no CoreSwift sync.
    let spam = crate::form_guard::spam_reason(
        &[
            name.as_str(),
            notes.as_deref().unwrap_or(""),
            website.as_deref().unwrap_or(""),
        ],
        email.as_deref(),
    );
    // The card's own attribution keys join the harvested custom fields at the root.
    custom_fields.insert("card_id".to_string(), json!(card_id.to_string()));
    custom_fields.insert("card_slug".to_string(), json!(slug));
    custom_fields.insert("utm_source".to_string(), json!(utm_source));
    custom_fields.insert("utm_medium".to_string(), json!(utm_medium));
    custom_fields.insert("utm_campaign".to_string(), json!(utm_campaign));
    custom_fields.insert("referrer_url".to_string(), json!(referrer_url));
    let custom_fields = Value::Object(custom_fields);

    // `kinetic_cards.user_id` is NOT an FK to `users(id)` and 25 of the 27 live cards carry an
    // owner id with no `users` row behind it, so binding it straight into `leads.created_by`
    // (which IS an FK to `users(id)`) raised 23503 and 500'd every submission — found by the
    // first live probe. Resolve it once: a real user is used, a dangling id becomes NULL, which
    // is also what the app's other public capture path (`/api/v1/web-to-lead`) leaves there.
    let owner: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE id = $1")
        .bind(owner_id)
        .fetch_optional(&state.pool)
        .await?;

    // F-B: decide the CRM hand-off before the capture transaction, then write its row inside it.
    let outbox_lead = crate::coreswift::LeadPayload {
        email: email.clone(),
        phone: phone.clone(),
        name: Some(name.clone()),
        company: company.clone(),
        source: Some("kinetic_card".to_string()),
        ..Default::default()
    };
    let outbox = if spam.is_some() {
        crate::coreswift::LeadEvent::Skipped("spam held")
    } else {
        crate::coreswift::lead_event(&state.pool, tenant_id, &outbox_lead).await
    };

    let lead_id = Uuid::new_v4();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        r#"INSERT INTO leads (id, tenant_id, name, email, phone, company, website, source, status, notes, custom_fields, created_by, spam_held, spam_reason)
           VALUES ($1, $2, $3, $4, $5, $6, $7, 'kinetic_card', 'new', $8, $9, $10, $11, $12)"#,
    )
    .bind(lead_id)
    .bind(tenant_id)
    .bind(&name)
    .bind(&email)
    .bind(&phone)
    .bind(&company)
    .bind(&website)
    .bind(&notes)
    .bind(&custom_fields)
    .bind(owner)
    .bind(spam.is_some())
    .bind(&spam)
    .execute(&mut *tx)
    .await?;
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
        // HELD (kanban t_78dcb220): stored, flagged, and nothing else happens — no consent record,
        // no webhook, no activity entry, no owner mail, no CoreSwift hand-off.
        return Ok((
            StatusCode::CREATED,
            Json(json!({"id": lead_id.to_string(), "message": "Lead captured", "card": slug})),
        ));
    }
    if let crate::coreswift::LeadEvent::Skipped(reason) = &outbox {
        crate::coreswift::record_sync(&state.pool, Some(lead_id), "skipped", Some(reason)).await;
    }

    // MARKETING CONSENT WITH EVIDENCE (kanban t_7addc695). The optional checkbox the form renders
    // is a SEPARATE ask from any terms; when the visitor checked it, the exact wording shown is
    // recorded against their address — the record, not the checkbox, is the defence a business can
    // produce later. A missing checkbox (or an unchecked one, which FormData omits) records nothing.
    if email.is_some() && card_lead_field(&body, "marketing_consent").is_some() {
        let ip_hash = crate::gdpr::client_ip_hash(&state.jwt_secret, &headers);
        let user_agent = headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(500).collect::<String>());
        let _ = crate::gdpr::record_consent(
            &state.pool,
            tenant_id,
            email.as_deref().unwrap_or_default(),
            "marketing",
            crate::gdpr::MARKETING_CONSENT_WORDING,
            "accepted",
            &format!("card:{slug}"),
            ip_hash.as_deref(),
            user_agent.as_deref(),
        )
        .await;
    }

    // Outbound webhook delivery (kanban t_431faa99): a Kinetic card submission is a captured lead,
    // so it emits the same `lead.created` as every other writer of a `leads` row.
    crate::webhooks::spawn(
        state.pool.clone(),
        tenant_id,
        crate::webhooks::LEAD_CREATED,
        crate::webhooks::lead_created(
            lead_id,
            Some(name.as_str()),
            email.as_deref(),
            phone.as_deref(),
            company.as_deref(),
            Some("kinetic_card"),
            &[],
        ),
    );

    // Activity feed (best-effort): the Kinetic card is this app's front door, so a submission lands
    // on the dashboard's Recent Activity. No signed-in user here — the row names the door.
    crate::activity::lead_created(
        &state.pool,
        tenant_id,
        crate::activity::PUBLIC_ACTOR,
        lead_id,
        &name,
        Some("kinetic_card"),
    )
    .await;

    // The raw card event (migration 0017's `lead_events`) — this is what ties the lead to the
    // card it was submitted from. `source_param` carries the traffic source, as in the table's
    // own historical rows ('ig'/'fb'); `ip_hash` stays NULL exactly like those rows. `user_id` is
    // NOT NULL and has no FK here, so it keeps the card's recorded owner even when that user row
    // is gone (the durable `leads` row above is what the FK-constrained column follows).
    sqlx::query(
        "INSERT INTO lead_events (id, user_id, tenant_id, lead_id, card_id, event_type, source_param) VALUES ($1, $2, $3, $4, $5, 'form_submit', $6)",
    )
    .bind(Uuid::new_v4())
    .bind(owner_id)
    .bind(tenant_id)
    .bind(lead_id)
    .bind(card_id)
    .bind(
        utm_source
            .as_deref()
            .map(|s| s.chars().take(30).collect::<String>()),
    )
    .execute(&state.pool)
    .await?;

    // TELL THE OWNER (2026-11-16). A card lead was stored, its webhook fired and the dashboard
    // activity row was written — but nobody was told, while a FUNNEL lead has mailed the workspace
    // owner since 2026-11-01 (`funnel_handler` -> `email::send_new_lead_email`). The Kinetic card is
    // this app's front door, so the card's capture was the louder half of that silence: a stranger
    // filled in the owner's card and the owner only found out by opening the panel (measured live
    // 2026-11-16 01:49 UTC: a card lead wrote `leads` + `lead_events` and left `email_send_log`
    // empty for the workspace).
    //
    // Same rules as the funnel arm, deliberately: the recipient is the workspace OWNER's own address
    // (never the visitor's) so replying answers the person who filled the form; the
    // `lead_notifications` tenant setting switches it off for a workspace taking hundreds an hour
    // (ABSENT means ON, an unreadable row is ON, and `AND $2` means a switched-off workspace runs no
    // owner query at all); and every failure is logged, never fatal — a mail problem must not cost
    // the capture or the visitor's 201. `dispatch_for_tenant` withholds a reserved/harness address
    // and records the non-send, exactly as it does for the funnel mail.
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
                "card new-lead notification: setting read failed, sending: {e}"
            );
            true
        }
    };
    // A PLATFORM OPERATOR MUST NEVER BE A CARD-NOTIFICATION RECIPIENT (2026-12-04). Same rule as the
    // funnel arm: `role = 'admin'` is the platform operator, and the operator's own workspace has him
    // as its only admin, so the old ordering mailed him every card lead his provisioning captured.
    // `role IS DISTINCT FROM 'admin'` excludes exactly the operator (a NULL role stays eligible).
    let card_owner: Option<(String, String)> = match sqlx::query_as(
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
            tracing::warn!(
                tenant = %tenant_id,
                "card new-lead notification: owner lookup failed: {e}"
            );
            None
        }
    };
    match card_owner {
        Some((owner_name, owner_email)) => {
            let owner_name = if owner_name.trim().is_empty() {
                "there".to_string()
            } else {
                owner_name
            };
            // The template's own sentence is "Someone just filled in {funnel_name}", so the door is
            // named the way a person reads it: your card "My Links".
            let door = if card_title.trim().is_empty() {
                "your card".to_string()
            } else {
                format!("your card \"{}\"", card_title.trim())
            };
            if let Err(e) = crate::email::send_new_lead_email(
                &state.pool,
                tenant_id,
                &owner_email,
                &owner_name,
                &name,
                email.as_deref().unwrap_or(""),
                phone.as_deref(),
                &door,
            )
            .await
            {
                tracing::warn!(tenant = %tenant_id, "card new-lead notification not sent: {e}");
            }
        }
        // SILENCE IS CORRECT, MAILING THE OPERATOR IS NOT (2026-12-04): the same suppression arm as
        // the funnel route — when the operator exclusion leaves no recipient, send nothing and log
        // one line naming it. Gated on `notifications_on`, whose off state means "turned off", not
        // "excluded".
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
                    "card new-lead notification suppressed — the only eligible recipient is the platform operator"
                ),
                None => tracing::info!(
                    tenant = %tenant_id,
                    "card new-lead notification suppressed — no eligible (non-operator) recipient in the workspace"
                ),
            }
        }
        None => {}
    }

    // INBOUND CoreSwift push (fleet standard 2026-09-20 §R2): every captured opt-in must be able
    // to land in CoreSwift as a contact. Queued in the capture's own transaction above (F-B), so
    // this door never POSTs; a workspace with sync off has no row and nothing is sent.

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": lead_id.to_string(), "message": "Lead captured", "card": slug})),
    ))
}
// track_click (GET /track/click) was removed here — kanban t_65849ce9. It was a no-op stub
// that persisted nothing and answered a constant `{}`, with zero callers in src/ or in any
// served www*/ root. Click tracking is POST /card/:id/track (event_type=click), handled by
// card_analytics_handler::track_card_event.

// ─────────────────────────────────────────────────────────────────────────────
// Card password gate (`has_card_gating` — Suite + Agency)
// ─────────────────────────────────────────────────────────────────────────────

/// Stateless unlock token: HMAC-SHA256(jwt_secret, "<card_id>:<password_hash>").
/// Bound to the card AND to the current hash, so rotating a card's password
/// invalidates every outstanding unlock cookie. The password itself never leaves
/// the server, and the token is not reversible into the stored hash.
pub fn card_unlock_token(secret: &str, card_id: &Uuid, password_hash: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let msg = format!("{}:{}", card_id.simple(), password_hash);
    hex::encode(ring::hmac::sign(&key, msg.as_bytes()).as_ref())
}

/// Pull one cookie value out of a raw `Cookie:` header.
pub(crate) fn cookie_lookup(raw: &str, name: &str) -> Option<String> {
    raw.split(';').find_map(|part| {
        let mut it = part.trim().splitn(2, '=');
        match (it.next(), it.next()) {
            (Some(k), Some(v)) if k == name => Some(v.to_string()),
            _ => None,
        }
    })
}

/// Verify a card password against an argon2 PHC string (project standard) or a
/// bcrypt hash (what migration 024's comment assumed). Returns false — never an
/// error — for an unparseable/unknown hash format.
pub fn verify_card_password(password: &str, stored: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    if let Ok(parsed) = PasswordHash::new(stored) {
        if argon2::Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
        {
            return true;
        }
    }
    bcrypt::verify(password, stored).unwrap_or(false)
}

/// HTML served instead of a gated card OR mini page (kanban t_78c342b5 shares this renderer
/// between both page types, which is why the copy says "page" and nothing says which kind of
/// page it is). The form posts JSON to `<current path>/unlock` (built from `location.pathname`,
/// so nothing from the URL is interpolated into the script) and reloads on success — the reload
/// keeps the query string, so UTM parameters survive the gate.
pub(crate) fn render_password_gate(title: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex,nofollow">
<title>{title}</title>
<style>
*{{box-sizing:border-box}}body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;
background:#0f172a;color:#e5e7eb;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;padding:24px}}
.box{{width:100%;max-width:380px;background:#111827;border:1px solid #1f2937;border-radius:16px;padding:28px;text-align:center}}
h1{{font-size:20px;margin:0 0 6px}}p{{color:#9ca3af;font-size:14px;margin:0 0 18px}}
input{{width:100%;padding:12px 14px;border-radius:10px;border:1px solid #374151;background:#0b1220;color:#e5e7eb;font-size:15px}}
button{{width:100%;margin-top:12px;padding:12px;border:0;border-radius:10px;background:#a855f7;color:#fff;font-size:15px;font-weight:600;cursor:pointer}}
.err{{color:#f87171;font-size:13px;margin-top:12px}}
</style></head>
<body><div class="box">
<h1>{title}</h1>
<p>This page is password protected. Enter the password to view it.</p>
<form id="gate"><input id="pw" type="password" autocomplete="current-password" placeholder="Password" required autofocus>
<button type="submit">Unlock</button></form>
<p id="err" class="err" style="display:none">Incorrect password. Try again.</p>
</div>
<script>
(function(){{var f=document.getElementById('gate'),e=document.getElementById('err');
f.addEventListener('submit',function(ev){{ev.preventDefault();
var u=location.pathname.replace(/\/+$/,'')+'/unlock';
fetch(u,{{method:'POST',headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{password:document.getElementById('pw').value}})}})
.then(function(r){{if(r.ok){{location.reload()}}else{{e.style.display='block'}}}})
.catch(function(){{e.style.display='block'}});}});}})();
</script>
</body></html>"#,
        title = title
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// Consent + age gate (the other half of `has_card_gating` — Suite + Agency)
// ─────────────────────────────────────────────────────────────────────────────

/// The age gate values the renderer honours. 'none' (the column default, i.e. NULL)
/// and anything outside this allowlist mean "no age gate" — the setter 400s on a bad
/// value precisely so a typo can never leave a gate silently not rendering.
pub(crate) fn is_age_gate_type(t: &str) -> bool {
    matches!(t, "age_18" | "age_21" | "custom")
}

/// Default copy for an age gate the owner gave no message for.
fn age_gate_default_message(t: &str) -> &'static str {
    match t {
        "age_21" => "You must be 21 or over to view this page.",
        "age_18" => "You must be 18 or over to view this page.",
        _ => "Please confirm you are old enough to view this page.",
    }
}

/// Configuration binding for the consent cookie: the gate's own configuration is part
/// of the HMAC input, so reconfiguring the gate invalidates every outstanding consent
/// cookie — the property the password cookie gets from hashing the password.
pub(crate) fn consent_gate_signature(decline_redirect: &str) -> String {
    format!("consent:{}", decline_redirect.trim())
}

/// Configuration binding for the age cookie (its configuration is the gate type).
pub(crate) fn age_gate_signature(age_gate_type: &str) -> String {
    format!("age:{}", age_gate_type.trim())
}

/// Accept a decline-redirect target only when it is an absolute http(s) URL.
/// `javascript:` and `data:` are an XSS sink the moment the interstitial follows the
/// value, and a bare/relative path is not something the owner deliberately configured.
/// Whitespace and control characters are refused too, so the value can never break out
/// of the attribute it is rendered into. Returns the trimmed URL when it is safe.
pub fn safe_redirect_target(raw: &str) -> Option<&str> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 2048 {
        return None;
    }
    if t.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    let scheme_ok = ["https://", "http://"]
        .iter()
        .any(|p| lower.starts_with(p) && t.len() > p.len());
    if scheme_ok {
        Some(t)
    } else {
        None
    }
}

/// Canonicalise an incoming `age_gate_type`: `none`/empty clear the gate (NULL), the
/// three real types are stored verbatim, everything else is a 400 so that a bad value
/// can never be persisted (which is how a gate silently stops rendering).
pub(crate) fn normalize_age_gate_type(v: &str) -> AppResult<Option<String>> {
    match v.trim() {
        "" | "none" => Ok(None),
        s if is_age_gate_type(s) => Ok(Some(s.to_string())),
        _ => Err(AppError::BadRequest(
            "age_gate_type must be one of none, age_18, age_21, custom".into(),
        )),
    }
}

/// Read an optional string field, distinguishing "absent" from "wrong type" — a
/// non-string value is a client bug worth reporting, not something to ignore.
fn optional_json_str<'a>(body: &'a Value, key: &str) -> AppResult<Option<&'a str>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(AppError::BadRequest(format!("{key} must be a string"))),
    }
}

/// Read an optional boolean field (same absent-vs-wrong-type distinction).
fn optional_json_bool(body: &Value, key: &str) -> AppResult<Option<bool>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(AppError::BadRequest(format!("{key} must be true or false"))),
    }
}

/// HTML served instead of a consent- or age-gated card OR mini page (kanban t_78c342b5 shares
/// this renderer between both page types, so the screens — and the words on them — are identical).
///
/// `title` arrives already html-escaped (as with `render_password_gate`); everything else is
/// escaped here. `action` is the page's own PUBLIC gate route, built in Rust (never a visitor
/// value). The confirm button POSTs `{"gate": <gate>, "decision": "accepted"}` and reloads.
/// DECLINE also POSTs (`decision: "declined"`) before showing anything, so a refusal is recorded
/// as evidence too; then it follows the owner's redirect when one is configured and validated,
/// otherwise it shows `decline_note` — for an age gate that is the gate's own sentence, so an
/// under-age visitor is told plainly why the page stays closed.
/// No owner-supplied text ever reaches the script: the only interpolated attribute is an
/// already-validated absolute http(s) URL.
pub(crate) fn render_gate_interstitial(
    title: &str,
    gate: &str,
    message: &str,
    action: &str,
    decline_target: Option<&str>,
    decline_note: &str,
) -> String {
    // `gate` is a literal from the call sites (cards and mini pages both).
    let (heading, confirm_label) = if gate == "age" {
        ("Age verification", "Yes, I'm old enough")
    } else {
        ("Before you continue", "Continue")
    };
    let redirect_attr = match decline_target {
        Some(url) => format!(" data-redirect=\"{}\"", html_escape(url)),
        None => String::new(),
    };
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex,nofollow">
<title>{title}</title>
<style>
*{{box-sizing:border-box}}body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;
background:#0f172a;color:#e5e7eb;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;padding:24px}}
.box{{width:100%;max-width:380px;background:#111827;border:1px solid #1f2937;border-radius:16px;padding:28px;text-align:center}}
h1{{font-size:20px;margin:0 0 6px}}p{{color:#9ca3af;font-size:14px;margin:0 0 18px}}
button{{width:100%;margin-top:12px;padding:12px;border:0;border-radius:10px;background:#a855f7;color:#fff;font-size:15px;font-weight:600;cursor:pointer}}
button.ghost{{background:transparent;border:1px solid #374151;color:#9ca3af;font-weight:500}}
.decl{{color:#9ca3af;font-size:14px;margin:0}}
.err{{color:#f87171;font-size:13px;margin-top:12px}}
</style></head>
<body><div class="box"{redirect_attr}>
<h1>{heading}</h1>
<p>{message}</p>
<button id="acc" type="button">{confirm_label}</button>
<button id="dec" type="button" class="ghost">No thanks</button>
<p id="err" class="err" style="display:none">Something went wrong. Please try again.</p>
<div id="declined" style="display:none"><p class="decl">{decline_note}</p></div>
</div>
<script>
(function(){{var box=document.querySelector('.box'),acc=document.getElementById('acc'),
dec=document.getElementById('dec'),err=document.getElementById('err'),dn=document.getElementById('declined');
var redirect=box.getAttribute('data-redirect'),busy=false;
function fail(){{acc.disabled=false;err.style.display='block';}}
function settle(decision,done){{
if(busy)return;busy=true;
fetch('{action}',{{method:'POST',headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{gate:'{gate}',decision:decision}})}})
.then(function(r){{busy=false;if(r.ok){{done();}}else{{fail();}}}})
.catch(function(){{busy=false;fail();}});}}
dec.addEventListener('click',function(){{
settle('declined',function(){{
if(redirect){{location.href=redirect;return;}}
acc.style.display='none';dec.style.display='none';err.style.display='none';dn.style.display='block';}});}});
acc.addEventListener('click',function(){{
acc.disabled=true;
settle('accepted',function(){{location.reload();}});}});
}})();
</script>
</body></html>"#,
        title = title,
        heading = heading,
        message = html_escape(message),
        confirm_label = confirm_label,
        action = action,
        redirect_attr = redirect_attr,
        gate = gate,
        decline_note = html_escape(decline_note)
    )
}

/// Set a card's consent / age gate. Mirror of `set_card_password`: same plan gate
/// (`has_card_gating` ⇒ 402 without it), same tenant-scoped ownership check, same
/// 400 shapes. Absent keys leave the current value untouched (partial update), and an
/// empty string for the message or the redirect clears it (NULL).
pub async fn set_card_gating(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(card_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    use sqlx::Row;
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // Selling point of Suite/Agency — a plan without it gets 402 UpgradeRequired
    // rather than a silently ignored write.
    crate::features::enforce_feature_flag(&state, tenant_id, "has_card_gating", "Card gating")
        .await?;
    // Same ownership check create_button / set_card_password use.
    let owns_card: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM kinetic_cards WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(false);
    if !owns_card {
        return Err(AppError::NotFound("Card not found".into()));
    }

    let current = sqlx::query(
        "SELECT consent_required, age_gate_type, age_gate_message, consent_decline_redirect FROM kinetic_cards WHERE id = $1 AND tenant_id = $2",
    )
    .bind(card_id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Card not found".into()))?;
    let current_consent: bool = current
        .try_get::<Option<bool>, _>("consent_required")
        .unwrap_or(None)
        .unwrap_or(false);
    let current_age_type: Option<String> = current
        .try_get::<Option<String>, _>("age_gate_type")
        .unwrap_or(None);
    let current_message: Option<String> = current
        .try_get::<Option<String>, _>("age_gate_message")
        .unwrap_or(None);
    let current_redirect: Option<String> = current
        .try_get::<Option<String>, _>("consent_decline_redirect")
        .unwrap_or(None);

    // Validate everything BEFORE the UPDATE: nothing unvalidated may reach the columns.
    let consent_required = match optional_json_bool(&body, "consent_required")? {
        Some(v) => v,
        None => current_consent,
    };
    let age_gate_type = match optional_json_str(&body, "age_gate_type")? {
        Some(v) => normalize_age_gate_type(v)?,
        None => current_age_type,
    };
    let age_gate_message = match optional_json_str(&body, "age_gate_message")? {
        Some(v) => {
            let v = v.trim();
            if v.is_empty() {
                None
            } else {
                Some(v.to_string())
            }
        }
        None => current_message,
    };
    let consent_decline_redirect = match optional_json_str(&body, "consent_decline_redirect")? {
        Some(v) => {
            let v = v.trim();
            if v.is_empty() {
                None
            } else if safe_redirect_target(v).is_some() {
                Some(v.to_string())
            } else {
                return Err(AppError::BadRequest(
                    "consent_decline_redirect must be an http:// or https:// URL".into(),
                ));
            }
        }
        None => current_redirect,
    };

    sqlx::query(
        "UPDATE kinetic_cards SET consent_required = $3, age_gate_type = $4, age_gate_message = $5, consent_decline_redirect = $6 WHERE id = $1 AND tenant_id = $2",
    )
    .bind(card_id)
    .bind(tenant_id)
    .bind(consent_required)
    .bind(age_gate_type.as_deref())
    .bind(age_gate_message.as_deref())
    .bind(consent_decline_redirect.as_deref())
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({
        "id": card_id,
        "consent_required": consent_required,
        "age_gate_type": age_gate_type.unwrap_or_else(|| "none".to_string()),
        "age_gate_message": age_gate_message,
        "consent_decline_redirect": consent_decline_redirect,
        "message": "Card gating saved"
    })))
}

#[derive(serde::Deserialize)]
pub struct CardGateConfirmRequest {
    #[serde(default)]
    pub gate: String,
    /// "accepted" (the confirm button) or "declined" (the No-thanks button). Absent means
    /// accepted, which keeps every already-shipped gate page working.
    #[serde(default)]
    pub decision: String,
}

/// The gate columns, as one value both page types (kinetic cards and mini pages) feed into the
/// SAME decision path. Keeping this shared is what makes the two page types indistinguishable to
/// a visitor and keeps their evidence rows in one table (kanban t_78c342b5).
pub(crate) struct GateConfig {
    pub tenant_id: Uuid,
    pub consent_required: bool,
    pub age_gate_type: Option<String>,
    pub age_gate_message: Option<String>,
    pub consent_decline_redirect: Option<String>,
}

/// Exactly the sentence the renderer shows for this gate. The interstitial and the evidence row
/// both call this, so a stored decision can never claim the visitor accepted wording that was
/// not on their screen.
pub(crate) fn gate_wording(cfg: &GateConfig, gate: &str) -> String {
    let msg = cfg.age_gate_message.as_deref().unwrap_or("").trim();
    if !msg.is_empty() {
        return msg.to_string();
    }
    if gate == "age" {
        age_gate_default_message(cfg.age_gate_type.as_deref().unwrap_or("")).to_string()
    } else {
        "We need your consent before showing this page.".to_string()
    }
}

/// Record what a visitor was shown and what they answered. One row per decision, in the shared
/// `page_gate_decisions` table (migration 175), for BOTH page kinds — this is the evidence a
/// business may have to produce for "they said they were 18". The IP is HMACed with the app
/// secret: enough to correlate a dispute, never a plain address at rest.
#[allow(clippy::too_many_arguments)] // the decision's own fields; a struct here would be one call site's noise
pub(crate) async fn record_gate_decision(
    pool: &sqlx::PgPool,
    secret: &str,
    tenant_id: Uuid,
    page_kind: &str,
    page_id: Uuid,
    gate: &str,
    decision: &str,
    age_gate_type: Option<&str>,
    wording: &str,
    headers: &axum::http::HeaderMap,
) -> Result<(), sqlx::Error> {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    let ip_hash: Option<String> = ip.map(|ip| {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        hex::encode(ring::hmac::sign(&key, format!("gate-ip:{ip}").as_bytes()).as_ref())
    });
    let user_agent: Option<String> = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|ua| ua.chars().take(500).collect());
    let wording_sha256 = hex::encode(ring::digest::digest(
        &ring::digest::SHA256,
        wording.as_bytes(),
    ));
    sqlx::query(
        "INSERT INTO page_gate_decisions \
           (tenant_id, page_kind, page_id, gate, decision, age_gate_type, wording, wording_sha256, ip_hash, user_agent) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(tenant_id)
    .bind(page_kind)
    .bind(page_id)
    .bind(gate)
    .bind(decision)
    .bind(age_gate_type)
    .bind(wording)
    .bind(wording_sha256)
    .bind(ip_hash.as_deref())
    .bind(user_agent.as_deref())
    .execute(pool)
    .await?;
    Ok(())
}

/// The one decision path: validate the gate against the row's CURRENT configuration, record the
/// decision as evidence, and (only on accept) mint the cookie. `Ok(None)` is a recorded decline.
/// Every refusal is a MODELED answer with its own sentence — a wrong gate or a bad decision is a
/// 400 policy reply, never a 500.
pub(crate) async fn decide_gate(
    state: &AppState,
    cfg: &GateConfig,
    page_kind: &str,
    page_id: Uuid,
    gate: &str,
    decision: &str,
    headers: &axum::http::HeaderMap,
) -> Result<Option<String>, (StatusCode, Value)> {
    let decision = match decision.trim() {
        "" | "accepted" => "accepted",
        "declined" => "declined",
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                json!({"confirmed": false, "error": "decision must be \"accepted\" or \"declined\""}),
            ))
        }
    };
    let (cookie_name, token, age_type) = match gate {
        "consent" => {
            if !cfg.consent_required {
                return Err((
                    StatusCode::BAD_REQUEST,
                    json!({"confirmed": false, "error": "This page does not ask for consent"}),
                ));
            }
            let decline = cfg.consent_decline_redirect.clone().unwrap_or_default();
            (
                format!("kc_consent_{}", page_id.simple()),
                card_unlock_token(
                    &state.jwt_secret,
                    &page_id,
                    &consent_gate_signature(&decline),
                ),
                None,
            )
        }
        "age" => {
            let t = cfg
                .age_gate_type
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_string();
            if !is_age_gate_type(&t) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    json!({"confirmed": false, "error": "This page has no age gate"}),
                ));
            }
            (
                format!("kc_age_{}", page_id.simple()),
                card_unlock_token(&state.jwt_secret, &page_id, &age_gate_signature(&t)),
                Some(t),
            )
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                json!({"confirmed": false, "error": "gate must be \"consent\" or \"age\""}),
            ))
        }
    };
    let wording = gate_wording(cfg, gate);
    record_gate_decision(
        &state.pool,
        &state.jwt_secret,
        cfg.tenant_id,
        page_kind,
        page_id,
        gate,
        decision,
        age_type.as_deref(),
        &wording,
        headers,
    )
    .await
    .map_err(|e| {
        tracing::error!(
            "gate decision could not be recorded ({} {}): {}",
            page_kind,
            page_id,
            e
        );
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"confirmed": false, "error": "The decision could not be recorded"}),
        )
    })?;
    if decision == "declined" {
        return Ok(None);
    }
    Ok(Some(format!(
        "{cookie_name}={token}; Path=/; Max-Age=604800; HttpOnly; SameSite=Lax"
    )))
}

/// POST /api/v1/kinetic/cards/:id/gate — an anonymous viewer's own confirmation (or refusal) of a
/// consent or age gate; sets the matching cookie so the interstitial can reload into the real card.
///
/// Public (`auth/global_auth.rs` lets this one path through unauthenticated) and
/// deliberately tenant-agnostic: the viewer is anonymous, the card is addressed by id,
/// and the only thing issued is the same HMAC the renderer recomputes for that card's
/// *current* gate configuration. A gate that is not configured answers 400, so a stale
/// page can never mint a cookie for a gate the owner has switched off.
pub async fn confirm_card_gate(
    axum::extract::Path(card_id): axum::extract::Path<Uuid>,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<CardGateConfirmRequest>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT tenant_id, consent_required, age_gate_type, age_gate_message, consent_decline_redirect \
         FROM kinetic_cards WHERE id = $1 LIMIT 1",
    )
    .bind(card_id)
    .fetch_optional(&state.pool)
    .await;
    let r = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return (
                axum::http::StatusCode::NOT_FOUND,
                Json(json!({"confirmed": false, "error": "Card not found"})),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(
                "confirm_card_gate lookup failed for card {}: {}",
                card_id,
                e
            );
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"confirmed": false, "error": "Lookup failed"})),
            )
                .into_response();
        }
    };
    let cfg = GateConfig {
        tenant_id: r.try_get("tenant_id").unwrap_or_default(),
        consent_required: r
            .try_get::<Option<bool>, _>("consent_required")
            .unwrap_or(None)
            .unwrap_or(false),
        age_gate_type: r
            .try_get::<Option<String>, _>("age_gate_type")
            .unwrap_or(None),
        age_gate_message: r
            .try_get::<Option<String>, _>("age_gate_message")
            .unwrap_or(None),
        consent_decline_redirect: r
            .try_get::<Option<String>, _>("consent_decline_redirect")
            .unwrap_or(None),
    };
    match decide_gate(
        &state,
        &cfg,
        "card",
        card_id,
        req.gate.trim(),
        &req.decision,
        &headers,
    )
    .await
    {
        Ok(Some(cookie)) => (
            axum::http::StatusCode::OK,
            [(axum::http::header::SET_COOKIE, cookie)],
            Json(json!({"confirmed": true})),
        )
            .into_response(),
        Ok(None) => (
            axum::http::StatusCode::OK,
            Json(json!({"confirmed": false, "declined": true})),
        )
            .into_response(),
        Err((status, body)) => (status, Json(body)).into_response(),
    }
}

#[derive(serde::Deserialize)]
pub struct CardUnlockRequest {
    pub password: String,
}

/// POST /<k|b|c|m|f|h|thank>/:slug/unlock — verifies the card password and sets the
/// unlock cookie. Response shape is JSON; the gate page reloads on 2xx.
/// `POST /u/:username/:slug/unlock` — the nested address's password gate (the card is resolved
/// from the slug and the host's workspace, exactly like the flat route).
pub async fn unlock_card_nested(
    axum::extract::Path((_username, slug)): axum::extract::Path<(String, String)>,
    host: axum::extract::Host,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<CardUnlockRequest>,
) -> axum::response::Response {
    unlock_card(
        axum::extract::Path(slug),
        host,
        headers,
        State(state),
        Json(req),
    )
    .await
}

pub async fn unlock_card(
    axum::extract::Path(slug): axum::extract::Path<String>,
    axum::extract::Host(host): axum::extract::Host,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<CardUnlockRequest>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    use sqlx::Row;
    // The card whose password is being checked is the card the host's workspace owns
    // (t_89f6de9c): on a branded domain the visitor is unlocking the page they can see, never
    // another workspace's same-named card.
    let scope = request_scope(&state, &host, &headers).await;
    let row = sqlx::query(
        "SELECT id, password_hash FROM kinetic_cards WHERE slug = $1 AND is_active \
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
                axum::http::StatusCode::NOT_FOUND,
                Json(json!({"unlocked": false, "error": "Card not found"})),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("unlock_card lookup failed for slug '{}': {}", slug, e);
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"unlocked": false, "error": "Lookup failed"})),
            )
                .into_response();
        }
    };
    let card_id: Uuid = r.try_get("id").unwrap_or_default();
    let stored: Option<String> = r.try_get("password_hash").unwrap_or(None);
    let stored = stored.filter(|h| !h.trim().is_empty());
    let stored = match stored {
        Some(h) => h,
        None => {
            return (
                axum::http::StatusCode::BAD_REQUEST,
                Json(json!({"unlocked": false, "error": "This card is not password protected"})),
            )
                .into_response()
        }
    };
    if !verify_card_password(&req.password, &stored) {
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            Json(json!({"unlocked": false, "error": "Incorrect password"})),
        )
            .into_response();
    }
    let token = card_unlock_token(&state.jwt_secret, &card_id, &stored);
    let cookie = format!(
        "kc_gate_{}={}; Path=/; Max-Age=604800; HttpOnly; SameSite=Lax",
        card_id.simple(),
        token
    );
    (
        axum::http::StatusCode::OK,
        [(axum::http::header::SET_COOKIE, cookie)],
        Json(json!({"unlocked": true})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cid() -> Uuid {
        Uuid::parse_str("8f1a1a2b-3c4d-4e5f-8a9b-0c1d2e3f4a5b").unwrap()
    }

    // kanban t_7c3a96d3 — the sandbox is the security boundary for custom code. Scripts must be
    // PRESERVED (a chatbot/ADA widget is a <script> tag) and the frame must have an opaque origin:
    // `sandbox` carries `allow-scripts` but NEVER `allow-same-origin` (the pair lets a script shed
    // its own sandbox). Empty code renders nothing, so a code-less card is byte-identical to before.
    #[test]
    fn custom_code_frame_sandboxes_and_preserves_scripts() {
        let empty = sandboxed_code_frame("", "header");
        assert!(empty.is_empty());
        assert!(sandboxed_code_frame("   \n  ", "body").is_empty());

        let code = "<script>window.parent.document.title = 'pwn'</script><div id=\"chat\">hi</div>";
        let frame = sandboxed_code_frame(code, "header");
        assert!(frame.contains("<iframe"));
        assert!(frame.contains("sandbox=\"allow-scripts"));
        assert!(
            !frame.contains("allow-same-origin"),
            "frame must stay opaque: {frame}"
        );
        assert!(frame.contains("srcdoc="));
        // the script is ESCAPED for the attribute, never stripped — the browser decodes it back and
        // runs it inside the frame.
        assert!(
            frame.contains("&lt;script&gt;"),
            "script must survive as escaped text: {frame}"
        );
        assert!(frame.contains("&lt;/script&gt;"));
        // the raw script must NOT appear unescaped inside the srcdoc attribute (it would break the
        // attribute and leak into the parent markup).
        assert!(!frame.contains("<script>window.parent"));
    }

    #[test]
    fn consent_cookie_is_bound_to_the_gate_configuration() {
        let base = card_unlock_token("secret", &cid(), &consent_gate_signature(""));
        // stable for one configuration, so a viewer's cookie survives a reload
        assert_eq!(
            base,
            card_unlock_token("secret", &cid(), &consent_gate_signature(""))
        );
        // reconfiguring the gate invalidates outstanding consent cookies
        assert_ne!(
            base,
            card_unlock_token(
                "secret",
                &cid(),
                &consent_gate_signature("https://declined.test/bye")
            )
        );
        // scoped to the card and to the server secret
        assert_ne!(
            base,
            card_unlock_token("secret", &Uuid::new_v4(), &consent_gate_signature(""))
        );
        assert_ne!(
            base,
            card_unlock_token("other-secret", &cid(), &consent_gate_signature(""))
        );
    }

    #[test]
    fn age_cookie_is_bound_to_the_age_gate_type() {
        let t18 = card_unlock_token("secret", &cid(), &age_gate_signature("age_18"));
        let t21 = card_unlock_token("secret", &cid(), &age_gate_signature("age_21"));
        assert_ne!(t18, t21);
        assert_eq!(
            t18,
            card_unlock_token("secret", &cid(), &age_gate_signature("age_18"))
        );
        // an age cookie and a consent cookie never collide, even on the same input
        assert_ne!(
            t18,
            card_unlock_token("secret", &cid(), &consent_gate_signature("age_18"))
        );
    }

    #[test]
    fn age_gate_allowlist_accepts_the_four_legal_values_and_rejects_age_16() {
        for ok in ["age_18", "age_21", "custom"] {
            assert!(is_age_gate_type(ok), "{ok} should be a real age gate");
        }
        for bad in [
            "none", "", "age_16", "AGE_18", "age18", "custom ", "yes", "true",
        ] {
            assert!(!is_age_gate_type(bad), "{bad} must not render an age gate");
        }
        // the setter's normaliser: legal values stored, 'none'/empty cleared, junk 400s
        assert_eq!(
            normalize_age_gate_type("age_18").unwrap(),
            Some("age_18".to_string())
        );
        assert_eq!(
            normalize_age_gate_type("custom").unwrap(),
            Some("custom".to_string())
        );
        assert_eq!(normalize_age_gate_type("none").unwrap(), None);
        assert_eq!(normalize_age_gate_type("").unwrap(), None);
        assert!(normalize_age_gate_type("age_16").is_err());
    }

    #[test]
    fn redirect_validator_rejects_javascript_and_data_schemes() {
        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "ftp://example.com/x",
            "//evil.example.com",
            "/local/path",
            "https://",
            "http://",
            "https://example.com/a b",
            "https://example.com/a\nb",
        ] {
            assert_eq!(
                safe_redirect_target(bad),
                None,
                "{bad:?} must not be an accepted decline target"
            );
        }
        assert_eq!(
            safe_redirect_target("https://example.com/declined"),
            Some("https://example.com/declined")
        );
        assert_eq!(
            safe_redirect_target("  http://example.com/x  "),
            Some("http://example.com/x")
        );
        assert_eq!(
            safe_redirect_target("HTTPS://Example.com/x"),
            Some("HTTPS://Example.com/x")
        );
    }

    #[test]
    fn interstitial_escapes_owner_text_and_only_emits_a_validated_redirect() {
        let action = format!("/api/v1/kinetic/cards/{}/gate", cid());
        let html = render_gate_interstitial(
            "Card &amp; Co",
            "age",
            "You must be 18+ <script>alert(1)</script>",
            &action,
            safe_redirect_target("https://ok.test/bye"),
            "You must be 18 or over to view this page.",
        );
        assert!(html.contains("You must be 18+ &lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains(" data-redirect=\"https://ok.test/bye\""));
        assert!(html.contains("Age verification"));
        // no valid target => no attribute at all, so decline shows the neutral panel
        let html2 = render_gate_interstitial(
            "T",
            "consent",
            "hello",
            &action,
            safe_redirect_target("javascript:alert(1)"),
            "No problem — this page will not be shown.",
        );
        // no valid target => no attribute is emitted at all (the script's own
        // getAttribute('data-redirect') lookup is still there and reads null), so
        // decline shows the neutral panel instead of navigating
        assert!(!html2.contains("data-redirect=\""));
        assert!(html2.contains(&format!("/api/v1/kinetic/cards/{}/gate", cid())));
        assert!(html2.contains("Before you continue"));
    }

    /// The card lead form harvests the posted body through the fleet contract: the five standard
    /// fields are recognised (bare `name` → first_name), and every other configured field survives
    /// at the root of `custom_fields` under its own label — nothing is dropped.
    #[test]
    fn card_harvest_recognises_standard_fields_and_keeps_the_rest() {
        let body = json!({
            "name": "Ada Lovelace",
            "email": "Ada@Example.com",
            "phone": "+1 (813) 555-0197",
            "company": "Analytical Engines",
            "budget": "5000",
            "message": "hello",
        });
        let body = body.as_object().cloned().unwrap_or_default();
        let h = crate::security::lead_capture::harvest(
            &body,
            &[
                "website",
                "message",
                "notes",
                "utm_source",
                "utm_medium",
                "utm_campaign",
                "referrer_url",
            ],
        )
        .unwrap();
        assert_eq!(h.first_name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(h.email.as_deref(), Some("ada@example.com"));
        assert_eq!(h.phone.as_deref(), Some("+18135550197"));
        assert_eq!(h.business_name.as_deref(), Some("Analytical Engines"));
        assert_eq!(h.custom_fields.get("budget"), Some(&json!("5000")));
        assert!(!h.custom_fields.contains_key("message"));
    }

    /// Every named field is trimmed and blank-as-absent, and `notes` falls back to `message` —
    /// the two rules the handler's insert and its 400 rest on.
    #[test]
    fn card_lead_field_trims_and_treats_blank_as_absent() {
        assert_eq!(
            card_lead_field(&json!({"x": "  y  "}), "x"),
            Some("y".to_string())
        );
        assert_eq!(card_lead_field(&json!({"x": "   "}), "x"), None);
        assert_eq!(card_lead_field(&json!({"x": 7}), "x"), None);
        assert_eq!(card_lead_field(&json!({}), "x"), None);
    }
}

#[cfg(test)]
mod t114_write_key_tests {
    use super::*;
    use serde_json::json;

    /// The honest key wins, and an explicit empty array CLEARS the column (`Some([])`), which is
    /// what "remove every block" means.
    #[test]
    fn layout_blocks_is_the_key_that_carries_blocks() {
        let b = json!({"layout_blocks":[{"type":"hero","title":"Hi"}]});
        assert_eq!(
            blocks_from_body(&b),
            Some(json!([{"type":"hero","title":"Hi"}]))
        );
        let empty = json!({"layout_blocks":[]});
        assert_eq!(blocks_from_body(&empty), Some(json!([])));
    }

    /// The documented legacy alias still works when it is an ARRAY of blocks, and is ignored when
    /// it is not (a `social_links` that is an object is not a block list).
    #[test]
    fn social_links_is_only_an_alias_for_an_array_of_blocks() {
        let legacy = json!({"social_links":[{"type":"hero"}]});
        assert_eq!(blocks_from_body(&legacy), Some(json!([{"type":"hero"}])));
        assert_eq!(
            blocks_from_body(&json!({"social_links":{"linkedin":"https://x"}})),
            None
        );
        assert_eq!(blocks_from_body(&json!({"social_links":"https://x"})), None);
    }

    /// A body with neither key leaves the column alone on update (None -> COALESCE keeps it).
    #[test]
    fn neither_key_means_leave_the_column_alone() {
        assert_eq!(blocks_from_body(&json!({"title":"x"})), None);
        // An explicit null is "not supplied" too: `[]` is how a client clears the column, and
        // binding a JSON null would store the literal `null` there.
        assert_eq!(blocks_from_body(&json!({"layout_blocks":null})), None);
    }

    /// `layout_blocks` present and `social_links` present: the honest key wins.
    #[test]
    fn layout_blocks_wins_over_the_legacy_alias() {
        let b = json!({"layout_blocks":[{"type":"features"}],"social_links":[{"type":"hero"}]});
        assert_eq!(blocks_from_body(&b), Some(json!([{"type":"features"}])));
    }

    /// The six social columns are read in a fixed order, and an ABSENT key is None (leave alone)
    /// while the editor's `""` is Some("") (clear it).
    #[test]
    fn the_six_social_columns_are_read_by_column_name() {
        let v = social_column_values(&json!({
            "linkedin_url":"https://linkedin.com/in/x", "twitter_url":"",
            "instagram_url":"https://instagram.com/x", "tiktok_url":"https://tiktok.com/@x",
            "youtube_url":"https://youtube.com/@x", "facebook_url":"https://facebook.com/x"
        }));
        assert_eq!(v.len(), 6);
        assert_eq!(v[0].as_deref(), Some("https://linkedin.com/in/x"));
        assert_eq!(v[1].as_deref(), Some(""));
        assert_eq!(v[5].as_deref(), Some("https://facebook.com/x"));
        let absent = social_column_values(&json!({"title":"x"}));
        assert!(absent.iter().all(|v| v.is_none()));
    }
}

#[cfg(test)]
mod canonical_address_tests {
    use super::*;

    /// A card's canonical must be the address that ANSWERS 200 (kanban t_c4fcafa7). Every card
    /// vhost 301s `/k/<slug>` onto `/<slug>`, so the short form is the canonical — measured live
    /// 2026-11-28 on c.zaarhub.com and kntcrd.com.
    #[test]
    fn a_kinetic_canonical_is_the_short_address_that_answers_200() {
        assert_eq!(
            resolve_canonical_url("c.zaarhub.com", "k", "david"),
            "https://c.zaarhub.com/david"
        );
        assert_eq!(
            resolve_canonical_url("kntcrd.com", "k", "david"),
            "https://kntcrd.com/david"
        );
        assert_eq!(
            resolve_canonical_url("www.kntcrd.com", "k", "david"),
            "https://www.kntcrd.com/david"
        );
        assert_eq!(
            resolve_canonical_url("zaarhub.kntcrd.com", "k", "david"),
            "https://zaarhub.kntcrd.com/david"
        );
    }

    /// The funnelswift.net shells do not route the short form (`funnelswift.net/<slug>` is a 404
    /// there, measured 2026-11-28), so a card's canonical names its kntcrd.com short address,
    /// which does answer 200 — never the shell's own 404 path.
    #[test]
    fn a_funnelswift_shell_canonical_is_the_kntcrd_short_address() {
        assert_eq!(
            resolve_canonical_url("funnelswift.net", "k", "david"),
            "https://kntcrd.com/david"
        );
        assert_eq!(
            resolve_canonical_url("app.funnelswift.net", "k", "david"),
            "https://kntcrd.com/david"
        );
    }

    /// The five non-default prefixes are redirected by NO vhost, so their own prefixed address is
    /// already the 200 answer and stays the canonical.
    #[test]
    fn a_prefixed_card_keeps_its_own_address() {
        assert_eq!(
            resolve_canonical_url("kntcrd.com", "b", "david"),
            "https://kntcrd.com/b/david"
        );
        assert_eq!(
            resolve_canonical_url("funnelswift.net", "c", "david"),
            "https://kntcrd.com/c/david"
        );
        assert_eq!(
            resolve_canonical_url("c.zaarhub.com", "thank", "david"),
            "https://c.zaarhub.com/thank/david"
        );
    }

    /// Case and port never leak into a printed address.
    #[test]
    fn host_is_lowercased_and_the_port_is_dropped() {
        assert_eq!(
            resolve_canonical_url("C.ZaarHub.com:443", "k", "david"),
            "https://c.zaarhub.com/david"
        );
    }

    /// A renamed card's retired address costs ONE hop on a card vhost, and stays on the prefixed
    /// URL only where that prefixed URL is itself the 200 answer (the funnelswift.net shell).
    #[test]
    fn a_retired_address_targets_the_200_address() {
        assert_eq!(
            retired_address_target("c.zaarhub.com", "k", "david"),
            "/david"
        );
        assert_eq!(
            retired_address_target("www.kntcrd.com", "k", "david"),
            "/david"
        );
        assert_eq!(
            retired_address_target("funnelswift.net", "k", "david"),
            "/k/david"
        );
        assert_eq!(
            retired_address_target("kntcrd.com", "b", "david"),
            "/b/david"
        );
    }

    /// The sentence stored as consent/age evidence is THE SENTENCE ON THE SCREEN: the interstitial
    /// and the evidence row both go through `gate_wording` (kanban t_78c342b5), so a stored
    /// decision can never claim wording the visitor did not see. The mini page's renderer uses the
    /// same function, which is why one test covers both page types.
    #[test]
    fn the_recorded_wording_is_the_sentence_on_the_screen() {
        let cfg = |msg: Option<&str>, age: Option<&str>| GateConfig {
            tenant_id: Uuid::nil(),
            consent_required: true,
            age_gate_type: age.map(str::to_string),
            age_gate_message: msg.map(str::to_string),
            consent_decline_redirect: None,
        };
        // No owner message => the per-gate default, age gates get their own sentence.
        assert_eq!(
            gate_wording(&cfg(None, None), "consent"),
            "We need your consent before showing this page."
        );
        assert_eq!(
            gate_wording(&cfg(None, Some("age_18")), "age"),
            "You must be 18 or over to view this page."
        );
        assert_eq!(
            gate_wording(&cfg(None, Some("age_21")), "age"),
            "You must be 21 or over to view this page."
        );
        // The owner's own message wins for BOTH gates, exactly as the renderer shows it.
        assert_eq!(
            gate_wording(
                &cfg(Some("  Adults only, please.  "), Some("age_21")),
                "age"
            ),
            "Adults only, please."
        );
        assert_eq!(
            gate_wording(&cfg(Some("Adults only, please."), None), "consent"),
            "Adults only, please."
        );
    }
}
