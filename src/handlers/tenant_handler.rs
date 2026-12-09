use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::plan_handler::set_active_plan;
use crate::security::display_name::slugify;
use crate::state::AppState;
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHasher};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use rand::rngs::OsRng;
use serde_json::json;
use uuid::Uuid;

// The tenant-slug shape lives in ONE place (`security::display_name::slugify`): lowercased, spaces
// to dashes, then only `[a-z0-9_-]`. `tenants.slug` is NOT NULL + UNIQUE. This module used to carry
// its own private copy while two signup writers hand-rolled the same transform WITHOUT the character
// filter, which is how an apostrophe reached a live slug (measured 2026-10-17).

/// `tenants.status` (migration 053, NOT NULL DEFAULT 'active') — the tenant/workspace lifecycle
/// flag the admin screen's Status column reads and its edit modal writes. The screen offers exactly
/// two values (`www/dashboard.js` ETN: Active / Inactive), so anything else is rejected here as a
/// 400 instead of reaching Postgres and coming back as a 23514 from `tenants_status_check`.
fn parse_status(raw: &str) -> AppResult<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "active" => Ok("active"),
        "inactive" => Ok("inactive"),
        other => Err(AppError::BadRequest(format!(
            "Invalid status '{other}': expected 'active' or 'inactive'"
        ))),
    }
}

/// The role that owns the lifecycle flag: `auth::middleware::AuthUser::is_admin` is exactly
/// `role == "admin"`, and the Tenants screen that writes `status` is admin-gated.
pub const PLATFORM_ADMIN_ROLE: &str = "admin";

/// The ONE user-visible sentence for "the session's workspace row is gone". Byte-identical to the
/// refusal `crate::auth::global_auth` answers a non-admin session with, so a client (and the SPA)
/// matches on one string wherever it reads one.
pub const WORKSPACE_GONE: &str = "Workspace no longer exists";

/// Refuse a WRITE whose row would reference a workspace that no longer exists, BEFORE the INSERT.
///
/// The PLATFORM ADMIN role is deliberately EXEMPT from `global_auth`'s workspace-existence gate (so a
/// mis-ticked workspace can always be switched back — that gate's own comment). An admin session can
/// therefore reach a handler whose INSERT carries a `tenant_id` that no longer resolves, and Postgres
/// answers the foreign-key violation as `500 {"error":"Database error"}` while nothing is written —
/// measured live 2026-10-15 on `payment_providers` and on `funnels`, both FK'd to `tenants(id)`; the
/// same request on a `user` token answered `403 {"error":"Workspace no longer exists"}`.
///
/// Every writer whose row carries the session's workspace id calls this first, so the caller learns
/// the write was refused (and why) instead of reading a server error over a silent no-op. It is also
/// where an UNPARSEABLE `tenant_id` claim stops: `unwrap_or_default()` used to turn it into the nil
/// UUID and let the write reach Postgres.
pub async fn require_existing_workspace(
    pool: &sqlx::PgPool,
    claimed_tenant_id: &str,
) -> AppResult<Uuid> {
    let tenant_id = Uuid::parse_str(claimed_tenant_id.trim())
        .map_err(|_| AppError::Forbidden(WORKSPACE_GONE.to_string()))?;
    if tenant_status_for(pool, tenant_id).await?.is_none() {
        return Err(AppError::Forbidden(WORKSPACE_GONE.to_string()));
    }
    Ok(tenant_id)
}

/// The ONE enforcement reader of `tenants.status` (t_af890bbf). Every gate in the app reads the
/// flag through this function so the "what does inactive mean" answer has a single home.
///
/// `Ok(Some("active"))` = live workspace, `Ok(Some("inactive"))` = retired, `Ok(None)` = the
/// tenant row itself is gone (a deleted workspace whose 30-day JWT is still in the wild, since
/// JWTs are stateless). Callers treat anything that is not `active` as "not live" — fail closed.
pub async fn tenant_status_for(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT status FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .fetch_optional(pool)
        .await
}

/// May this identity still USE its workspace? This is the decision of t_af890bbf, applied by the
/// access surfaces only:
///
/// * ENFORCED — `auth::handlers::login`, `forgot_password`, `reset_password`, and the central
///   `auth::global_auth::require_auth` gate (which is what ends an existing 30-day session), plus
///   `admin_handler::impersonate` refusing an inactive *target*.
/// * NOT ENFORCED, on purpose — public card serving/tracking/lead capture. Kinetic cards are
///   physical artifacts with QR codes already in customers' hands and are addressed by third
///   parties, so a mis-ticked dropdown would silently break a live campaign that nobody can log in
///   to notice. Documented in docs/ADMIN_GUIDE.md ("Workspace Status").
///
/// `role == PLATFORM_ADMIN_ROLE` is exempt on purpose: the console that writes `status` is itself
/// a tenant, so enforcing the flag on the operator would make a mis-ticked workspace — including
/// the operator's own — impossible to switch back from the console. Tenant-level admins
/// (`company_admin`) are NOT exempt; they are the customer.
pub async fn workspace_access_allowed(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    role: &str,
) -> Result<bool, sqlx::Error> {
    if role == PLATFORM_ADMIN_ROLE {
        return Ok(true);
    }
    Ok(tenant_status_for(pool, tenant_id).await?.as_deref() == Some("active"))
}

pub async fn list_tenants(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    // HARNESS TRAFFIC IS NOT A CUSTOMER (measured live 2026-10-21, same class as ADASwift
    // 8cf989d, missedcallrespondr 2a38b95, WorkflowSwift 61bca4d and IncentiveSwift 216ec71f).
    // `tenants.probe_harness` is stamped at signup from the `X-Swift-Harness` header; a harness
    // retires its identity but not the workspace, so the operator's list could carry a workspace
    // nobody can sign into. The tag is authoritative and NULL for every real workspace, so hiding
    // tagged rows cannot hide a customer; `?include_probe=1` keeps them observable for support.
    let include_probe = params
        .get("include_probe")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    // PORTFOLIO COMPANIES ARE NOT CUSTOMERS (David, 2026-11-20; kanban t_4a9454c1). The owner's own
    // businesses live on their own Portfolio screen and are held OUT of this customer list by
    // default; `?include_portfolio=1` asks for the whole platform in one table, and every such row
    // still says which it is. Judged on DATA (`portfolio_companies.account_tenant_id`), never on a
    // name, so a customer who happens to be called "giraudy" is never hidden.
    let include_portfolio = params
        .get("include_portfolio")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    // NOTE: tenants never had status/is_visible/plan_id columns, so the old query referenced
    // columns that do not exist and then swallowed the resulting error with
    // `.unwrap_or_default()` — every caller silently received `[]` (126 rows in the DB, empty
    // list in the UI). `email` exists since migration 052 and `status` since 053 (both written by
    // the served admin screen), and the plan comes from the newest active subscription row.
    // `owner_email` (added 2026-10-15) is the WORKSPACE'S OWNER as the list has to show it: the
    // `tenants.email` column above is NULL for every workspace a signup created (measured live:
    // 11 of 13 rows), so the operator's Tenants list could not tell one "My Workspace" from
    // another — the identity lives in `users`, not in `tenants`. It is read here, per row, and
    // falls back to NULL only when the workspace has no user row at all.
    let rows = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            Option<String>,
            chrono::NaiveDateTime,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            i64,
            Option<String>,
            String,
            Option<chrono::DateTime<chrono::Utc>>,
            // Owner identity + the "we minted a password nobody ever received" latch (2026-11-05).
            // Same owner ordering as `owner_email` above, so the badge, the address and the resend
            // action always describe ONE person.
            Option<Uuid>,
            bool,
            // Is this row one of the owner's own businesses, and which one? (kanban t_4a9454c1)
            bool,
            Option<String>,
        ),
    >(
        r#"SELECT t.id, t.name, t.slug, t.created_at, p.name AS plan_name, p.slug AS plan_slug, t.email, t.status,
                  (SELECT COUNT(*) FROM users u WHERE u.tenant_id = t.id) AS user_count,
                  (SELECT u.email FROM users u WHERE u.tenant_id = t.id
                   ORDER BY CASE WHEN u.role IN ('admin','company_admin') THEN 0 ELSE 1 END,
                            u.created_at ASC
                   LIMIT 1) AS owner_email,
                  COALESCE(t.probe_harness, '') AS probe_harness,
                  (SELECT MAX(u.last_login_at) FROM users u WHERE u.tenant_id = t.id) AS last_sign_in,
                  (SELECT u.id FROM users u WHERE u.tenant_id = t.id
                   ORDER BY CASE WHEN u.role IN ('admin','company_admin') THEN 0 ELSE 1 END,
                            u.created_at ASC
                   LIMIT 1) AS owner_user_id,
                  COALESCE((SELECT u.password_undelivered FROM users u WHERE u.tenant_id = t.id
                   ORDER BY CASE WHEN u.role IN ('admin','company_admin') THEN 0 ELSE 1 END,
                            u.created_at ASC
                   LIMIT 1), false) AS owner_credentials_undelivered,
                  EXISTS (SELECT 1 FROM portfolio_companies pc
                           WHERE pc.account_tenant_id = t.id) AS is_portfolio,
                  (SELECT pc.name FROM portfolio_companies pc
                    WHERE pc.account_tenant_id = t.id
                    ORDER BY lower(pc.name) LIMIT 1) AS portfolio_company
           FROM tenants t
           LEFT JOIN LATERAL (
               SELECT plan_id FROM tenant_plan_subscriptions s
               WHERE s.tenant_id = t.id AND s.status = 'active'
               ORDER BY s.start_date DESC NULLS LAST LIMIT 1
           ) sub ON TRUE
           LEFT JOIN plans p ON p.id = sub.plan_id
           WHERE $1::bool
              OR COALESCE(t.probe_harness, '') = ''
              OR t.probe_harness ~* '^CNRY'
           ORDER BY t.created_at DESC"#,
    )
    .bind(include_probe)
    .fetch_all(&state.pool)
    .await?;
    // Every workspace is HELD to a real tier, but only some HOLD one. `plan_name` below comes from
    // the newest active subscription row, so a workspace that never chose a plan answered NULL here
    // — measured live 2026-10-31 on this install: 7 of 13 rows carried no level at all, while every
    // gate compared those same workspaces against the install's price-0 tier
    // (`features::effective_plan`, fail-closed to `Capture Free`). That is the panel-vs-gate
    // divergence `features.rs` exists to prevent, and `GET /api/v1/auth/me` already publishes the
    // fix (`plan_effective_name` + `plan_is_default`); the operator's list — the surface the operator
    // actually reads — published neither, and not even `plan_assigned`, so a plan-less workspace was
    // indistinguishable from one whose plan row had simply gone missing.
    //
    // Each row therefore names the tier the GATES enforce, tagged with whether the workspace CHOSE
    // it: `plan_assigned=false` + `plan_effective_name="Capture Free"` + `plan_is_default=true`
    // reads as "no plan chosen yet — running on Capture Free", never as a bought tier. Same two
    // fields, same meaning, same resolver (`features::effective_plan_label`) as `/me`, so the two
    // surfaces cannot drift apart again.
    let mut tenants: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
    for r in rows {
        // A HARNESS THAT NEVER SENT THE HEADER IS STILL NOT A CUSTOMER (measured live 2026-10-31).
        // `tenants.probe_harness` is stamped ONLY from the `X-Swift-Harness` request header, and
        // the fleet's own walkers do not send it — so this install's Tenants list carried
        // "Tenancy Canary A/B" as if a customer owned them (13 rows, 3 of them machinery). The
        // OWNER ADDRESS is the second signal the signup door always has: an address on a
        // reserved/harness domain can never receive mail (it is suppressed at source) and cannot
        // be a real customer. Such a row is held back from the default list exactly like a tagged
        // harness row, and published as `reserved_owner` so `?include_probe=1` can badge it.
        let reserved_owner =
            r.9.as_deref()
                .map(crate::coreswift::is_reserved_test_email)
                .unwrap_or(false);
        if reserved_owner && !include_probe {
            continue;
        }
        // THE CUSTOMER LIST HOLDS CUSTOMERS (kanban t_4a9454c1). A portfolio company's account is
        // held back next to the probe filter, so each account appears on exactly one screen — the
        // Portfolio list by default, or this one when the operator ticks "Include portfolio
        // companies". Nothing is deleted; the row is still reachable and still badged when shown.
        let is_portfolio = r.14;
        if is_portfolio && !include_portfolio {
            continue;
        }
        let plan_assigned = r.4.is_some();
        let (plan_effective_name, plan_is_default) = if plan_assigned {
            (None, false)
        } else {
            match crate::features::effective_plan_label(&state, r.0).await {
                Ok(Some((name, defaulted))) => (Some(name), defaulted),
                // No price-0 plan on this install: nothing to name, so name nothing.
                _ => (None, false),
            }
        };
        tenants.push(json!({
            "id": r.0, "name": r.1, "slug": r.2, "created_at": r.3,
            "plan_name": r.4, "plan_slug": r.5, "plan": r.4, "status": r.7,
            "email": r.6, "user_count": r.8, "owner_email": r.9,
            // false => this workspace holds NO active subscription; the level it is actually held
            // to is `plan_effective_name` (see the block above).
            "plan_assigned": plan_assigned,
            "plan_effective_name": plan_effective_name,
            "plan_is_default": plan_is_default,
            // The AUTHORITATIVE harness attribution, written at signup by the door that minted
            // the workspace (kanban t_fc88ec2a). Published so the operator's Tenants list can
            // badge a harness row instead of GUESSING from the owner address: a harness that
            // used an ordinary-looking address read as a customer. COALESCEd to '' above so a
            // row minted before the column existed is empty, never null.
            "probe_harness": r.10,
            // true => the owner's address is on a reserved/harness domain, so this workspace is
            // machinery rather than a customer. Only reachable with `?include_probe=1`.
            "reserved_owner": reserved_owner,
            // When anyone in this workspace last signed in (kanban 2026-10-27): the newest
            // `users.last_login_at` across its people. The operator's list had no way to tell a
            // workspace whose credentials mail went out and whose owner never came back from one
            // that is in daily use. NULL means "nothing recorded" and is published as null — the
            // screen says so in words rather than inventing a date, exactly like ADASwift's
            // last-sign-in column (`65700fb`).
            "last_sign_in": r.11,
            // The owner's user id, for the one action that recovers a customer who never received
            // the password we minted (2026-11-05). The People panel already had a per-user
            // "Resend login" button, but the Tenants list — the screen the operator actually
            // watches — could not say WHOSE mail failed, so the only route to that fact was the
            // Email Log, one address at a time, or the customer complaining. Published here so the
            // owner cell can badge it and offer the resend in place.
            "owner_user_id": r.12,
            // true => `users.password_undelivered` is set for that owner: the signup door minted a
            // first password and the credentials mail never went out (provider refusal, or a
            // reserved address withheld at source). Nobody has ever read it, so the account cannot
            // be signed into without help.
            "owner_credentials_undelivered": r.13,
            // true => this account belongs to one of the owner's own companies (kanban
            // t_4a9454c1). Only reachable with `?include_portfolio=1`; the console badges it so a
            // portfolio account can never be mistaken for a customer.
            "is_portfolio": is_portfolio,
            "portfolio_company": r.15,
        }));
    }
    Ok(Json(json!(tenants)))
}

pub async fn get_tenant(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    // The served admin screen's Edit modal opens with `api("/api/v1/tenants/"+id)` and prefills
    // name/email/slug/status from the response (`www/dashboard.js` ETN -> RTN). This route used to
    // answer `{"id": id}` and nothing else, so every field came back undefined: the modal showed an
    // empty form and always re-selected "Active". Without a real read here the Status column could
    // not round-trip even once the column existed — an "inactive" row edited through the screen was
    // silently switched back to active on save.
    let row = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            String,
            Option<String>,
            chrono::NaiveDateTime,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        r#"SELECT t.id, t.name, t.slug, t.email, t.created_at, p.name AS plan_name, p.slug AS plan_slug, t.status
           FROM tenants t
           LEFT JOIN LATERAL (
               SELECT plan_id FROM tenant_plan_subscriptions s
               WHERE s.tenant_id = t.id AND s.status = 'active'
               ORDER BY s.start_date DESC NULLS LAST LIMIT 1
           ) sub ON TRUE
           LEFT JOIN plans p ON p.id = sub.plan_id
           WHERE t.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Tenant not found".into()))?;
    Ok(Json(json!({
        "id": row.0, "name": row.1, "slug": row.2, "email": row.3, "created_at": row.4,
        "plan_name": row.5, "plan_slug": row.6, "plan": row.5,
        "status": row.7
    })))
}

/// `tenants.name`, `tenants.email` and `tenants.slug` are all `varchar(255)`, and the create path
/// DERIVES the slug from the name when the caller sends none — neither was checked, so a long
/// workspace name answered the raw `500 {"error":"Database error"}` from the INSERT (measured live
/// 2026-10-17: `POST /api/v1/tenants {"name":"<300 chars>"}`). Refuse with the field named.
fn check_tenant_text(value: Option<&str>, field: &str) -> crate::error::AppResult<()> {
    match value {
        Some(v) => crate::security::display_name::check_len(v, 255, field)
            .map_err(crate::error::AppError::UnprocessableEntity),
        None => Ok(()),
    }
}

/// `PATCH /api/v1/workspace` — rename the caller's OWN workspace.
///
/// MEASURED 2026-11-10: `tenants.name` had exactly one writer, the platform operator's
/// `PUT /api/v1/tenants/:id` (gated on `auth.is_admin`). Signup DERIVES the name from the person
/// ("Dana's Workspace"), so a customer whose business name was typed wrong — or who simply wants
/// their brand on the workspace — had no door at all, and the console never even showed them the
/// name they were stuck with.
///
/// Owner-only. Ownership cannot be a role list: this app's signup writes `role = "user"` for the
/// person who creates the workspace, so the check is [`crate::handlers::team_handler::is_workspace_owner`]
/// — the creator, an appointed `company_admin`, or the platform operator — the same rule the
/// teammate doors apply. A teammate keeps a read-only view. The platform operator renames through
/// the admin route, and this door refuses while impersonating so an impersonation session cannot
/// quietly rename a customer's workspace.
///
/// The SLUG is deliberately untouched: it is the workspace's public funnel address, so a rename
/// must never break a link that is already in circulation.
pub async fn rename_own_workspace(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if auth.impersonating.is_some() {
        return Err(AppError::Forbidden(
            "A workspace cannot be renamed from an impersonation session — the operator renames it \
             from the Tenants screen."
                .into(),
        ));
    }
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Unauthorized("This session carries no workspace.".into()))?;
    if !crate::handlers::team_handler::is_workspace_owner(&state, &auth, tenant_id).await? {
        return Err(AppError::Forbidden(
            "Only the workspace owner or a company admin can rename this workspace.".into(),
        ));
    }
    // Trim first: a name of spaces is a blank name, not a one-character name. Newlines and other
    // control characters would break every surface that prints the name (the operator's tenant
    // list, the credentials mail), so they are refused rather than stored.
    let raw = req
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw.chars().count() < 2 {
        return Err(AppError::UnprocessableEntity(
            "Give the workspace a name of at least 2 characters.".into(),
        ));
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err(AppError::UnprocessableEntity(
            "A workspace name cannot contain line breaks or control characters.".into(),
        ));
    }
    check_tenant_text(Some(raw), "name")?;

    let name: Option<String> = sqlx::query_scalar(
        "UPDATE tenants SET name = $1, updated_at = NOW() WHERE id = $2 RETURNING name",
    )
    .bind(raw)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;

    match name {
        Some(name) => Ok(Json(json!({ "status": "ok", "name": name }))),
        None => Err(AppError::NotFound("Workspace not found".into())),
    }
}

pub async fn create_tenant(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    let id = Uuid::new_v4();
    let name = req["name"].as_str().unwrap_or("New Tenant");
    check_tenant_text(Some(name), "name")?;
    // The served admin screen (www/dashboard.js `STN`, www-app, www-admin) posts
    // {name, email, slug, status}. `email` is a real nullable column since migration 052
    // (the statement used to name a column that never existed -> ERROR 42703, so no tenant
    // could be created from that screen at all).
    let email = req.get("email").and_then(|v| v.as_str());
    check_tenant_text(email, "email")?;
    // The same screen posts {name, email, slug, status} (`www/dashboard.js` STN). `status` is a
    // real column since migration 053; absent means the column default, i.e. the "active" the list
    // used to hard-code.
    let status = match req.get("status").and_then(|v| v.as_str()) {
        Some(raw) => parse_status(raw)?,
        None => "active",
    };
    // `slug` is NOT NULL + UNIQUE and the old statement omitted it entirely — a second 500
    // sitting behind the 42703. Callers may send one; otherwise derive it from the name,
    // like every other tenant-provisioning site in the app.
    let slug = match req
        .get("slug")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => s.to_string(),
        None => slugify(name),
    };
    let slug = if slug.is_empty() {
        format!("tenant-{}", &id.simple().to_string()[..8])
    } else {
        slug
    };
    check_tenant_text(Some(&slug), "slug")?;
    let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tenants WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&state.pool)
        .await?;
    if taken > 0 {
        return Err(AppError::Conflict(format!(
            "A tenant with slug '{slug}' already exists"
        )));
    }
    // ATTRIBUTION AT CREATE (measured live 2026-11-06): this route is the one the operator screen and
    // the fleet's harnesses POST to, and it wrote NO `probe_harness` — so a workspace created here for
    // `probe-canary-a@swiftsoftware.dev` sat in `GET /api/v1/tenants` exactly like a customer's, because
    // the list's filter only hides rows whose tag is set. Signup has tagged these addresses since
    // t_fc88ec2a; the create route had no equivalent, which is how the operator saw two "Tenancy Canary"
    // workspaces in the customer list. Same `auto-<domain>` marker the signup arm writes, so one filter
    // covers both doors.
    let probe_harness = email
        .and_then(crate::security::probe_addr::attribution_domain)
        .map(|domain| format!("auto-{domain}"));
    // ── THE OWNER ACCOUNT (measured 2026-11-14) ────────────────────────────────────────────────
    // This route stored `email` on the tenant and minted NOTHING else, so the workspace it produced
    // had no account behind it: "Xride Drivers" (xridedrivers@yahoo.com, created 2026-11-12) sits
    // live with a workspace, a backfilled API key and NO `users` row — the person named on it can
    // never sign in, and no credentials were ever mailed. Creating a workspace IS creating its
    // owner, exactly as every signup door does it: ONE transaction writes the workspace, its owner,
    // the default lead stages and the API key; the generated password is emailed only AFTER the
    // commit (the two admin credential doors already answer `credentials_emailed` / `withheld` /
    // `handover_password` this way, and a reserved test address is recorded as withheld, never sent).
    let owner_email: Option<String> = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    if let Some(owner) = owner_email.as_deref() {
        // The shape `users`' own CHECK enforces, refused here as a 422 that names the field instead
        // of letting Postgres answer 23514 as a 500 after the workspace was already written.
        let parts: Vec<&str> = owner.split('@').collect();
        let shaped = parts.len() == 2
            && !parts[0].is_empty()
            && parts[1].contains('.')
            && !parts[1].starts_with('.')
            && !owner.chars().any(char::is_whitespace);
        if !shaped {
            return Err(AppError::UnprocessableEntity(
                "email: that value is not a valid email address.".into(),
            ));
        }
        // `users_email_key` is platform-wide, so an address that already has an account cannot own a
        // second workspace. Refused BEFORE anything is written, so this route can never build
        // another ownerless tenant on the way to a collision.
        let already: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE lower(email) = $1")
            .bind(owner)
            .fetch_one(&state.pool)
            .await?;
        if already > 0 {
            // One email = one account (David, 2026-12-06), whether the second identity would be
            // an owner login or a teammate: refused with the shared sentence, which says how to
            // get in. The workspace being created is not written (this runs before BEGIN).
            return Err(crate::security::account_identity::taken());
        }
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO tenants (id, name, slug, email, status, probe_harness) VALUES ($1, $2, $3, $4, $5, $6)",
    )
        .bind(id)
        .bind(name)
        .bind(&slug)
        .bind(email)
        .bind(status)
        .bind(&probe_harness)
        .execute(&mut *tx)
        .await?;

    // The owner row, its default lead stages and its API key — the same unit every signup door
    // writes, so the workspace is usable the moment the operator creates it.
    let mut owner_login: Option<(Uuid, String)> = None;
    if let Some(owner) = owner_email.as_deref() {
        let password = crate::handlers::public_signup_handler::generate_initial_password();
        let salt = SaltString::generate(&mut OsRng);
        let password_hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
            .to_string();
        let user_id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, 'user', true, NOW(), NOW())",
        )
        .bind(user_id)
        .bind(id)
        .bind(owner)
        .bind(&password_hash)
        .bind(name)
        .execute(&mut *tx)
        .await;
        if let Err(e) = inserted {
            tx.rollback().await.ok();
            if crate::security::account_identity::is_duplicate_email(&e) {
                return Err(crate::security::account_identity::taken());
            }
            return Err(AppError::Database(e));
        }
        // A board that opens with no lead stages reads as broken, not unconfigured: the signup doors
        // seat these seven on every new workspace.
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1, $2, 'lead_stages', $3)",
        )
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(json!([
            "New",
            "Contacted",
            "Qualified",
            "Proposal",
            "Negotiation",
            "Closed Won",
            "Closed Lost"
        ]))
        .execute(&mut *tx)
        .await?;
        crate::handlers::api_keys::mint_on(
            &mut tx,
            id,
            Some(user_id),
            &crate::handlers::api_keys::auto_provisioned_key_name(name),
        )
        .await?;
        owner_login = Some((user_id, password));
    }
    tx.commit().await?;

    // A workspace the operator just created connects itself to CoreSwift when its address owns the
    // matching company (kanban t_b7ec3e0d) — no key to paste, no switch to flip. Best effort.
    crate::coreswift::spawn_auto_connect(state.pool.clone(), id, state.internal_sync_key.clone());

    // Seat the free tier of the main product, exactly as a homepage signup is seated — otherwise the
    // panel reads "no plan" for a workspace the operator just created.
    let plan = crate::plan_resolver::assign_free_plan(
        &state.pool,
        id,
        crate::plan_resolver::ProductSide::Capture,
        "POST /api/v1/tenants",
    )
    .await
    .ok();

    // Mail is a PUBLISHED outcome, never part of the account transaction: a failed send leaves a
    // real account with a password to hand over, not a rolled-back workspace.
    let (owner_user_id, credentials_emailed, withheld, handover_password) = match owner_login {
        Some((user_id, password)) => {
            let owner = owner_email.clone().unwrap_or_default();
            let withheld = crate::security::probe_addr::harness_domain(&owner).is_some();
            let mut emailed = false;
            if withheld {
                crate::email::record_withheld(
                    &state.pool,
                    "workspace owner credentials email",
                    &owner,
                    "reserved test address",
                )
                .await;
            } else {
                match crate::email::send_credentials_email(&state.pool, id, &owner, name, &password)
                    .await
                {
                    Ok(()) => {
                        emailed = true;
                        tracing::info!(
                            email = %owner,
                            tenant = %id,
                            "tenant create: login credentials emailed to the workspace owner"
                        );
                    }
                    Err(e) => tracing::error!(
                        email = %owner,
                        error = %e,
                        "tenant create: workspace + owner created but the CREDENTIAL EMAIL FAILED — \
                         the owner has no password. Use Resend credentials on their account."
                    ),
                }
            }
            let handover = if emailed {
                serde_json::Value::Null
            } else {
                json!(password)
            };
            (json!(user_id.to_string()), emailed, withheld, handover)
        }
        None => (
            serde_json::Value::Null,
            false,
            false,
            serde_json::Value::Null,
        ),
    };

    let message = if owner_user_id.is_null() {
        "Workspace created with NO owner account — no email was given, so nobody can sign in to it yet."
    } else if credentials_emailed {
        "Workspace created — the owner's login details are on their way by email."
    } else if withheld {
        "Workspace created — that address is a reserved test address, so no mail was sent; the handover password is in this response."
    } else {
        "Workspace created and the owner's account exists, but the login email FAILED — use Resend credentials on their account."
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "name": name,
            "slug": slug,
            "email": email,
            "status": status,
            "message": message,
            "owner_user_id": owner_user_id,
            "credentials_emailed": credentials_emailed,
            "withheld": withheld,
            "handover_password": handover_password,
            "plan": plan.as_ref().map(|p| p.to_json()),
        })),
    ))
}

pub async fn update_tenant(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    let name = req
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    let email = req.get("email").and_then(|v| v.as_str());
    // The same three columns on the edit path: a value the column cannot hold is refused with
    // the field named rather than becoming a 500 from the UPDATE.
    check_tenant_text(name, "name")?;
    check_tenant_text(email, "email")?;
    // Absent status leaves the column alone (COALESCE below); a present one is validated first so a
    // bad value is a 400 and never a 23514 from `tenants_status_check`.
    let status = match req.get("status").and_then(|v| v.as_str()) {
        Some(raw) => Some(parse_status(raw)?),
        None => None,
    };
    let slug = req
        .get("slug")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    check_tenant_text(slug, "slug")?;
    // slug is UNIQUE: check before writing, so a duplicate is a 409 and not a 500.
    if let Some(s) = slug {
        let taken: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM tenants WHERE slug = $1 AND id <> $2")
                .bind(s)
                .bind(id)
                .fetch_one(&state.pool)
                .await?;
        if taken > 0 {
            return Err(AppError::Conflict(format!(
                "A tenant with slug '{s}' already exists"
            )));
        }
    }
    // email = tenants.email (migration 052). `plan_id` is NOT a tenants column — the statement
    // used to raise 42703 for it, which is why the UI's "Assign Plan" button could never save;
    // the plan is the active tenant_plan_subscriptions row (see `set_active_plan`).
    let rows = sqlx::query(
        "UPDATE tenants SET name=COALESCE($2, name), email=COALESCE($3, email), slug=COALESCE($4, slug), status=COALESCE($5, status) WHERE id=$1",
    )
    .bind(id)
    .bind(name)
    .bind(email)
    .bind(slug)
    .bind(status)
    .execute(&state.pool)
    .await?;
    if rows.rows_affected() == 0 {
        return Err(AppError::NotFound("Tenant not found".into()));
    }
    // The same screen PUTs {plan_id} to this endpoint (www/dashboard.js SET -> PUT /tenants/:id).
    if let Some(raw) = req
        .get("plan_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        let plan_id = Uuid::parse_str(raw)
            .map_err(|_| AppError::BadRequest("Valid plan_id is required".into()))?;
        // Same rule as the assign route: a person moving a workspace tells the customer (2026-11-12).
        let previous_slug = crate::plan_movement::current_plan(&state.pool, id)
            .await
            .map(|(slug, _)| slug);
        set_active_plan(&state.pool, id, plan_id, None).await?;
        let notice = crate::handlers::plan_handler::notify_plan_change(
            &state.pool,
            id,
            plan_id,
            previous_slug.as_deref(),
        )
        .await;
        return Ok(Json(json!({
            "message": "Tenant updated",
            "notified": notice.notified,
            "notify_reason": notice.reason,
            "notify_detail": notice.detail,
        })));
    }
    Ok(Json(json!({"message": "Tenant updated"})))
}

/// David's sister companies (portfolio). Their accounts exist in every app and are kept by rule, so a
/// delete must never be able to remove one.
const PORTFOLIO_MARKERS: [&str; 3] = ["swiftimpact", "zaarhub", "giraudy"];

/// The fleet's own PERSISTENT FIXTURES — kept by rule, exactly like the portfolio.
///
/// The tenancy canary looks its two workspaces up BY NAME on every run (`probe-canary-a` /
/// `probe-canary-b`, `ON CONFLICT (slug) DO NOTHING`). Deleting one is not cleanup: the canary
/// silently recreates a fresh tenant and its verdict stops meaning anything. The sweep tool
/// (`scripts/test-tenant-sweep.py`) carries the same KEEP list — but the OPERATOR PANEL did not, and
/// it is the sharper edge: `probe-canary-*` sits on the fleet's own mail domain, so the console's own
/// probe predicate counts those rows as probes and "Select probes" arms them. Measured live
/// 2026-10-18: two canary rows in the Tenants list, both ticked by the one-click control, and this
/// guard refused them only by luck of a name it does not carry. A one-click control must never be
/// able to delete a fixture.
///
/// The guard keys on the SLUG, because that is how the row is addressed everywhere else — the canary
/// looks it up by slug, and the operator's list names it by slug. The retired `System` seed tenant
/// (`…0001`, migration 0014/055) has no row in this database any more, so a literal-id comparison
/// guarded nothing and tripped the fleet's own gate rule against hardcoded UUIDs; `system` is kept in
/// this list so the day a seed row reappears it is still undeletable.
const FIXTURE_SLUG_PREFIXES: [&str; 2] = ["probe-canary-", "system"];

/// Is this tenant one of the portfolio companies, according to the REGISTRY the hub's own
/// portfolio sync writes (`portfolio_companies`)?
///
/// The three-name `PORTFOLIO_MARKERS` constant above is a fallback for a row the hub has not
/// mirrored yet; it is not the authority. Measured live 2026-11-15: the registry held FIVE
/// companies — BV Premiere Products, Giraudy Capital, SwiftImpact Solutions, Xride Drivers,
/// ZaarHub — while the constant named three, so the two newest were deletable from the console's
/// own bulk control in one click. Reading the registry is what makes a company the sync mirrors
/// tomorrow protected without anyone editing a constant.
pub(crate) async fn portfolio_registry_hit(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    name: &str,
    slug: &str,
) -> Result<Option<String>, AppError> {
    // SERVICE SCOPE (kanban t_d7a3b27f): this registry is cross-workspace BY DESIGN — it answers
    // "is this name/slug one of the owner's companies" against every workspace on the install.
    // A tenant-scoped read would answer "no" to every row but the caller's own, silently disabling
    // the refusal this function exists to give.
    let row: Option<(String,)> = crate::db::service_scope(async {
        sqlx::query_as(
            "SELECT COALESCE(name, '') FROM portfolio_companies \
              WHERE tenant_id = $1 OR account_tenant_id = $1 OR lower(name) = lower($2) OR lower(slug) = lower($3) \
              ORDER BY (tenant_id = $1 OR account_tenant_id = $1) DESC LIMIT 1",
        )
        .bind(tenant_id)
        .bind(name)
        .bind(slug)
        .fetch_optional(pool)
        .await
    })
    .await
    .map_err(AppError::Database)?;
    Ok(match row {
        Some((n,)) if !n.trim().is_empty() => Some(n),
        Some(_) => Some("portfolio registry".to_string()),
        None => None,
    })
}

/// Is this slug one of the fleet fixtures (the canary's own workspaces, the system seed)?
///
/// Extracted from [`guard_protected`] so the OWNER'S OWN erasure door (`auth::handlers::erase_data`)
/// applies the same rule; one definition, two doors.
pub(crate) fn fixture_slug_hit(slug: &str) -> Option<&'static str> {
    FIXTURE_SLUG_PREFIXES
        .iter()
        .copied()
        .find(|p| slug.to_lowercase().starts_with(*p))
}

/// Is this tenant one of David's portfolio companies — by the registry first, then the name list?
///
/// Extracted from [`guard_protected`] for the erasure door, so "kept by rule" means the same thing
/// on both the operator's delete and the customer's own DELETE.
pub(crate) async fn portfolio_hit(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    name: &str,
    email: &str,
    slug: &str,
) -> Result<Option<String>, AppError> {
    let hay = format!("{} {}", name, email).to_lowercase();
    if let Some(hit) = PORTFOLIO_MARKERS.iter().find(|m| hay.contains(*m)) {
        return Ok(Some((*hit).to_string()));
    }
    portfolio_registry_hit(pool, tenant_id, name, slug).await
}

/// Refuse to delete three things: the account the caller is signed in as (a lockout, not a cleanup),
/// a portfolio company (kept by rule) and a fleet fixture the canary looks up by name (sabotage).
/// Everything else behaves exactly as before.
async fn guard_protected(
    state: &AppState,
    tenant_id: Uuid,
    caller: &AuthUser,
) -> Result<(), AppError> {
    if let Ok(own) = Uuid::parse_str(caller.tenant_id.trim()) {
        if own == tenant_id {
            return Err(AppError::BadRequest(
                "refusing to delete the account you are signed in as".to_string(),
            ));
        }
    }
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT COALESCE(name, ''), COALESCE(email, ''), COALESCE(slug, '') FROM tenants WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    if let Some((name, email, slug)) = row {
        if let Some(hit) = fixture_slug_hit(&slug) {
            return Err(AppError::BadRequest(format!(
                "refusing to delete a fleet fixture the tenancy canary looks up by name ({hit})"
            )));
        }
        // The registry is the authority; the name list inside is only a fallback (see the helper).
        if let Some(hit) = portfolio_hit(&state.pool, tenant_id, &name, &email, &slug).await? {
            return Err(AppError::BadRequest(format!(
                "refusing to delete a portfolio account ({})",
                hit
            )));
        }
    }
    Ok(())
}

pub async fn delete_tenant(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    guard_protected(&state, id, &auth).await?;

    sqlx::query("DELETE FROM tenants WHERE id=$1")
        .bind(id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({"message": "Tenant deleted"})))
}

/// POST /api/v1/admin/tenants/bulk-delete — delete several tenants in one call.
/// Per-id results, so one bad or protected id does not sink the whole batch.
pub async fn bulk_delete_tenants(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    let raw = req
        .get("ids")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut deleted: Vec<String> = Vec::new();
    let mut failed: Vec<serde_json::Value> = Vec::new();
    for v in raw {
        let raw_s = v.as_str().unwrap_or_default().trim().to_string();
        match Uuid::parse_str(&raw_s) {
            Err(_) => failed.push(json!({"id": raw_s, "error": "not a valid id"})),
            Ok(tid) => match guard_protected(&state, tid, &auth).await {
                Err(e) => failed.push(json!({"id": raw_s, "error": e.to_string()})),
                Ok(()) => {
                    match sqlx::query("DELETE FROM tenants WHERE id=$1")
                        .bind(tid)
                        .execute(&state.pool)
                        .await
                    {
                        Ok(r) if r.rows_affected() == 0 => {
                            failed.push(json!({"id": raw_s, "error": "tenant not found"}))
                        }
                        Ok(_) => deleted.push(raw_s.clone()),
                        Err(e) => failed.push(json!({"id": raw_s, "error": e.to_string()})),
                    }
                }
            },
        }
    }
    let status = if failed.is_empty() {
        "deleted"
    } else if deleted.is_empty() {
        "failed"
    } else {
        "partial"
    };
    Ok(Json(json!({
        "status": status,
        "deleted": deleted.len(),
        "deleted_ids": deleted,
        "failed": failed,
    })))
}

pub async fn assign_plan(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    let plan_id = req
        .get("plan_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::BadRequest("Valid plan_id is required".into()))?;
    // `tenants.plan_id` does not exist — the statement used to raise ERROR 42703 for every call.
    // The plan is the active tenant_plan_subscriptions row, the same row the tenant list reads
    // and `plan_handler::admin_assign_plan` writes; `set_active_plan` is the only writer.
    let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tenants WHERE id = $1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    if exists == 0 {
        return Err(AppError::NotFound("Tenant not found".into()));
    }
    // The term is optional: a caller that names none gets the catalogue default, exactly as before.
    let cycle = req.get("billing_cycle").and_then(|v| v.as_str());
    // A person moving a workspace onto a plan must tell the customer (2026-11-12): read what they
    // are leaving first, so a repeat save of the same plan mails nobody.
    let previous_slug = crate::plan_movement::current_plan(&state.pool, id)
        .await
        .map(|(slug, _)| slug);
    set_active_plan(&state.pool, id, plan_id, cycle).await?;
    let notice = crate::handlers::plan_handler::notify_plan_change(
        &state.pool,
        id,
        plan_id,
        previous_slug.as_deref(),
    )
    .await;
    Ok(Json(json!({
        "message": "Plan assigned",
        "notified": notice.notified,
        "notify_reason": notice.reason,
        "notify_detail": notice.detail,
    })))
}

/// POST /api/v1/tenants/:id/owner — give a workspace that has NO login its first owner account.
///
/// Measured on live 2026-11-14: the workspace "Xride Drivers" carried a name, a slug, an active plan
/// and an API key but not ONE `users` row, so the person named on it could never sign in — and every
/// console action is keyed on a user id ("Send login" needs `owner_user_id`, the People panel needs a
/// row to act on), so the operator's only repair was SQL. `create_tenant` mints the owner as of
/// 2026-11-14; this route is the REPAIR door for workspace rows that predate it.
///
/// Refusals are sentences a screen can print: a workspace that already has a login is a 409 (giving
/// someone else access is what "Add a teammate" does), an address that already belongs to an account
/// is a 409 naming that fact, and a malformed address is the same 422 the create path answers. Mail
/// is a PUBLISHED outcome exactly as the create door does it: the owner row and its password exist
/// before the send, a reserved test address is recorded as withheld, and the password comes back in
/// the response whenever no mail left the system.
pub async fn create_owner_login(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin only".into()));
    }
    let row: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT email, name FROM tenants WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
    let (tenant_email, name) = row.ok_or_else(|| AppError::NotFound("Tenant not found".into()))?;

    // A workspace that already has a person in it is NOT this route's job: minting a second owner
    // behind the operator's back is a different intent (Add a teammate) and would make "who owns
    // this" ambiguous.
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE tenant_id = $1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    if existing > 0 {
        return Err(AppError::Conflict(format!(
            "This workspace already has {existing} login(s) — add a teammate to give someone else \
             access instead."
        )));
    }

    // The address: the request's, else the workspace's own `tenants.email` (the address a signup or
    // the console already recorded). Validated in the shape `create_tenant` uses, so the screen can
    // print one sentence either way.
    let raw = req
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            tenant_email
                .clone()
                .map(|e| e.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    let owner = raw.map(|s| s.to_lowercase()).ok_or_else(|| {
        AppError::UnprocessableEntity(
            "Give this workspace an email address for its owner: nobody can sign in without one."
                .into(),
        )
    })?;
    let parts: Vec<&str> = owner.split('@').collect();
    let shaped = parts.len() == 2
        && !parts[0].is_empty()
        && parts[1].contains('.')
        && !parts[1].starts_with('.')
        && !owner.chars().any(char::is_whitespace);
    if !shaped {
        return Err(AppError::UnprocessableEntity(
            "email: that value is not a valid email address.".into(),
        ));
    }
    let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE lower(email) = $1")
        .bind(&owner)
        .fetch_one(&state.pool)
        .await?;
    if taken > 0 {
        // One email = one account (David, 2026-12-06): repairing a workspace must never mint a
        // second login for an address that already has one.
        return Err(crate::security::account_identity::taken());
    }

    let password = crate::handlers::public_signup_handler::generate_initial_password();
    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
        .to_string();
    let user_id = Uuid::new_v4();
    // `password_undelivered` starts TRUE and is cleared only by a send that left the system: this
    // route exists for a workspace nobody could sign into, so the console must keep the badge (and
    // the "Send login" action) on the row until a human has actually received a password.
    let mut tx = state.pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active, \
         password_undelivered, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'user', true, TRUE, NOW(), NOW())",
    )
    .bind(user_id)
    .bind(id)
    .bind(&owner)
    .bind(&password_hash)
    .bind(&name)
    .execute(&mut *tx)
    .await;
    if let Err(e) = inserted {
        tx.rollback().await.ok();
        if crate::security::account_identity::is_duplicate_email(&e) {
            return Err(crate::security::account_identity::taken());
        }
        return Err(AppError::Database(e));
    }
    // A repaired workspace is otherwise indistinguishable from one that never had stages or a key:
    // seat the seven default lead stages only when the workspace has none, and mint an API key only
    // when it holds no live key — the row being repaired usually already has one.
    let stages: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tenant_settings WHERE tenant_id = $1 AND key = 'lead_stages'",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if stages == 0 {
        sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value) \
             VALUES ($1, $2, 'lead_stages', $3)",
        )
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(json!([
            "New",
            "Contacted",
            "Qualified",
            "Proposal",
            "Negotiation",
            "Closed Won",
            "Closed Lost"
        ]))
        .execute(&mut *tx)
        .await?;
    }
    let live_keys: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM api_keys WHERE tenant_id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if live_keys == 0 {
        crate::handlers::api_keys::mint_on(
            &mut tx,
            id,
            Some(user_id),
            &crate::handlers::api_keys::auto_provisioned_key_name(&name),
        )
        .await?;
    }
    tx.commit().await?;

    let withheld = crate::security::probe_addr::harness_domain(&owner).is_some();
    let mut emailed = false;
    let mut detail = String::new();
    if withheld {
        crate::email::record_withheld(
            &state.pool,
            "workspace owner credentials email",
            &owner,
            "reserved test address",
        )
        .await;
    } else {
        match crate::email::send_credentials_email(&state.pool, id, &owner, &name, &password).await
        {
            Ok(()) => {
                emailed = true;
                sqlx::query("UPDATE users SET password_undelivered = FALSE WHERE id = $1")
                    .bind(user_id)
                    .execute(&state.pool)
                    .await?;
                tracing::info!(
                    email = %owner,
                    tenant = %id,
                    "workspace owner repair: login credentials emailed"
                );
            }
            Err(e) => {
                detail = e;
                tracing::error!(
                    email = %owner,
                    tenant = %id,
                    error = %detail,
                    "workspace owner repair: owner created but the CREDENTIAL EMAIL FAILED — use Send login"
                );
            }
        }
    }

    let message = if emailed {
        "Login created — the owner's details are on their way by email."
    } else if withheld {
        "Login created — that address is a reserved test address, so no mail was sent; the password is in this response."
    } else {
        "Login created, but the email FAILED — hand over the password below, or use Send login."
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": message,
            "tenant_id": id.to_string(),
            "owner_user_id": user_id.to_string(),
            "owner_email": owner,
            "credentials_emailed": emailed,
            "withheld": withheld,
            "detail": detail,
            "handover_password": if emailed { serde_json::Value::Null } else { json!(password) },
        })),
    ))
}
