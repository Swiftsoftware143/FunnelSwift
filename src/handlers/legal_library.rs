//! Legal Library — the ONE resolver every surface calls at runtime (David fleet standard
//! 2026-12-15, bus seq 6104).
//!
//! Each ACCOUNT (a FunnelSwift tenant/workspace) stores its legal text ONCE in `legal_documents`,
//! keyed by `(tenant_id, doc_key)`. New campaigns/cards/emails inherit the account default (no
//! copy-paste); a surface may carry a per-item override; editing the default updates every item
//! still pointing at it.
//!
//! Resolution order (one place, every consumer calls it):
//!   item override -> user override -> account default -> pre-populated sample -> empty.
//!
//! The two-level rule (David 2026-12-15): the ADMIN sets the account default (user_id IS NULL);
//! a USER may customise their own text (user_id = their id) which overrides the default for the
//! surfaces they own, falling back to the default when not customised.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// The doc kinds this app ships. `doc_key`, human title, and the shared-page slug. `reward_terms`
/// is IncentiveSwift-only and deliberately absent. Every key is editable text (never an enum), so
/// a new kind needs no schema migration — only a row here and a consumer.
pub const DOC_KINDS: &[(&str, &str, &str)] = &[
    ("campaign_rules", "Campaign Rules & Terms", "campaign-rules"),
    ("privacy_policy", "Privacy Policy", "privacy"),
    ("terms_of_service", "Terms of Service", "terms"),
    (
        "affiliate_disclosure",
        "Affiliate Disclosure",
        "affiliate-disclosure",
    ),
    ("gdpr_notice", "GDPR & Data Rights", "gdpr"),
    ("cookie_consent", "Cookie Consent", "cookies"),
];

/// The account default is admin-editable; the user override is the caller's own row (two-level).
const SCOPE_ACCOUNT: &str = "account";
const SCOPE_USER: &str = "user";

/// One resolved document, whatever layer it came from. `source` is one of
/// `item_override | user_override | account_default | sample | empty`, so a caller can render
/// "inherited from the account default" vs "this item overrides it" honestly.
#[derive(Clone, Debug)]
pub struct ResolvedDoc {
    pub doc_key: String,
    pub title: String,
    pub body: String,
    pub ack_line: Option<String>,
    pub source: String,
    pub version: i32,
}

impl ResolvedDoc {
    fn with_source(mut self, source: &str) -> Self {
        self.source = source.to_string();
        self
    }

    fn empty(doc_key: &str) -> Self {
        Self {
            doc_key: doc_key.to_string(),
            title: title_for_key(doc_key).unwrap_or(doc_key).to_string(),
            body: String::new(),
            ack_line: None,
            source: "empty".to_string(),
            version: 0,
        }
    }
}

pub fn title_for_key(key: &str) -> Option<&'static str> {
    DOC_KINDS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, t, _)| *t)
}

pub fn slug_for_key(key: &str) -> Option<&'static str> {
    DOC_KINDS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, _, s)| *s)
}

pub fn key_for_slug(slug: &str) -> Option<&'static str> {
    DOC_KINDS
        .iter()
        .find(|(_, _, s)| *s == slug)
        .map(|(k, _, _)| *k)
}

/// Pre-populated sample text. This is the last real layer above "empty": a brand-new account
/// reads a ready-to-edit sample (the fleet standard says every account starts pre-populated), and
/// the moment the admin saves a row the sample is replaced by the account default. Clearly
/// boilerplate, never presented as the account's own final wording.
fn sample_for(key: &str) -> Option<ResolvedDoc> {
    let (title, body, ack) = match key {
        "campaign_rules" => (
            "Campaign Rules & Terms",
            "By entering this campaign you agree to these rules and terms. Offers, discounts and "
                .to_string()
                + "qualification rules are as described on the campaign page and may be changed or "
                + "withdrawn at any time without notice. Campaigns are void where prohibited by law, "
                + "and no purchase is necessary unless the campaign states otherwise. Eligibility, "
                + "redemption and expiry are as stated in the campaign's own terms, and any decision "
                + "about a claim is final.",
            Some("I agree to the campaign rules and terms.".to_string()),
        ),
        "privacy_policy" => (
            "Privacy Policy",
            "This privacy policy explains what personal information we collect when you use this "
                .to_string()
                + "page, how we use it, and the choices you have. We collect the information you give "
                + "us (for example your name, email address and phone number) and limited technical "
                + "information needed to keep the page working. We use it only to respond to you and to "
                + "run the features you asked for, and we do not sell it. You may ask us to correct, "
                + "export or delete your information at any time.",
            Some("I agree to the Privacy Policy and Terms of Service.".to_string()),
        ),
        "terms_of_service" => (
            "Terms of Service",
            "These terms govern your use of this page and its features. By using the page you agree "
                .to_string()
                + "to these terms. You agree not to misuse the page or to use it for any unlawful "
                + "purpose. The page and its content are provided \"as is\" without warranty of any "
                + "kind. To the fullest extent permitted by law, we are not liable for any indirect or "
                + "consequential loss arising from your use of the page.",
            None,
        ),
        "affiliate_disclosure" => (
            "Affiliate Disclosure",
            "Some links on this page are affiliate links. If you click one and make a purchase, the "
                .to_string()
                + "owner of this page may earn a commission at no extra cost to you. This page is "
                + "independent and the commission does not change what you pay.",
            None,
        ),
        "gdpr_notice" => (
            "GDPR & Data Rights",
            "Where the General Data Protection Regulation applies, you have the right to access, "
                .to_string()
                + "correct, erase and export your personal information, and to withdraw consent you "
                + "have given, at any time. We keep personal information only as long as it is needed "
                + "for the purpose it was collected, and we never use it for a purpose you did not "
                + "agree to. To exercise any of these rights, contact us using the details on this page.",
            Some("I agree to receive marketing messages and to the processing of my information as described.".to_string()),
        ),
        "cookie_consent" => (
            "Cookie Consent",
            "This page uses cookies to remember your choices and to understand how the page is used. "
                .to_string()
                + "You can accept or decline non-essential cookies, and you can change your choice at "
                + "any time. Essential cookies that keep the page working cannot be turned off.",
            None,
        ),
        _ => return None,
    };
    Some(ResolvedDoc {
        doc_key: key.to_string(),
        title: title.to_string(),
        body,
        ack_line: ack,
        source: "sample".to_string(),
        version: 0,
    })
}

async fn fetch_row(
    pool: &PgPool,
    tenant_id: Uuid,
    doc_key: &str,
    user_id: Option<Uuid>,
) -> Option<ResolvedDoc> {
    type Row = (String, String, Option<String>, i32);
    let result = match user_id {
        Some(uid) => {
            sqlx::query_as::<_, Row>(
                "SELECT title, body, ack_line, version FROM legal_documents \
             WHERE tenant_id = $1 AND doc_key = $2 AND user_id = $3",
            )
            .bind(tenant_id)
            .bind(doc_key)
            .bind(uid)
            .fetch_optional(pool)
            .await
        }
        None => {
            sqlx::query_as::<_, Row>(
                "SELECT title, body, ack_line, version FROM legal_documents \
             WHERE tenant_id = $1 AND doc_key = $2 AND user_id IS NULL",
            )
            .bind(tenant_id)
            .bind(doc_key)
            .fetch_optional(pool)
            .await
        }
    };
    let (title, body, ack_line, version) = match result {
        Ok(Some(row)) => row,
        Ok(None) => return None,
        Err(e) => {
            // A resolver read never crashes a public page; a failed lookup falls through to the
            // sample/empty layer, but it is logged so a real outage is not silent.
            tracing::warn!(error = %e, tenant_id = %tenant_id, doc_key = %doc_key, "legal_documents fetch failed");
            return None;
        }
    };
    Some(ResolvedDoc {
        doc_key: doc_key.to_string(),
        title,
        body,
        ack_line,
        source: String::new(), // set by the caller
        version,
    })
}

/// The ONE resolver. `item_override` is the surface's own override body for this doc kind (already
/// extracted from its `legal_overrides`/`field_mapping`), `user_id` is the surface owner's id for
/// the two-level rule. Every consumer (card page, lead snippet, email footer, consent wording,
/// shared page, API, MCP) goes through here.
pub async fn resolve(
    pool: &PgPool,
    tenant_id: Uuid,
    doc_key: &str,
    item_override: Option<&str>,
    user_id: Option<Uuid>,
) -> ResolvedDoc {
    // 1. item override
    if let Some(o) = item_override {
        let t = o.trim();
        if !t.is_empty() {
            return ResolvedDoc {
                doc_key: doc_key.to_string(),
                title: title_for_key(doc_key).unwrap_or(doc_key).to_string(),
                body: t.to_string(),
                ack_line: None,
                source: "item_override".to_string(),
                version: 0,
            };
        }
    }
    // 2. user override (two-level)
    if let Some(uid) = user_id {
        if let Some(r) = fetch_row(pool, tenant_id, doc_key, Some(uid)).await {
            return r.with_source("user_override");
        }
    }
    // 3. account default
    if let Some(r) = fetch_row(pool, tenant_id, doc_key, None).await {
        return r.with_source("account_default");
    }
    // 4. pre-populated sample
    if let Some(s) = sample_for(doc_key) {
        return s.with_source("sample");
    }
    // 5. empty
    ResolvedDoc::empty(doc_key)
}

/// The email footer legal line — resolved at SEND time from the account's library (fleet standard
/// 2026-12-15). Short enough for a footer: the privacy policy's acknowledgement line (or a neutral
/// fallback) plus a link to the ONE shared privacy page. Empty when the account has no privacy text.
pub async fn email_legal_footer(pool: &PgPool, tenant_id: Uuid) -> String {
    let doc = resolve(pool, tenant_id, "privacy_policy", None, None).await;
    if doc.body.trim().is_empty() {
        return String::new();
    }
    let ack = doc
        .ack_line
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("View our Privacy Policy.")
        .to_string();
    let url = format!("https://funnelswift.net/legal/privacy?tenant={}", tenant_id);
    format!("{ack} {url}")
}

/// Build the point-of-use legal footer + pop-up for a public surface (kinetic card / funnel /
/// micro page). Every link opens a pop-up modal showing the RESOLVED text at runtime — never a
/// per-item page. Includes a cookie-consent banner when the account has cookie-consent text.
/// `item_overrides` is the surface's `legal_overrides` jsonb (`{doc_key: body}`); `user_id` is the
/// surface owner for the two-level rule. Returns "" when there is nothing to show (a fully empty
/// library), so a card with no legal text renders exactly as before.
pub async fn legal_footer(
    pool: &PgPool,
    tenant_id: Uuid,
    item_overrides: Option<&Value>,
    user_id: Option<Uuid>,
) -> String {
    // The anchors are joined with " · " once every shown document is known: pushing them straight
    // into one string glued "Privacy Policy" to "Terms of Service" ("Privacy PolicyTerms of
    // Service") as soon as the middle documents were switched off per page (2026-12-28).
    let mut link_parts: Vec<String> = Vec::new();
    let mut has_any = false;

    // The four link kinds (in the order the footer lists them).
    let kinds: [(&str, &str); 4] = [
        ("campaign_rules", "Campaign Rules"),
        ("privacy_policy", "Privacy Policy"),
        ("terms_of_service", "Terms of Service"),
        ("affiliate_disclosure", "Affiliate Disclosure"),
    ];
    let mut resolved: Vec<(String, String, String)> = Vec::new(); // (key, title, body)
    for (key, label) in kinds {
        // PER-PAGE HIDE (David, 2026-12-28: "the switch should not be account wide it should be
        // per page"). The card's `legal_overrides` maps a doc key either to replacement text
        // (the existing override) or to the boolean `false` — "do not show this document on this
        // page at all". Absent / true == the account default shows it.
        if item_hidden_by_json(item_overrides, key) {
            continue;
        }
        let ov = item_override_from_json(item_overrides, key);
        let doc = resolve(pool, tenant_id, key, ov.as_deref(), user_id).await;
        if !doc.body.trim().is_empty() {
            has_any = true;
            resolved.push((key.to_string(), doc.title, doc.body));
            link_parts.push(format!(
                "<a href=\"#\" data-fs-legal=\"{key}\" style=\"color:inherit;text-decoration:underline\">{label}</a>",
                key = key,
                label = label,
            ));
        }
    }

    // The cookie banner is NOT rendered here any more: it is a PER-CARD toggle (kanban
    // t_8ed82814), rendered separately by `cookie_banner()` when the card's
    // `cookie_banner_enabled` flag is on. Rendering it account-wide here leaked one visitor's
    // choice across every card and tenant (a single global localStorage key), which the per-card
    // model forbids.
    if !has_any {
        return String::new();
    }
    let links = link_parts.join(" · ");

    // The modal is populated by the script below from the resolved docs baked into the page.
    let mut modal_docs = String::new();
    for (key, title, body) in &resolved {
        modal_docs.push_str(&format!(
            "<script type=\"application/json\" data-fs-doc=\"{key}\">{json}</script>",
            key = key,
            json = serde_json::to_string(&json!({ "title": title, "body": body }))
                .unwrap_or_else(|_| "{}".to_string()),
        ));
    }

    let footer = if has_any {
        format!(
            "<div style=\"margin:18px auto 0;text-align:center;font-size:11px;color:#94a3b8;max-width:520px;padding:0 16px\">By using this page you agree to the {links}.</div>",
            links = links,
        )
    } else {
        String::new()
    };

    format!(
        r#"{modal_docs}
<div id="fs-legal-modal" style="display:none;position:fixed;inset:0;z-index:2147483100;background:rgba(15,23,42,.6);align-items:center;justify-content:center;padding:16px;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif">
<div style="background:#fff;color:#111827;max-width:520px;width:100%;max-height:80vh;border-radius:12px;padding:22px 20px;box-shadow:0 20px 60px rgba(0,0,0,.4);display:flex;flex-direction:column">
<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px"><div id="fs-legal-title" style="font-size:16px;font-weight:700">Legal</div><button id="fs-legal-close" aria-label="Close" style="border:0;background:transparent;font-size:22px;line-height:1;cursor:pointer;color:#94a3b8">&times;</button></div>
<div id="fs-legal-body" style="overflow:auto;font-size:13px;line-height:1.5;color:#334155;white-space:pre-wrap"></div>
</div>
</div>
{footer}
<script>
(function(){{
var docs={{}};var el=document.querySelectorAll('script[data-fs-doc]');
for(var i=0;i<el.length;i++){{try{{docs[el[i].getAttribute('data-fs-doc')]=JSON.parse(el[i].textContent);}}catch(e){{}}}}
var modal=document.getElementById('fs-legal-modal');if(modal){{
var title=document.getElementById('fs-legal-title'),body=document.getElementById('fs-legal-body');
function open(k){{var d=docs[k];if(!d)return;title.textContent=d.title||'Legal';body.textContent=d.body||'';modal.style.display='flex';}}
function close(){{modal.style.display='none';}}
var links=document.querySelectorAll('a[data-fs-legal]');
for(var j=0;j<links.length;j++){{links[j].addEventListener('click',function(e){{e.preventDefault();open(this.getAttribute('data-fs-legal'));}});}}
document.getElementById('fs-legal-close').addEventListener('click',close);
modal.addEventListener('click',function(e){{if(e.target===modal)close();}});
document.addEventListener('keydown',function(e){{if(e.key==='Escape')close();}});
}}
}})();
</script>"#,
        modal_docs = modal_docs,
        footer = footer,
    )
}

/// The PER-CARD cookie consent banner (kanban t_8ed82814). Rendered ONLY when the card's
/// `cookie_banner_enabled` toggle is on — the caller resolves the flag from the row and simply
/// does not call this for a disabled card. Fixed to the bottom, full-width, readable on a phone;
/// Accept + Decline; ADA-accessible (region role, labelled, keyboard-focusable buttons). The
/// visitor's choice is remembered per card in localStorage under a key that includes the card id,
/// so one card's choice never bleeds into another card or tenant.
///
/// The banner WORDING is resolved at runtime from the account's Legal Library `cookie_consent` doc
/// (item override -> user override -> account default -> sample), never copied into the card row.
/// The privacy link uses the card's own `cookie_banner_privacy_url` when the creator supplied one;
/// otherwise it reuses the account's shared privacy page — nothing is hard-coded or invented.
pub async fn cookie_banner(
    pool: &PgPool,
    tenant_id: Uuid,
    card_id: &str,
    item_overrides: Option<&Value>,
    user_id: Option<Uuid>,
    privacy_url: Option<&str>,
) -> String {
    let esc = crate::templates::html_escape;

    let ov = item_override_from_json(item_overrides, "cookie_consent");
    let cookie = resolve(pool, tenant_id, "cookie_consent", ov.as_deref(), user_id).await;
    // Reuse the pre-populated sample when an admin explicitly cleared the wording, so a blank
    // library never renders an empty (and thus misleading) banner — nothing new is invented.
    let cookie_text = cookie.body.trim().to_string();
    let cookie_text = if cookie_text.is_empty() {
        sample_for("cookie_consent")
            .map(|s| s.body)
            .unwrap_or_default()
    } else {
        cookie_text
    };

    // The privacy link: the creator's own URL when supplied (validated http(s) at write time,
    // escaped here so it can never inject markup), else the account's shared privacy page — the
    // same link `email_legal_footer` already reuses.
    let privacy_link = match privacy_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => format!(
            "<a href=\"{href}\" target=\"_blank\" rel=\"noopener\" style=\"color:#a5b4fc;text-decoration:underline\">Privacy Policy</a>",
            href = esc(u),
        ),
        None => format!(
            "<a href=\"https://funnelswift.net/legal/privacy?tenant={}\" target=\"_blank\" rel=\"noopener\" style=\"color:#a5b4fc;text-decoration:underline\">Privacy Policy</a>",
            tenant_id
        ),
    };

    // Scoped per card: the card id is globally unique, so the key is per-card AND per-tenant by
    // construction. The old account-wide `fs_cookie_consent` key is deliberately NOT reused.
    let storage_key = format!("fs_cookie_consent:{}", card_id);

    format!(
        r#"<div id="fs-cookie-banner" role="region" aria-label="Cookie consent" style="position:fixed;left:0;right:0;bottom:0;z-index:2147483000;background:#0f172a;color:#e2e8f0;padding:12px 16px;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;font-size:13px;line-height:1.5;display:none;box-shadow:0 -4px 24px rgba(0,0,0,.35)">
<div style="max-width:760px;margin:0 auto;display:flex;gap:12px;align-items:center;flex-wrap:wrap">
<div style="flex:1;min-width:200px">{text} {privacy}</div>
<div style="display:flex;gap:8px;align-items:center">
<button id="fs-cookie-accept" type="button" style="background:#4f46e5;color:#fff;border:0;border-radius:6px;padding:8px 14px;cursor:pointer;font-size:13px">Accept</button>
<button id="fs-cookie-decline" type="button" style="background:transparent;color:#cbd5e1;border:1px solid #475569;border-radius:6px;padding:8px 14px;cursor:pointer;font-size:13px">Decline</button>
</div>
</div>
</div>
<script>
(function(){{
var banner=document.getElementById('fs-cookie-banner');
if(banner&&!localStorage.getItem('{key}')){{
banner.style.display='block';
document.getElementById('fs-cookie-accept').addEventListener('click',function(){{localStorage.setItem('{key}','accepted');banner.style.display='none';}});
document.getElementById('fs-cookie-decline').addEventListener('click',function(){{localStorage.setItem('{key}','declined');banner.style.display='none';}});
}}
}})();
</script>"#,
        text = esc(&cookie_text),
        privacy = privacy_link,
        key = storage_key,
    )
}

/// Extract one item override from a surface's `legal_overrides` jsonb (`{doc_key: body}`). An
/// absent or blank value means "inherit".
/// Is this document switched OFF for this page? `legal_overrides` is `{doc_key: body}` for text
/// overrides; a doc key mapped to the boolean `false` hides the document on this surface only.
fn item_hidden_by_json(overrides: Option<&Value>, doc_key: &str) -> bool {
    overrides
        .and_then(|v| v.as_object())
        .and_then(|o| o.get(doc_key))
        .map(|v| matches!(v, Value::Bool(false)))
        .unwrap_or(false)
}

pub fn item_override_from_json(overrides: Option<&Value>, doc_key: &str) -> Option<String> {
    let obj = overrides?.as_object()?;
    let v = obj.get(doc_key)?;
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    }
}

// ── API handlers ────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct UpsertLegalDoc {
    pub doc_key: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub ack_line: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// "account" (admin/owner only, the default) or "user" (the caller's own override).
    #[serde(default = "default_scope")]
    pub scope: String,
}

fn default_scope() -> String {
    SCOPE_ACCOUNT.to_string()
}

/// The list core, shared by the HTTP door and the MCP door so both read the SAME shape.
pub(crate) async fn list_library_core(pool: &PgPool, auth: &AuthUser) -> AppResult<Value> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let user_id: Uuid = auth
        .user_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid user".into()))?;

    let mut documents = Vec::new();
    let mut user_overrides = serde_json::Map::new();
    for (key, title, slug) in DOC_KINDS {
        let default = resolve(pool, tenant_id, key, None, None).await;
        documents.push(json!({
            "doc_key": key,
            "title": title,
            "slug": slug,
            "body": default.body,
            "ack_line": default.ack_line,
            "source": default.source,
            "version": default.version,
        }));

        // The caller's own override (absent = inherit the account default).
        if let Some(r) = fetch_row(pool, tenant_id, key, Some(user_id)).await {
            user_overrides.insert(
                (*key).to_string(),
                json!({
                    "doc_key": key,
                    "title": r.title,
                    "body": r.body,
                    "ack_line": r.ack_line,
                    "version": r.version,
                }),
            );
        }
    }

    Ok(json!({
        "documents": documents,
        "user_overrides": user_overrides,
        "resolution_order": ["item_override", "user_override", "account_default", "sample", "empty"],
    }))
}

/// `GET /api/v1/legal-library` — the caller's whole library: the account defaults (with source,
/// so the editor shows "sample" vs "saved"), plus the caller's own overrides for the two-level rule.
pub async fn list_legal_library(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    list_library_core(&state.pool, &auth).await.map(Json)
}

/// The upsert core, shared by the HTTP door and the MCP door so both write the SAME row shape.
pub(crate) async fn upsert_doc_core(
    pool: &PgPool,
    auth: &AuthUser,
    payload: &UpsertLegalDoc,
) -> AppResult<Value> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let user_id: Uuid = auth
        .user_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid user".into()))?;

    if title_for_key(&payload.doc_key).is_none() {
        return Err(AppError::BadRequest(format!(
            "unknown doc_key '{}'",
            payload.doc_key
        )));
    }
    let body = payload.body.trim().to_string();
    let title = payload.title.clone().unwrap_or_else(|| {
        title_for_key(&payload.doc_key)
            .unwrap_or(&payload.doc_key)
            .to_string()
    });
    let ack_line = payload.ack_line.clone().filter(|a| !a.trim().is_empty());

    let scope_user = match payload.scope.as_str() {
        SCOPE_USER => true,
        SCOPE_ACCOUNT => {
            // The account default is owner/admin-only: a regular team member cannot rewrite the
            // whole account's legal text. Same gate as the other account-level write doors
            // (`api_keys.rs`): platform admin, or the workspace's owner / company admin.
            let is_owner_or_admin =
                auth.is_admin || matches!(auth.role.as_str(), "admin" | "company_admin" | "owner");
            if !is_owner_or_admin {
                return Err(AppError::Forbidden(
                    "only the account owner or an admin can edit the account default".into(),
                ));
            }
            false
        }
        other => {
            return Err(AppError::BadRequest(format!(
                "scope must be '{}' or '{}', got '{}'",
                SCOPE_ACCOUNT, SCOPE_USER, other
            )))
        }
    };

    // Store ONCE. A blank body + blank ack_line still writes a row (an explicit "clear this doc"),
    // because an empty override must be able to fall back to nothing rather than resurrect a sample.
    // Each scope has its own partial unique index, so the conflict target names that index's
    // predicate. Two fully-static statements (never assembled from a variable — gate rule 5d) so a
    // user-scope write conflicts on (tenant_id, doc_key, user_id) WHERE user_id IS NOT NULL and the
    // account default on (tenant_id, doc_key) WHERE user_id IS NULL.
    let row = if scope_user {
        sqlx::query_as::<_, (Uuid, i32, String)>(
            r#"INSERT INTO legal_documents
                   (id, tenant_id, user_id, doc_key, title, body, ack_line, version, updated_by, created_at, updated_at)
               VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, 1, $7, now(), now())
               ON CONFLICT (tenant_id, doc_key, user_id) WHERE user_id IS NOT NULL
               DO UPDATE SET title = EXCLUDED.title, body = EXCLUDED.body, ack_line = EXCLUDED.ack_line,
                             version = legal_documents.version + 1, updated_by = EXCLUDED.updated_by, updated_at = now()
               RETURNING id, version, body"#,
        )
        .bind(tenant_id)
        .bind(Some(user_id))
        .bind(&payload.doc_key)
        .bind(&title)
        .bind(&body)
        .bind(&ack_line)
        .bind(user_id)
        .fetch_one(pool)
        .await
    } else {
        sqlx::query_as::<_, (Uuid, i32, String)>(
            r#"INSERT INTO legal_documents
                   (id, tenant_id, user_id, doc_key, title, body, ack_line, version, updated_by, created_at, updated_at)
               VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, 1, $7, now(), now())
               ON CONFLICT (tenant_id, doc_key) WHERE user_id IS NULL
               DO UPDATE SET title = EXCLUDED.title, body = EXCLUDED.body, ack_line = EXCLUDED.ack_line,
                             version = legal_documents.version + 1, updated_by = EXCLUDED.updated_by, updated_at = now()
               RETURNING id, version, body"#,
        )
        .bind(tenant_id)
        .bind(None::<Uuid>)
        .bind(&payload.doc_key)
        .bind(&title)
        .bind(&body)
        .bind(&ack_line)
        .bind(user_id)
        .fetch_one(pool)
        .await
    };
    let (id, version, stored_body) = row.map_err(|e| {
        tracing::warn!(error = %e, doc_key = %payload.doc_key, scope = %payload.scope, "legal library upsert failed");
        AppError::Internal(e.to_string())
    })?;

    Ok(json!({
        "status": "saved",
        "doc_key": payload.doc_key,
        "scope": payload.scope,
        "id": id,
        "version": version,
        "body": stored_body,
    }))
}

/// `PUT /api/v1/legal-library` — store one doc ONCE. `scope=account` writes the account default
/// (owner/admin only); `scope=user` writes the caller's own override. Editing the default updates
/// every surface still pointing at it, because surfaces store a reference, never a copy.
pub async fn upsert_legal_document(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<UpsertLegalDoc>,
) -> AppResult<Json<Value>> {
    upsert_doc_core(&state.pool, &auth, &payload)
        .await
        .map(Json)
}

/// `GET /legal/:slug` — the ONE shared legal page per doc kind, tenant-aware. Admin and portfolio
/// accounts link here (the fleet standard: a plain link to one shared page per kind, never a page
/// per item). Public and indexable.
#[derive(Deserialize)]
pub struct SharedPageQuery {
    pub tenant: Option<String>,
}

pub async fn shared_legal_page(
    axum::extract::Path(slug): axum::extract::Path<String>,
    Query(q): Query<SharedPageQuery>,
    State(state): State<AppState>,
) -> Response {
    let Some(doc_key) = key_for_slug(&slug) else {
        return (
            StatusCode::NOT_FOUND,
            Html("<h1>404</h1><p>No such legal document.</p>".to_string()),
        )
            .into_response();
    };

    // Resolve the tenant: `?tenant=<slug-or-uuid>` is the explicit pointer; the card/email consumers
    // always know their tenant and pass it. Without one, there is no account to read.
    let Some(tenant_raw) = q.tenant.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Html(
                "<h1>Legal document</h1><p>A workspace is required to view this document.</p>"
                    .to_string(),
            ),
        )
            .into_response();
    };

    let tenant_id: Option<Uuid> = if let Ok(u) = Uuid::parse_str(tenant_raw) {
        Some(u)
    } else {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM tenants WHERE slug = $1")
            .bind(tenant_raw)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten()
    };

    let Some(tenant_id) = tenant_id else {
        return (
            StatusCode::NOT_FOUND,
            Html("<h1>404</h1><p>Workspace not found.</p>".to_string()),
        )
            .into_response();
    };

    let doc = resolve(&state.pool, tenant_id, doc_key, None, None).await;
    let title = doc.title.clone();
    let body = crate::templates::html_escape(&doc.body);

    Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta name="robots" content="index, follow">
<title>{title}</title>
<style>
body{{font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;max-width:680px;margin:0 auto;padding:40px 20px;color:#1f2937;line-height:1.65}}
h1{{font-size:24px;margin-bottom:16px}}
p{{font-size:15px;white-space:pre-wrap}}
.meta{{font-size:12px;color:#94a3b8;margin-top:32px}}
</style>
</head>
<body>
<h1>{title}</h1>
<p>{body}</p>
<p class="meta">Served from this workspace's legal library.</p>
</body>
</html>"#,
        title = title,
        body = body,
    ))
    .into_response()
}
