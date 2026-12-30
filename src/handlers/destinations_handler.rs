//! `GET /api/v1/kinetic/destinations` — the pages a BUTTON can point at (kanban t_e669b079).
//!
//! WHY THIS EXISTS. The button editor offered a bare URL box, so the easiest thing a person could
//! do was paste a third-party link; remembering and typing your own page address was the harder
//! path. This answers with the pages the caller's workspace ALREADY owns — every kinetic card
//! (bio link / digital business card / micro page) and every mini page — so the editor can put a
//! picker on the field and still accept any pasted link.
//!
//! THE URL IS THE ACCOUNT'S OWN ADDRESS (ARCHITECTURE §4.13). It is built from the verified custom
//! domain when the workspace has one, otherwise from `<subdomain>.<product domain>`. The shared
//! product host is never returned: a link on it is every tenant's front door, so two customers who
//! both have `/spring-sale` would hand out the same address.

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

/// The product host an account's subdomain hangs off. Deliberately the SAME value as
/// `kinetic_handler::PRODUCT_DOMAIN` (kept local so this module does not edit the card handler);
/// a host change must update both.
const PRODUCT_DOMAIN: &str = "funnelswift.net";

/// Micro pages are served from `/funnel/<slug>` on the SAME address host.
const FUNNEL_PREFIX: &str = "/funnel/";

/// The kind shown beside the label. David's 2026-12-11 vocabulary: three page types a customer
/// sees (Bio Link, Digital Business Card, Micro Page); `mini_funnel`/`hero` are STYLES a stored
/// micro page may still carry, so they read as a micro page rather than a retired product name.
fn kind_label(template_type: &str) -> &'static str {
    match template_type.trim().to_ascii_lowercase().as_str() {
        "business_card" => "Digital business card",
        "bio_link" => "Bio link",
        "mini_page" | "mini_funnel" | "hero" | "hero_page" => "Micro page",
        "thank_you" => "Thank you page",
        _ => "Page",
    }
}

pub async fn list_destinations(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let settings = sqlx::query_as::<_, (String, String)>(
        "SELECT key, COALESCE(value #>> '{}', '') FROM tenant_settings WHERE tenant_id = $1 \
         AND key IN ('subdomain','custom_domain','custom_domain_status')",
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
    let subdomain = get("subdomain").trim().to_ascii_lowercase();
    let custom = get("custom_domain").trim().to_ascii_lowercase();
    let custom_verified = get("custom_domain_status") == "verified";

    // The username model (David, 2026-12-30): cards are addressed kntcrd.com/<username>/<slug>; a
    // verified custom domain keeps its own /<slug>. Micro pages still live at /funnel/<slug> on the
    // workspace's label host, so they get their own base below.
    let (base, address_kind) = if custom_verified && !custom.is_empty() {
        (format!("https://{custom}"), "custom_domain")
    } else if !subdomain.is_empty() {
        (format!("https://kntcrd.com/{subdomain}"), "subdomain")
    } else {
        (String::new(), "none")
    };
    let funnel_base = if custom_verified && !custom.is_empty() {
        format!("https://{custom}")
    } else if !subdomain.is_empty() {
        format!("https://{subdomain}.{PRODUCT_DOMAIN}")
    } else {
        String::new()
    };

    if base.is_empty() {
        // No address yet: the pages exist but there is no link to hand out. Say so instead of
        // inventing one on the shared host (ARCHITECTURE §4.13) — the console already tells the
        // owner to choose an address, and this is the same sentence.
        return Ok(Json(json!({
            "destinations": [],
            "address": Value::Null,
            "address_kind": address_kind,
            "note": "Choose your address first — every page link starts with it.",
        })));
    }

    let mut rows: Vec<(String, Value)> = Vec::new();

    let cards = sqlx::query(
        "SELECT id, title, slug, COALESCE(template_type, '') AS template_type, \
                updated_at::text AS updated_at \
         FROM kinetic_cards WHERE tenant_id = $1",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    for r in cards {
        let slug: String = r.try_get("slug").unwrap_or_default();
        if slug.trim().is_empty() {
            continue;
        }
        let title: String = r.try_get("title").unwrap_or_default();
        let tt: String = r.try_get("template_type").unwrap_or_default();
        let stamp: String = r.try_get("updated_at").unwrap_or_default();
        let path = if custom_verified && !custom.is_empty() {
            format!("/{slug}")
        } else {
            format!("/{subdomain}/{slug}")
        };
        rows.push((
            stamp,
            json!({
                "id": r.try_get::<Uuid, _>("id").map(|u| u.to_string()).unwrap_or_default(),
                "kind": "card",
                "kind_label": kind_label(&tt),
                "template_type": tt,
                "label": if title.trim().is_empty() { slug.clone() } else { title },
                "path": path,
                "url": format!("{base}{path}"),
                "updated_at": r.try_get::<String, _>("updated_at").unwrap_or_default(),
            }),
        ));
    }

    // `funnels` carries no `updated_at` (measured: id, tenant_id, name, slug, created_at,
    // headline, subheadline, cta_label, thank_you, is_active, ask_phone, views), so newest-first
    // uses created_at. A slugless row is a draft with no address and is not a destination.
    let funnels = sqlx::query(
        "SELECT id, name, slug, created_at::text AS created_at \
         FROM funnels WHERE tenant_id = $1 AND slug IS NOT NULL AND btrim(slug) <> ''",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    for r in funnels {
        let slug: String = r.try_get("slug").unwrap_or_default();
        let name: String = r.try_get("name").unwrap_or_default();
        let stamp: String = r.try_get("created_at").unwrap_or_default();
        rows.push((
            stamp,
            json!({
                "id": r.try_get::<Uuid, _>("id").map(|u| u.to_string()).unwrap_or_default(),
                "kind": "mini_page",
                "kind_label": "Micro page",
                "template_type": "mini_page",
                "label": if name.trim().is_empty() { slug.clone() } else { name },
                "path": format!("{FUNNEL_PREFIX}{slug}"),
                "url": format!("{funnel_base}{FUNNEL_PREFIX}{slug}"),
                "updated_at": r.try_get::<String, _>("created_at").unwrap_or_default(),
            }),
        ));
    }

    // Newest first across BOTH page kinds, so the page the owner just edited is at the top.
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let destinations: Vec<Value> = rows.into_iter().map(|(_, v)| v).collect();
    let count = destinations.len();

    Ok(Json(json!({
        "destinations": destinations,
        "address": base,
        "address_kind": address_kind,
        "count": count,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_labels_follow_the_three_page_types() {
        assert_eq!(kind_label("bio_link"), "Bio link");
        assert_eq!(kind_label("business_card"), "Digital business card");
        // A stored micro page keeps its STYLE value; it must still read as one product.
        assert_eq!(kind_label("mini_funnel"), "Micro page");
        assert_eq!(kind_label("hero"), "Micro page");
        assert_eq!(kind_label("BIO_LINK"), "Bio link");
        assert_eq!(kind_label(""), "Page");
    }
}
