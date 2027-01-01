use axum::{
    response::Html,
    routing::{delete, get, post, put},
    Router,
};
use tower_http::trace::TraceLayer;

use askama::Template;

use crate::auth::handlers::{
    change_password, close_account, confirm_email_change, delete_avatar, erase_data,
    forgot_password, get_avatar, get_usage, login, logout_all, me, register, request_email_change,
    reset_password, update_profile, upload_avatar,
};
use crate::handlers::{
    account_export, admin_handler, affiliate_application_handler, affiliate_commission_handler,
    affiliate_connect_handler, affiliate_handler, affiliate_lead_handler, affiliate_ledger_handler,
    affiliate_onboarding_handler, affiliate_payout_handler, affiliate_portal_handler,
    affiliate_product_handler, affiliate_rate_band_handler, affiliate_referral_handler,
    affiliate_report_handler, affiliate_tracking_handler, api_keys, block_image_handler,
    branding_handler, bulk_handler, campaigns_handler, card_preview_handler, checkout_handler,
    coreswift_integration_handler, coreswift_push, cross_app_webhook_handler, dashboard_handler,
    destinations_handler, email_template_handler, funnel_handler, incentiveswift_handler,
    insight_handler, invoice_handler, kinetic_handler, lead_handler, legal_library, linkedin,
    media_library, mobile_notify_handler, ocr, plan_handler, plan_request_handler,
    platform_settings_handler, playbook_handler, portfolio_handler, product_category_handler,
    provider_keys_handler, public_signup_handler, qr_handler, reward_handler, seo_handler,
    settings_handler, site_handler, site_settings_handler, support_request_handler,
    tag_group_handler, tag_handler, tag_rule_handler, template_gating_handler, tenant_handler,
    theme_endpoint, web_to_lead_handler, webhook_handler,
};
use crate::landing;
use crate::personal_api_keys;
use crate::state::AppState;

/// The intended request-body ceiling for BOTH image uploads — the profile picture
/// (`POST /api/v1/auth/avatar`, kanban t_ff948669) and the tenant email logo
/// (`POST /api/v1/settings/branding/logo`, kanban t_c06a32eb).
///
/// MEASURED CAVEAT (kanban t_c06a32eb, 2026-10-08): this layer is NOT the binding ceiling. The
/// body is read first by `body_deadline::body_read_deadline_middleware`, which runs outside every
/// route layer and therefore reads with axum's own 2 MB default — a 2 MB + 4 KB body answers 413
/// with this 3 MB ceiling in place. So the real contract is
/// `image_store::MAX_IMAGE_BYTES` (2 MB minus the multipart framing reserve), and the two pickers
/// check exactly that. The layer is kept because it is the ceiling that WOULD apply if the body
/// ever reached the route unread; do not read it as the limit a customer can upload.
const IMAGE_BODY_LIMIT_BYTES: usize = 3 * 1024 * 1024;

/// `GET /` — the tenant's card when the request arrives on an address the tenant owns, else the
/// service line every other host (and the uptime watchdog) has always read. See
/// [`kinetic_handler::card_for_host`] for which hosts qualify.
async fn root_or_card(
    axum::extract::Host(host): axum::extract::Host,
    axum::extract::OriginalUri(uri): axum::extract::OriginalUri,
    headers: axum::http::HeaderMap,
    axum::extract::State(state): axum::extract::State<AppState>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if let Some(slug) = kinetic_handler::card_for_host(&state, &host).await {
        return kinetic_handler::render_card(
            axum::extract::Path(slug),
            axum::extract::Host(host),
            axum::extract::OriginalUri(uri),
            headers,
            axum::extract::State(state),
        )
        .await;
    }
    axum::Json(serde_json::json!({"status": "ok", "service": "funnelswift"})).into_response()
}

/// `GET /api/health` (and `/api/v1/health`) — liveness + the schema gate (kanban t_c3823fd1).
///
/// Answers 503 when the migration run at boot failed in a way that leaves the service serving on
/// a schema it never applied (the database's `_sqlx_migrations` ledger is short of the versions
/// this binary ships). That is the only non-200 this route has ever produced, and it is what the
/// fleet uptime watchdog reads (`funnelswift:8080:/api/v1/health`, non-200 => down), so a bad
/// migration now alerts instead of hiding. A ledger-SHAPE complaint (an already-applied file
/// changed, `version_mismatch`) keeps answering 200: the schema is present, only the files moved,
/// and fail-closing on that shape is the measured way to turn a green app into an outage.
///
/// The public body carries only a fixed token vocabulary and version numbers — never SQL text.
async fn health(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> (axum::http::StatusCode, axum::Json<serde_json::Value>) {
    use axum::http::StatusCode;

    let schema = state.schema.snapshot();
    let status = crate::db::health_schema_status(&schema);
    let degraded = state.schema.schema_missing();

    // A live round-trip, so a green healthcheck means the database ANSWERS right now — the schema
    // verdict above is a BOOT-TIME snapshot and stays "ok" for ever after the pool has gone away.
    // Bounded so a hung database cannot hang the watchdog that reads this route.
    let db_ok = matches!(
        tokio::time::timeout(
            std::time::Duration::from_millis(1500),
            sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.pool),
        )
        .await,
        Ok(Ok(_))
    );

    let mut schema_json = serde_json::json!({
        "status": status,
        "expected_version": schema.expected_version,
    });
    if schema.decided {
        schema_json["ledger_version"] = serde_json::json!(schema
            .ledger_version
            .map(|v| v.to_string())
            .unwrap_or_else(|| "unreadable".to_string()));
    }
    if let Some(class) = schema.error_class {
        schema_json["error_class"] = serde_json::json!(class);
    }
    if degraded {
        schema_json["detail"] = serde_json::json!(
            "migrations did not apply at boot and the database ledger is short of the schema this \
             binary ships — the service is serving degraded; the verbatim migration error is in \
             the container log on the SCHEMA-GATE FAILED line"
        );
    }

    let code = if !db_ok {
        tracing::warn!(
            "GET /api/health answering 503: the database did not answer SELECT 1 within 1500ms"
        );
        StatusCode::SERVICE_UNAVAILABLE
    } else if degraded {
        tracing::warn!(
            "GET /api/health answering 503: schema status={status} ledger={:?} shipped={} class={:?}",
            schema.ledger_version,
            schema.expected_version,
            schema.error_class
        );
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };

    (
        code,
        axum::Json(serde_json::json!({
            "status": if !db_ok {
                "unreachable"
            } else if degraded {
                "degraded"
            } else {
                "ok"
            },
            "database": if db_ok { "ok" } else { "unreachable" },
            "service": "funnelswift",
            "version": "0.1.0",
            "schema": schema_json,
        })),
    )
}

async fn admin_plans_page() -> impl axum::response::IntoResponse {
    Html(
        crate::templates::AdminPlansTemplate
            .render()
            .unwrap_or_else(|e| format!("<h1>Template error: {}</h1>", e)),
    )
}

pub fn create_router(
    state: AppState,
    body_read_deadline: crate::body_deadline::BodyReadDeadline,
) -> Router {
    Router::new()
        // ── Workspaces and the private inbox (kanban t_5592e079, ported from ADASwift) ────────
        // Two sub-routers, each with its paths under `/api/`, so the ONE global `require_auth`
        // layer further down is their credential boundary; every handler additionally scopes its
        // SQL by the session's tenant.
        .nest(
            "/api/v1/workspaces",
            crate::workspaces::router(state.clone()),
        )
        // ── Submit Feedback (kanban B209, t_2b4e36f9) ───────────────────────────────────────
        // Same shape as workspaces: a sub-router under `/api/v1`, so the ONE global `require_auth`
        // layer is its credential boundary; each handler scopes/gates its own SQL.
        .nest("/api/v1/feedback", crate::feedback::router(state.clone()))
        .nest(
            "/api/v1/private-email",
            crate::private_email::router(state.clone()),
        )
        // Public kinetic routes (no auth — SSR bio-link pages + tracking)
        .route("/k/:slug", get(kinetic_handler::render_card))
        // Nested username card address: kntcrd.com/<username>/<slug> is rewritten here by the
        // kntcrd.com vhost (David, 2026-12-30).
        .route("/u/:username/:slug", get(kinetic_handler::render_user_card))
        // The nested address's own sub-paths (David, 2026-12-30): a card at
        // kntcrd.com/<username>/<slug> keeps its Save contact, Claim reward, lead form and
        // password gate under that same address. The kntcrd.com vhost rewrites
        // /<username>/<slug>/<subpath> -> /u/<username>/<slug>/<subpath>.
        .route(
            "/u/:username/:slug/vcard",
            get(kinetic_handler::download_vcard_nested),
        )
        .route(
            "/u/:username/:slug/reward",
            get(reward_handler::list_card_reward_nested)
                .post(reward_handler::claim_card_reward_nested),
        )
        .route(
            "/u/:username/:slug/lead",
            post(crate::kinetic_v2::lead_route_nested),
        )
        .route(
            "/u/:username/:slug/unlock",
            post(kinetic_handler::unlock_card_nested),
        )
        .route("/b/:slug", get(kinetic_handler::render_card))
        .route("/c/:slug", get(kinetic_handler::render_card))
        .route("/m/:slug", get(kinetic_handler::render_card))
        .route("/thank/:slug", get(kinetic_handler::render_card))
        // The address verifier's token, served on any host that claims a workspace (kanban
        // t_25c4a0d0). Public by construction: an opaque random value, and reaching the hostname is
        // the whole proof it exists to give.
        .route(
            "/api/v1/public/address-token",
            get(kinetic_handler::address_token),
        )
        // The signup form's username check (David, 2026-12-30): no account yet, same validator.
        .route(
            "/api/v1/public/username-availability",
            get(kinetic_handler::public_username_availability),
        )
        // A card's image-block picture (David, 2026-12-12). Public for the same reason the avatar
        // read is: an HTML `<img src>` cannot carry a bearer token, the id is an unguessable uuid,
        // and the only thing it returns is a picture its owner published on a page.
        .route(
            "/api/v1/public/block-image/:id",
            get(block_image_handler::serve),
        )
        // A card's auto-generated link-preview picture (kanban t_94bee226): the og:image a card
        // with no picture of its own gets, drawn from its own title, colours and profile picture.
        // Public for the same reason the block image is — a social crawler carries no credential,
        // and the only bytes it returns are drawn from a card that is already published.
        .route(
            "/api/v1/public/card-preview/:slug",
            get(card_preview_handler::serve),
        )
        .route("/funnel/:slug", get(funnel_handler::render_funnel))
        // The public opt-in form ON that page. A served surface like `/k/:slug/lead`, so it sits
        // outside the `/api/v1` credential boundary by construction (no allowlist entry needed).
        .route(
            "/funnel/:slug/submit",
            post(funnel_handler::submit_funnel_lead),
        )
        // The "Claim reward" button on the funnel thank-you too (David).
        .route(
            "/funnel/:slug/reward",
            get(reward_handler::list_funnel_reward).post(reward_handler::claim_funnel_reward),
        )
        // The mini page's password gate (kanban t_78c342b5) — same cookie, token scheme and JSON
        // shapes as the card's `/k/:slug/unlock`, so a wrong password is a policy answer.
        .route("/funnel/:slug/unlock", post(funnel_handler::unlock_funnel))
        // Private demo for a prospect: unguessable link, noindex, expires (src/landing/demos.rs).
        .route("/funnel/_demo/:token", get(landing::demos::view))
        // The ONE shared legal page per doc kind (fleet standard 2026-12-15). Tenant-aware via
        // `?tenant=<slug-or-uuid>`; admin and portfolio accounts link here, never to a per-item page.
        // A served surface like the card/funnel pages — outside the `/api/` credential boundary.
        .route("/legal/:slug", get(legal_library::shared_legal_page))
        .route(
            "/card/:id/track",
            post(crate::handlers::card_analytics_handler::track_card_event),
        )
        // The card as a contact file (the page's "Save contact" button), on the same six
        // prefixes as the lead form so every shared card link can save its owner.
        .route("/k/:slug/vcard", get(kinetic_handler::download_vcard))
        .route("/b/:slug/vcard", get(kinetic_handler::download_vcard))
        .route("/m/:slug/vcard", get(kinetic_handler::download_vcard))
        .route("/c/:slug/vcard", get(kinetic_handler::download_vcard))
        .route("/k/:slug/lead", post(crate::kinetic_v2::lead_route))
        // The public "Claim reward" button (David): a card shows its ONE picked IncentiveSwift
        // campaign; a click records an "opened" hand-off (the lead-back webhook confirms it).
        .route(
            "/k/:slug/reward",
            get(reward_handler::list_card_reward).post(reward_handler::claim_card_reward),
        )
        .route("/b/:slug/lead", post(crate::kinetic_v2::lead_route))
        .route("/m/:slug/lead", post(crate::kinetic_v2::lead_route))
        // /c, /f and /h render the same cards as /k, /b and /m but had no lead route at all —
        // three of the six public card types could not capture a lead.
        .route("/c/:slug/lead", post(crate::kinetic_v2::lead_route))
        // Card password gate (`has_card_gating`) — verifies the card password and sets
        // the unlock cookie; the gate page reloads on 2xx.
        .route("/k/:slug/unlock", post(kinetic_handler::unlock_card))
        .route("/b/:slug/unlock", post(kinetic_handler::unlock_card))
        .route("/c/:slug/unlock", post(kinetic_handler::unlock_card))
        .route("/m/:slug/unlock", post(kinetic_handler::unlock_card))
        .route("/thank/:slug/unlock", post(kinetic_handler::unlock_card))
        // NOTE: GET /track/click was removed (kanban t_65849ce9). It was a no-op stub
        // (persisted nothing, answered a constant `{}`) with zero callers in src/ or in any
        // served www*/ root, while the README advertised it as "Public click tracking" — the
        // only remaining claim it worked. Real click tracking is POST /card/:id/track with
        // event_type=click, which the card page's own inline tracker calls and which writes
        // kinetic_card_events. See src/handlers/card_analytics_handler.rs.
        // Default — a tenant's own address shows that tenant's card (see root_or_card).
        .route("/", get(root_or_card))
        .route("/api/health", get(health))
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/register", post(register))
        .route(
            "/api/v1/auth/signup",
            post(public_signup_handler::public_signup),
        )
        .route("/api/v1/auth/login", post(login))
        // The PUBLIC price list (measured 2026-10-30): the marketing pricing page states that every
        // price it prints is the one this install sells, so it has to be able to READ them. This is
        // the anonymous, minimal twin of the console's `/api/v1/plans` — name/slug/price only.
        .route("/api/v1/public/plans", get(plan_handler::public_plans))
        // The opt-out page every notification mail links to (kanban B214). Public by design: the
        // token in the path IS the credential, so the recipient can click it from a mail client
        // that holds no session.
        .route(
            "/api/public/unsubscribe/:token",
            get(crate::compliance::show_unsubscribe).post(crate::compliance::one_click),
        )
        // The one-click, no-login MARKETING-CONSENT withdrawal (kanban t_7addc695). Same contract as
        // the unsubscribe link: the HMAC token in the path is the credential, a mail client holds no
        // session, and the handler records the withdrawal as a consent record AND suppresses the
        // address from notification mail.
        .route(
            "/api/public/consent/withdraw/:token",
            get(crate::gdpr::withdraw_show).post(crate::gdpr::withdraw_one_click),
        )
        // The page/checkout owner's ingest door (kanban t_8d827f42). Public by design and narrow:
        // the token in the path names exactly ONE workspace and is signed with a value only this
        // install holds. It writes one inbox row and answers 202 — it never calls a CRM, a mail
        // provider or any customer system in the request that renders a buyer's page.
        .route(
            "/api/public/playbook-events/:token",
            post(playbook_handler::public_event),
        )
        .route("/api/v1/auth/forgot-password", post(forgot_password))
        .route("/api/v1/auth/reset-password", post(reset_password))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/me/usage", get(get_usage))
        .route("/api/v1/auth/password", put(change_password))
        // "Sign out every other device" (cron 2026-11-01). The machinery behind it already
        // existed — a password change bumps `users.sessions_valid_from` and the boundary read
        // refuses every session minted before it — but nothing could reach it, so a customer whose
        // old phone was still signed in had no way to end that session without also changing the
        // password they knew. This route bumps the same column and returns a fresh token for the
        // device that pressed it. Private like its neighbours: the account comes from the caller's
        // own token, so there is no id in the path to spoof.
        .route("/api/v1/auth/logout-all", post(logout_all))
        // A customer closes their OWN account (2026-11-13, migration 132). The route acts on the
        // caller's own row from the bearer token — there is no id in the path to spoof — and the
        // password in the body is re-verified server-side. A closure is a STATE, never a delete:
        // the workspace, its leads and its figures stay for the operator, while every session and
        // every API key on the account is ended.
        .route("/api/v1/auth/close-account", post(close_account))
        // The OWNER destroys this workspace's data (2026-11-24, fleet standard §3-§7). Private like
        // its neighbours — the tenant and the person both come from the session, so there is no id
        // to spoof — and additionally HUMAN-ONLY: `auth::route_policy::HUMAN_ONLY_ROUTES` refuses a
        // durable API key at the boundary, so the fleet MCP server (or any agent holding a
        // customer's key) cannot reach it. Password + the typed word DELETE are re-checked server
        // side. Billing documents are kept; every other row goes (migration 141).
        .route("/api/v1/auth/erase-data", post(erase_data))
        // The signup session's own choice of first password, for an account whose credentials mail
        // never left (migration 119). Authenticated on purpose: the caller must already hold the
        // token signup returned, and the SQL gate admits each account exactly once.
        .route(
            "/api/v1/auth/initial-password",
            post(crate::auth::handlers::set_initial_password),
        )
        // Change of sign-in address (cron 2026-10-18): the request is authenticated and acts on the
        // caller's OWN row; the confirmation is public because the mailed token IS the credential.
        .route("/api/v1/auth/email-change", post(request_email_change))
        .route(
            "/api/v1/auth/email-change/confirm",
            post(confirm_email_change),
        )
        .route("/api/v1/auth/profile", put(update_profile))
        // Profile picture (kanban t_ff948669). The upload is bounded a little above the handler's own
        // 2 MB ceiling so an oversized body is refused before it is buffered; the GET is public by
        // design — an `<img src>` cannot carry a bearer token (see auth::route_policy::PUBLIC_ROUTES).
        // The DELETE twin (added with the picture-removal gap) acts on the caller's OWN row, so it
        // stays authenticated — the same split the email-branding logo pair uses.
        .route(
            "/api/v1/auth/avatar",
            post(upload_avatar)
                .delete(delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(IMAGE_BODY_LIMIT_BYTES)),
        )
        .route("/api/v1/auth/avatar/:user_id", get(get_avatar))
        // Tenant email branding (kanban t_c06a32eb): the logo the account puts on its transactional
        // mail. The upload/remove are authenticated writes owned by the caller's OWN tenant (no
        // path id to spoof); the GET is public by design — a mail client renders an `<img src>` with
        // no credential at all (see auth::route_policy::PUBLIC_ROUTES).
        .route(
            "/api/v1/settings/branding/logo",
            post(branding_handler::upload_logo)
                .delete(branding_handler::delete_logo)
                .layer(axum::extract::DefaultBodyLimit::max(IMAGE_BODY_LIMIT_BYTES)),
        )
        // The operator's do-not-mail list (2026-11-21). The public opt-out page records a refusal;
        // these are the three operator doors onto the same table — read it, add an address that asked
        // by phone or that hard-bounced, and undo one. All authenticated and scoped to the CALLER's
        // own tenant inside the handlers, so one workspace never sees another's list.
        .route(
            "/api/v1/settings/suppressions",
            get(crate::compliance::list_suppressions).post(crate::compliance::add_suppression),
        )
        .route(
            "/api/v1/settings/suppressions.csv",
            get(crate::compliance::suppressions_csv),
        )
        .route(
            "/api/v1/settings/suppressions/:id",
            delete(crate::compliance::remove_suppression),
        )
        // The shared consent service's shadow checks (kanban t_d6c7cf6b): every message this
        // workspace would send is checked twice — before queueing and again just before sending.
        // The screen reads the newest answers here; session-scoped to the caller's own tenant.
        .route(
            "/api/v1/settings/consent-checks",
            get(crate::consent_check::list_checks),
        )
        // The mail-provider DELIVERY-EVENTS endpoint's URL (2026-11-22). The provider posts events
        // (hard bounces, complaints, list unsubscribes) to the public route below; this is the
        // authenticated door the operator reads the URL from, to paste into the provider once.
        .route(
            "/api/v1/settings/do-not-mail/webhook",
            get(crate::compliance_events::webhook_url),
        )
        .route(
            "/api/v1/branding/logo/:tenant_id",
            get(branding_handler::get_logo),
        )
        // The operator's own inbox proof that the branding above is applied (cron 2026-10-23):
        // authenticated, no body, and the recipient is always the caller's own address.
        .route(
            "/api/v1/settings/branding/preview",
            post(branding_handler::preview_email),
        )
        // The same sample RENDERED and returned instead of mailed (cron 2026-10-28, parity with
        // MissedCall Respondr): the pane's own mirror could drift from the renderer, and this is the
        // only way to prove an uploaded logo reaches the outgoing body without a real send. Reads
        // the caller's own branding, takes no body, and mails nothing.
        .route(
            "/api/v1/settings/branding/preview-body",
            get(branding_handler::preview_body),
        )
        .route(
            "/api/v1/leads",
            get(lead_handler::list_leads).post(lead_handler::create_lead),
        )
        .route("/api/v1/leads/export", get(lead_handler::export_leads))
        // The IMPORT half of the same `has_import_export` entitlement (2026-10-18). Static
        // segment, so it wins over `/api/v1/leads/:id` in matchit exactly as `export` does.
        .route("/api/v1/leads/import", post(lead_handler::import_leads))
        .route(
            "/api/v1/leads/:id",
            get(lead_handler::get_lead)
                .put(lead_handler::update_lead)
                .delete(lead_handler::delete_lead),
        )
        .route("/api/v1/leads/:id/assign", post(lead_handler::assign_lead))
        // The people in the caller's own workspace, for the lead owner picker (cron 2026-10-21).
        // Static path, so it cannot collide with `/leads/:id`; authenticated by the global gate.
        .route("/api/v1/team/members", get(lead_handler::team_members))
        // A customer adds their own teammate (2026-10-31). Until this route the only door was the
        // operator's `/api/v1/admin/users`, so a workspace's plan allowance had nothing to bound and
        // the customer had to ask the platform operator to hire. Gated in the handler: the caller
        // must administer THIS workspace (tenant taken from the session) and the plan's
        // `max_team_members` must have a free seat.
        .route(
            "/api/v1/team/invite",
            post(crate::handlers::team_handler::invite_teammate),
        )
        // The REMOVAL twin (2026-11-10). The invite door shipped without one, so an owner who added
        // the wrong person had no way to take the seat back — the only door was the platform
        // operator's. Authority, the owner/self refusals and the deactivation live in the handler;
        // the route is PRIVATE by default (it is not in `auth::route_policy::PUBLIC_ROUTES`).
        // The ROLE-CHANGE twin (2026-11-10). Invite handed out a role and removal took the seat
        // back, but nothing could move a person between the roles: a promotion meant removing and
        // re-inviting them, which mints a fresh password and mails it. PATCH shares the path with
        // DELETE so the pane has one row and one id to act on; authority, the self and owner
        // refusals and the vocabulary gate live in the handler. PRIVATE by default (it is not in
        // `auth::route_policy::PUBLIC_ROUTES`).
        .route(
            "/api/v1/team/members/:id",
            axum::routing::delete(crate::handlers::team_handler::remove_teammate)
                .patch(crate::handlers::team_handler::update_teammate_role),
        )
        // The RESEND twin (2026-11-16). The invite mints a generated password and mails it ONCE; if
        // that message never arrived, a customer's only doors were "ask the platform operator" or
        // "remove and re-invite", and the second throws away every lead the person owns. This is the
        // customer's own re-send: authority, the self/removed refusals and the tenant scope live in
        // the handler. PRIVATE by default (it is not in `auth::route_policy::PUBLIC_ROUTES`).
        .route(
            "/api/v1/team/members/:id/reissue",
            post(crate::handlers::team_handler::reissue_teammate),
        )
        .route(
            "/api/v1/leads/:id/stage",
            post(lead_handler::update_lead_stage),
        )
        .route(
            "/api/v1/leads/:id/tags",
            post(lead_handler::assign_lead_tags),
        )
        // The tag→free-account trail, for the person who CLICKED the tag: the tag write runs the
        // mapping in `src/app_provision.rs` after the fact and records one row per attempt, but the
        // only door onto those rows was the ADMIN-only, tenant-wide /admin/provisioning-log — so a
        // non-admin operator saw "Tags updated" and could not tell whether a workspace had been
        // minted in another app or the target had refused the address (measured 2026-10-28).
        .route(
            "/api/v1/leads/:id/provisioning",
            get(lead_handler::lead_provisioning_history),
        )
        // kanban t_2f2c184b: the leads row badge's "Change Status" quick change saved to this path
        // and the router never served it (empty-bodied 404, the modal was display-only). STATUS only
        // — `stage` is a different column with its own route above.
        .route(
            "/api/v1/leads/:id/status",
            put(lead_handler::update_lead_status),
        )
        .route(
            "/api/v1/tags",
            get(tag_handler::list_tags).post(tag_handler::create_tag),
        )
        // The customer's OWN copy of their data, one JSON document (2026-11-15). Tenant-scoped by
        // the session's claim — there is no id in the path — so a workspace can only ever download
        // itself. Reads only, and the column lists exclude every replayable secret.
        .route(
            "/api/v1/account/export",
            get(account_export::export_account),
        )
        .route(
            "/api/v1/tags/:id",
            get(tag_handler::get_tag)
                .put(tag_handler::update_tag)
                .delete(tag_handler::delete_tag),
        )
        .route(
            "/api/v1/tag-rules",
            get(tag_rule_handler::list_tag_rules).post(tag_rule_handler::create_tag_rule),
        )
        .route(
            "/api/v1/tag-rules/:id",
            put(tag_rule_handler::update_tag_rule).delete(tag_rule_handler::delete_tag_rule),
        )
        .route(
            "/api/v1/tag-change-log",
            get(tag_rule_handler::list_tag_change_log),
        )
        // ---------------------------------------------------------------- strategy-as-data
        // The playbook library (kanban t_8d827f42). A playbook is a versioned RECORD, so saving
        // one is a version write, never a deploy. Every route takes its workspace from the
        // credential; there is no workspace id in any path for a caller to spoof.
        .route(
            "/api/v1/playbooks",
            get(playbook_handler::list_playbooks).post(playbook_handler::create_playbook),
        )
        .route(
            "/api/v1/playbooks/ingest-url",
            get(playbook_handler::ingest_url_read),
        )
        .route(
            "/api/v1/playbooks/seed",
            post(playbook_handler::seed_playbooks),
        )
        .route(
            "/api/v1/playbooks/:id",
            get(playbook_handler::get_playbook).put(playbook_handler::update_playbook),
        )
        .route(
            "/api/v1/playbooks/:id/enabled",
            post(playbook_handler::set_enabled),
        )
        .route(
            "/api/v1/playbooks/:id/runs",
            get(playbook_handler::list_runs),
        )
        .route(
            "/api/v1/playbook-events",
            get(playbook_handler::list_events).post(playbook_handler::post_event),
        )
        .route(
            "/api/v1/tag-groups",
            get(tag_group_handler::list_tag_groups).post(tag_group_handler::create_tag_group),
        )
        .route(
            "/api/v1/tag-groups/:id",
            put(tag_group_handler::update_tag_group).delete(tag_group_handler::delete_tag_group),
        )
        // (kanban t_dc418458) — the orphaned `plan_tag_mappings` CRUD used to be registered here:
        //     GET  /api/v1/plan-tag-mappings      (plan_tag_handler::list_plan_tag_mappings)
        //     POST /api/v1/plan-tag-mappings/sync (plan_tag_handler::sync_plan_tag_mappings)
        // and the served admin console carried a "🏷️ Plan → tag mappings" section (plan + tag
        // dropdowns + a "Sync mapping" button) that called them. Census (2026-10-02): the table held
        // 0 rows and was read by NO code path — its only readers were those two handlers, so the
        // panel presented a routing feature whose rows nothing consumed. The relation it duplicated
        // is live and working: `tags.plan_id` + `tags.source_app` (`idx_tags_plan`,
        // `idx_tags_source_app`), consumed through `affiliate_products.system_tag_id` and resolved at
        // credit time by `affiliate_tracking_handler::handle_affiliate_upgrade_event`. Handler,
        // model, both routes, the console section and the table itself (migration 085) are retired.
        .route(
            "/api/v1/affiliates",
            get(affiliate_handler::list_affiliates).post(affiliate_handler::create_affiliate),
        )
        .route(
            "/api/v1/affiliates/:id",
            get(affiliate_handler::get_affiliate)
                .put(affiliate_handler::update_affiliate)
                .delete(affiliate_handler::delete_affiliate),
        )
        .route(
            "/api/v1/affiliates/:id/commissions",
            get(affiliate_handler::get_affiliate_commissions),
        )
        // The reader for `referral_tracking`, the affiliate-signup attribution written by
        // POST /api/v1/auth/signup (kanban t_66cf5241).
        .route(
            "/api/v1/affiliate-referrals",
            get(affiliate_referral_handler::list_affiliate_referrals),
        )
        .route(
            "/api/v1/affiliate-products",
            get(affiliate_product_handler::list_affiliate_products)
                .post(affiliate_product_handler::create_affiliate_product),
        )
        .route(
            "/api/v1/affiliate-products/admin",
            get(affiliate_product_handler::list_all_affiliate_products_admin),
        )
        .route(
            "/api/v1/affiliate-products/:id",
            put(affiliate_product_handler::update_affiliate_product)
                .delete(affiliate_product_handler::delete_affiliate_product),
        )
        // Admin affiliate product endpoints
        .route(
            "/api/v1/admin/affiliate-products/sync",
            post(affiliate_product_handler::admin_sync_affiliate_products),
        )
        .route(
            "/api/v1/admin/affiliate-products/:id",
            put(affiliate_product_handler::admin_update_affiliate_product),
        )
        .route(
            "/api/v1/admin/system-tags",
            get(affiliate_product_handler::list_system_tags),
        )
        // The console's door onto `provisioning_log`: one row per tag-driven free-account attempt.
        // The table had a writer and no operator reader until this route (the admin guide promised
        // the log was visible; only the probe harness could read it). Private by default.
        .route(
            "/api/v1/admin/provisioning-log",
            get(admin_handler::list_provisioning_log),
        )
        // The operator's revenue view: purchase attempts that never became money, across every
        // workspace. `checkout/create` records each refused attempt (`provider_missing`) and tells
        // the customer it has been "recorded for the platform team" — until this route nothing
        // read those rows, so that promise had no screen behind it. Admin-only in the handler.
        .route(
            "/api/v1/admin/checkout-requests",
            get(admin_handler::list_checkout_requests),
        )
        // The operator's door onto `mobile_platform_interest` — the emails the /download-app page's
        // iOS "Notify me" form captures. Platform-admin only (the rows belong to no tenant).
        .route(
            "/api/v1/admin/mobile-interest",
            get(mobile_notify_handler::list_mobile_interest),
        )
        .route(
            "/api/v1/admin/tag-groups",
            get(tag_group_handler::list_tag_groups_admin),
        )
        // Installation-wide controls (measured 2026-11-04): the System Settings screen named its own
        // missing backend, so registration-open and the default seat for a new workspace had no
        // store and no reader. Both verbs live on the admin surface, so the class gate applies.
        .route(
            "/api/v1/admin/platform-settings",
            get(platform_settings_handler::get_settings)
                .put(platform_settings_handler::update_settings),
        )
        .route(
            "/api/v1/admin/affiliate-leads",
            get(affiliate_lead_handler::list_programme_leads),
        )
        // The operator's affiliate application desk (2026-12-12): the programme-wide roster +
        // applications, and the approve / reject / retry / settings controls. Every verb is a
        // console action behind `auth.is_admin`, and the `/api/v1/admin/affiliate` prefix is already
        // closed to API keys by the money boundary — no machine credential can approve an affiliate.
        .route(
            "/api/v1/admin/affiliates",
            get(affiliate_application_handler::list_affiliate_applications),
        )
        .route(
            "/api/v1/admin/affiliates/:id/approve",
            post(affiliate_application_handler::approve_affiliate),
        )
        .route(
            "/api/v1/admin/affiliates/:id/reject",
            post(affiliate_application_handler::reject_affiliate),
        )
        .route(
            "/api/v1/admin/affiliates/:id/retry-sync",
            post(affiliate_application_handler::retry_affiliate_sync),
        )
        .route(
            "/api/v1/admin/affiliate-sync-settings",
            get(affiliate_application_handler::get_affiliate_sync_settings)
                .put(affiliate_application_handler::put_affiliate_sync_settings),
        )
        .route(
            "/api/v1/admin/affiliate-attribution-settings",
            get(affiliate_application_handler::get_affiliate_attribution_settings)
                .put(affiliate_application_handler::put_affiliate_attribution_settings),
        )
        // The operator's product-request desk (kanban t_3b0c3ad3): a product selection is a request
        // now, so the admin flips auto-approve vs manual and approves/rejects pending requests.
        .route(
            "/api/v1/admin/affiliate-product-approval-settings",
            get(affiliate_application_handler::get_product_approval_settings)
                .put(affiliate_application_handler::put_product_approval_settings),
        )
        .route(
            "/api/v1/admin/affiliate-product-requests",
            get(affiliate_application_handler::list_product_requests),
        )
        .route(
            "/api/v1/admin/affiliate-product-requests/:id/approve",
            post(affiliate_application_handler::approve_product_request),
        )
        .route(
            "/api/v1/admin/affiliate-product-requests/:id/reject",
            post(affiliate_application_handler::reject_product_request),
        )
        // The operator's two books, exactly as the affiliate sees theirs (kanban t_ef7052c9). A payout
        // run is reconciled per book, because a partner offer's money is funded by the partner.
        .route(
            "/api/v1/admin/affiliate-ledger",
            get(affiliate_ledger_handler::admin_ledger),
        )
        // The operator's four report views (kanban t_84ee1817): by affiliate, by organic, by
        // product, by business — one shared filter bar, money that reconciles against the ledger
        // and the payout rows, and a CSV of each view for the phone.
        .route(
            "/api/v1/admin/affiliate-report",
            get(affiliate_report_handler::report),
        )
        .route(
            "/api/v1/admin/affiliate-report.csv",
            get(affiliate_report_handler::report_csv),
        )
        .route(
            "/api/v1/product-categories",
            get(product_category_handler::list_categories)
                .post(product_category_handler::create_category),
        )
        .route(
            "/api/v1/product-categories/:id",
            put(product_category_handler::update_category)
                .delete(product_category_handler::delete_category),
        )
        .route(
            "/api/v1/affiliate-links",
            get(affiliate_tracking_handler::list_affiliate_links)
                .post(affiliate_tracking_handler::create_affiliate_link),
        )
        // NOTE: `POST /api/v1/affiliate-conversions` (`track_conversion`) was REMOVED with kanban
        // t_617e957b — zero callers fleet-wide (every app's src/, every served www* root, nginx,
        // n8n, the console) and a PARTIAL `affiliate_commissions` insert (no product_id, no
        // earned_at) that duplicated the real ledger writes. The real conversion ledger is written
        // by `tag_logic::attribute_affiliate_on_tags` and the cross-app webhook
        // (`POST /api/v1/webhooks/conversion`) + the internal upgrade event.
        // NOTE: GET /api/v1/track-click was removed (kanban t_813d51d4). It was a no-op stub —
        // `Query(_params)` discarded, `State(_state)` unused, answered a constant
        // `{"tracked":true}` and wrote nothing — with zero callers fleet-wide (every app's src/,
        // every served www*/ root, nginx, n8n) and no consumer of the table it would have written:
        // `affiliate_clicks` had no reader and no writer anywhere in src/ (0 rows ever) and the
        // table itself was DROPPED by migration 073 (kanban t_6a7e77e1). The
        // affiliate attribution chain is resolved at SIGNUP (`?ref=<code>` ->
        // affiliate_links.tracking_code in public_signup_handler / affiliate_referral_handler),
        // never at click time, and the affiliate portal sums `affiliate_commissions` only. Real
        // click tracking in this product is POST /card/:id/track (event_type=click), which the card
        // page's own inline tracker calls and which writes kinetic_card_events. Same shape as
        // GET /track/click (t_65849ce9) and /api/v1/track/lead (t_f408b7cc).
        .route(
            "/api/v1/affiliate/signup",
            post(affiliate_portal_handler::affiliate_signup),
        )
        .route(
            "/api/v1/affiliate/dashboard",
            post(affiliate_portal_handler::affiliate_portal_dashboard),
        )
        // TWO BOOKS (kanban t_ef7052c9): the signed-in affiliate's own commissions, split into the
        // in-house book and the partner book. Read models over ONE ledger table — migration 176's
        // views — so a third-party sale can never be mistaken for SwiftSoftware's own money.
        .route(
            "/api/v1/affiliate/ledger",
            get(affiliate_ledger_handler::my_ledger),
        )
        // The affiliate's own line in the report (kanban t_84ee1817): the signed-in affiliate's
        // row in the BY AFFILIATE view, scoped server-side to their id — never another affiliate's.
        .route(
            "/api/v1/affiliate/report",
            get(affiliate_report_handler::my_report),
        )
        // NOTE: five routes of the retired standalone affiliate portal (`www-app/funnelswift/
        // affiliate.html`, retired by kanban t_4e2d6270) were removed here (kanban t_6b43b759).
        // Census first: each had ZERO callers in any served root (www, www-app, www-admin), zero in
        // the app repo outside its own router/handler line, zero in /opt/swift/{docs,fleet}, zero in
        // the frontends record, zero in the sibling apps and zero hits in every nginx access log
        // rotation (audits/t_6b43b759/census.txt), i.e. the retired portal's own fetch() calls were
        // their only caller and it never even reached the edge.
        //   /api/v1/affiliate/guide        -> the SERVED guide `guide-affiliate.html` (both roots,
        //                                     7693 B) carries the same guide; an API route returning
        //                                     an HTML fragment existed only for the portal's panel.
        //   /api/v1/affiliate/submit-lead  -> duplicate of the shipped lead-create path
        //                                     `POST /api/v1/leads` (the SPA lead modal), which already
        //                                     stamps `created_by = auth.user_id` — the affiliate
        //                                     attribution anchor `leads.created_by -> affiliates.user_id`
        //                                     (lead_handler.rs:133) — and is strictly stronger (tags,
        //                                     company, stage, notes, assigned_to).
        //   /api/v1/affiliate/leads        -> superseded by the programme-wide admin route
        //                                     `GET /api/v1/admin/affiliate-leads` (the shipped
        //                                     `afleads` tab); the handler's own doc comment recorded
        //                                     that this tenant-scoped list is empty for the admin's
        //                                     purpose. An affiliate reads their own leads on the
        //                                     shipped Leads tab.
        //   /api/v1/check-affiliate-email  -> superseded by `GET /api/v1/affiliate/me`, the SPA's
        //                                     single source of truth for "am I an affiliate".
        //   /api/v1/log-lead-movement      -> superseded by `PUT /api/v1/leads/:id/stage`, the
        //                                     shipped stage control.
        // `POST /api/v1/affiliate/dashboard` is KEPT and WIRED: it is the affiliate's own earnings /
        // referred-lead view, which no shipped screen had (the SPA's My Affiliate tab rendered only
        // the product picker until t_6b43b759 wired it) and which the served affiliate guide
        // documents verbatim.
        .route(
            "/api/v1/webhooks/conversion",
            post(cross_app_webhook_handler::handle_conversion_webhook),
        )
        // Stripe delivers here. Public by necessity — Stripe cannot present a session token — so the
        // ONLY thing that authenticates a delivery is its signature, and every delivery is recorded
        // before it is acted on (payment_webhook_events). This is the endpoint that makes a paid
        // upgrade actually land: it calls the same plan change that credits the affiliate and dates
        // the movement.
        .route(
            "/api/v1/webhooks/stripe",
            post(checkout_handler::stripe_webhook),
        )
        // `/api/v1/track/lead` was deleted (kanban t_f408b7cc): a no-op that answered
        // 200 {"tracked":true} with zero callers anywhere in the fleet and no consumer.
        .route(
            "/api/v1/affiliate-payouts",
            get(affiliate_payout_handler::list_payouts)
                .post(affiliate_payout_handler::create_payout),
        )
        .route(
            "/api/v1/affiliate-payouts/:id/pay",
            post(affiliate_payout_handler::mark_payout_paid),
        )
        // The payout form reads this BEFORE recording, so an operator sees the cap (or its absence)
        // against the real month's paid total rather than guessing. It is a child of the payouts
        // surface, and must stay admin-gated like the write verbs above.
        .route(
            "/api/v1/affiliate-payouts/cap/:affiliate_user_id",
            get(affiliate_payout_handler::get_cap),
        )
        // ── Stripe Connect affiliate payouts (kanban t_bf3ee1c2, David 2026-12-07) ──────────
        // The payout rail is a DIFFERENT credential from the collector: `provider_keys` holds a
        // `stripe_connect` row with kind='payout', and migration 165's CHECKs make it impossible to
        // store that provider as anything else (or a payout row as stripe/nmi/epi). Every write
        // below is admin-gated in the handler; the affiliate's own doors take their identity from
        // the session, never a body id.
        .route(
            "/api/v1/affiliate-payouts/run",
            post(affiliate_connect_handler::run_payouts),
        )
        .route(
            "/api/v1/affiliate-payouts/pay/:affiliate_user_id",
            post(affiliate_connect_handler::pay_affiliate),
        )
        .route(
            "/api/v1/affiliate-payouts/:id/reverse",
            post(affiliate_connect_handler::reverse_payout),
        )
        .route(
            "/api/v1/payout-settings",
            get(affiliate_connect_handler::get_settings)
                .put(affiliate_connect_handler::update_settings),
        )
        .route(
            "/api/v1/affiliate/connect",
            get(affiliate_connect_handler::my_connect)
                .post(affiliate_connect_handler::start_onboarding),
        )
        .route(
            "/api/v1/affiliate/connect/refresh",
            post(affiliate_connect_handler::refresh_my_account),
        )
        // ── David's commission model (2026-09-29, kanban FS-7) ──────────────────────────────
        // A group gives several products ONE rate ("select which products are the same"); the bulk
        // route sets one rate across products without naming a group; the resolver says which rule
        // produced a rate so the admin panel can always explain the number it shows. Every one of
        // these has a control in www-admin/index.html and www-app/index.html — a backend route with
        // no UI is a defect here.
        .route(
            "/api/v1/affiliate-product-groups",
            get(affiliate_commission_handler::list_groups)
                .post(affiliate_commission_handler::create_group),
        )
        .route(
            "/api/v1/affiliate-product-groups/:id",
            put(affiliate_commission_handler::update_group)
                .delete(affiliate_commission_handler::delete_group),
        )
        .route(
            "/api/v1/affiliate-product-groups/:id/products",
            post(affiliate_commission_handler::assign_products),
        )
        // Deliberately NOT under /affiliate-products/:id, so `bulk` can never be read as an id.
        .route(
            "/api/v1/affiliate-product-rates/bulk",
            post(affiliate_commission_handler::bulk_set_product_rate),
        )
        // ── affiliate onboarding (2026-09-29) ───────────────────────────────────────────────
        // `me` answers the two questions the UI cannot work without: is this user an affiliate (which
        // gates the Affiliate tab) and what rate would pay them (which the banner can show). The
        // promotable list is joined to each product's TAG, because that link is what makes a
        // promotion attributable at all.
        .route(
            "/api/v1/affiliate/me",
            get(affiliate_onboarding_handler::affiliate_me),
        )
        .route(
            "/api/v1/affiliate/promotable-products",
            get(affiliate_onboarding_handler::promotable_products),
        )
        .route(
            "/api/v1/affiliate/promotable-products/select",
            post(affiliate_onboarding_handler::select_products),
        )
        .route(
            "/api/v1/affiliate/promotable-products/:id/deselect",
            post(affiliate_onboarding_handler::deselect_product),
        )
        .route(
            "/api/v1/affiliate-commission-rules/resolve",
            get(affiliate_commission_handler::resolve_rate),
        )
        .route(
            "/api/v1/affiliate-commission-rules/preview",
            get(affiliate_commission_handler::preview_commission),
        )
        .route(
            "/api/v1/plans",
            get(plan_handler::list_plans).post(plan_handler::create_plan),
        )
        .route(
            "/api/v1/plans/:id",
            get(plan_handler::get_plan).put(plan_handler::update_plan),
        )
        .route(
            "/api/v1/dashboard/stats",
            get(dashboard_handler::get_dashboard_stats),
        )
        .route(
            "/api/v1/dashboard/activity",
            get(dashboard_handler::get_activity_log),
        )
        .route(
            "/api/v1/webhooks",
            get(webhook_handler::list_webhooks).post(webhook_handler::create_webhook),
        )
        .route(
            "/api/v1/webhooks/:id",
            // kanban t_ae907da8: this path carried DELETE only, so the admin console's Webhook
            // editor had no way to save an edit — its Save button issued a PUT that answered 405,
            // and its prefill called a GET that answered 405 too. `update_webhook` keeps every
            // field it is not sent, so a no-touch save is a 200 no-op. NO GET detail route is added:
            // the console prefills from the row GET /api/v1/webhooks already holds (and from that
            // same list route for an out-of-band id), so a detail GET would be a route with no
            // caller — the class this card exists to remove.
            put(webhook_handler::update_webhook).delete(webhook_handler::delete_webhook),
        )
        .route(
            "/api/v1/webhooks/:id/test",
            post(webhook_handler::test_webhook),
        )
        // The published event vocabulary (kanban t_431faa99). Deliberately NOT
        // `/api/v1/webhooks/events`: this crate is on axum 0.7 / matchit 0.7, where a static
        // segment beside the `/api/v1/webhooks/:id` route above is a route conflict at boot.
        .route("/api/v1/webhook-events", get(webhook_handler::list_events))
        // The delivery log of ONE webhook. Under the dynamic segment, so no conflict.
        .route(
            "/api/v1/webhooks/:id/deliveries",
            get(webhook_handler::list_deliveries),
        )
        .route(
            "/api/v1/settings",
            get(settings_handler::get_settings).put(settings_handler::update_settings),
        )
        // The account-level Legal Library (fleet standard 2026-12-15): store once, inherit, per-item
        // override. `GET` lists every doc kind with its resolved source; `PUT` writes ONE doc (the
        // account default for owner/admin, or the caller's own two-level override). Private like its
        // settings neighbours — the tenant comes from the caller's session, never a body id.
        .route(
            "/api/v1/legal-library",
            get(legal_library::list_legal_library).put(legal_library::upsert_legal_document),
        )
        // The account MEDIA library → Cloudflare R2 (David 2026-12-16). Bytes live in the bucket
        // (`media_assets.r2_key`); the row carries metadata only. The upload route raises its body
        // envelope (a video may be up to 25 MB) and the deadline middleware's arm for this path
        // raises the pre-route read to match — see `media_library::MAX_BODY_BYTES`.
        .route(
            "/api/v1/media",
            get(media_library::list_media)
                .post(media_library::upload_media)
                .layer(axum::extract::DefaultBodyLimit::max(
                    media_library::MAX_BODY_BYTES,
                )),
        )
        .route(
            "/api/v1/media/:id",
            get(media_library::get_media).delete(media_library::delete_media),
        )
        // The workspace's OWN mail trail: whether the mail it triggered actually left. Scoped to
        // recipients that are this workspace's people or leads, and to no other workspace's — the
        // log itself carries no tenant column (see `settings_handler::mail_log`).
        // ── Landing pages and templates (audit gap 3.10, src/landing) ────────────────────────────
        .route("/api/v1/landing-pages", post(landing::pages::create_page))
        .route(
            "/api/v1/landing-pages/preview",
            post(landing::pages::preview),
        )
        .route(
            "/api/v1/landing-pages/:id",
            get(landing::pages::get_page).put(landing::pages::save_page),
        )
        .route(
            "/api/v1/landing-pages/:id/publish",
            post(landing::pages::publish_page),
        )
        .route(
            "/api/v1/landing-pages/:id/unpublish",
            post(landing::pages::unpublish_page),
        )
        .route(
            "/api/v1/page-templates",
            get(landing::library::list).post(landing::library::create),
        )
        .route(
            "/api/v1/page-templates/:id",
            get(landing::library::get)
                .put(landing::library::update)
                .delete(landing::library::delete),
        )
        .route(
            "/api/v1/admin/page-templates",
            get(landing::library::admin_list).post(landing::library::admin_create),
        )
        .route(
            "/api/v1/admin/page-templates/:id",
            get(landing::library::admin_get)
                .put(landing::library::admin_update)
                .delete(landing::library::admin_delete),
        )
        .route(
            "/api/v1/admin/page-features",
            get(landing::get_switches).put(landing::put_switches),
        )
        // ── Prospect demo sites (audit gap 4.7) — a platform admin's session or API key only ─────
        .route(
            "/api/v1/admin/demo-sites",
            get(landing::demos::list).post(landing::demos::create),
        )
        .route(
            "/api/v1/admin/demo-sites/:id",
            get(landing::demos::get).delete(landing::demos::delete),
        )
        .route(
            "/api/v1/admin/demo-sites/:id/extend",
            post(landing::demos::extend),
        )
        .route(
            "/api/v1/admin/demo-sites/:id/make-live",
            post(landing::demos::make_live),
        )
        .route("/api/v1/settings/mail-log", get(settings_handler::mail_log))
        // (kanban t_0aaf0bc5) — the retired `target_software` resource (Integrations -> Integration
        // Targets, and the super-admin "Lead Routing" view) used to be registered here as:
        //     GET|POST /api/v1/target-software   (routing_handler)
        //     GET      /api/v1/routing-logs      (routing_handler, reading a table with no writer)
        // Census (2026-10-02): target_software held 0 rows across 16 tenants and NOTHING read its
        // `webhook_url` outside that CRUD — the resource stored a URL and never dispatched it, while
        // `webhooks` (src/webhooks.rs) does dispatch, sign, retry and log. `routing_log` held 0 rows
        // and had NO writer anywhere in the crate, so the "Recent routing log (100)" table could
        // never show a row. Handler, model, both routes, the table and the two console views are
        // retired (migration 088); the one live consumer, the IncentiveSwift config hand-off, now
        // reads `provider_keys` (provider = 'incentiveswift') — the same credential store the
        // CoreSwift connection already uses.
        .route(
            "/api/v1/settings/:key",
            delete(settings_handler::delete_setting),
        )
        // The workspace's OWN sending identity (kanban t_7ac7ceb5). The write is the EXISTING
        // `PUT /api/v1/settings {key:'email_config'}` — the sealed, masked door this pair merely
        // reads and tests, so there is one writer and one vocabulary, not a second one.
        .route(
            "/api/v1/settings/email-config",
            get(settings_handler::get_email_config).delete(settings_handler::delete_email_config),
        )
        .route(
            "/api/v1/settings/email-config/test",
            post(settings_handler::test_email_config),
        )
        // Portfolio companies
        .route(
            "/api/v1/portfolio-companies",
            get(portfolio_handler::list_portfolio_companies)
                .post(portfolio_handler::create_portfolio_company),
        )
        .route(
            "/api/v1/portfolio-companies/:id",
            get(portfolio_handler::get_portfolio_company)
                .put(portfolio_handler::update_portfolio_company)
                .delete(portfolio_handler::delete_portfolio_company),
        )
        // Admin endpoints (cross-app portfolio sync + impersonation)
        .route(
            "/api/v1/admin/portfolio-sync",
            post(crate::handlers::admin_handler::portfolio_sync),
        )
        .route(
            "/api/v1/internal/portfolio-sync",
            post(crate::handlers::portfolio_sync_handler::portfolio_sync_internal),
        )
        .route(
            "/api/v1/admin/impersonate",
            post(crate::handlers::admin_handler::impersonate),
        )
        .route(
            "/api/v1/admin/stop-impersonation",
            post(crate::handlers::admin_handler::stop_impersonation),
        )
        .route(
            "/api/v1/admin/tenants/:id/users",
            post(crate::handlers::admin_handler::list_tenant_users),
        )
        // Add a teammate to an existing workspace (2026-10-18). The route above only LISTS a
        // workspace's people, so the panel had no way to add one and the credentials-mint failure
        // mode ("the account exists, the mail never went, nobody knows the password") had no remedy.
        .route(
            "/api/v1/admin/users",
            post(crate::handlers::admin_handler::create_tenant_user),
        )
        // Move an existing teammate to another role (2026-10-18). The panel could add a teammate
        // and then never correct the role it had put them on, so a wrong role needed direct SQL.
        .route(
            "/api/v1/admin/users/:id/role",
            post(crate::handlers::admin_handler::set_tenant_user_role),
        )
        // Remove a teammate (2026-10-23). The panel could add one and correct a role but never take
        // one out, so a duplicate invite or someone who had left kept a live login for ever - the
        // only remedy was direct SQL. DELETE by id, guarded in the handler (self / last admin /
        // protected addresses) and deactivating instead of deleting when the teammate owns leads.
        .route(
            "/api/v1/admin/users/:id",
            delete(crate::handlers::admin_handler::delete_tenant_user),
        )
        // Re-issue a teammate's login details (2026-11-04). The panel could add a teammate, correct
        // a role and remove one, but when the credentials mail never arrived there was no action
        // anywhere: the operator's only remedy was delete-and-re-mint, which throws away every lead
        // and ticket attached to that user id. Mints a new password and mails it through the same
        // credentials mailer the two create doors use.
        .route(
            "/api/v1/admin/users/:id/resend-credentials",
            post(crate::handlers::admin_handler::resend_tenant_user_credentials),
        )
        .route(
            "/api/v1/admin/tenants/:id/feature-overrides",
            get(crate::handlers::admin_handler::get_tenant_feature_overrides),
        )
        .route(
            "/api/v1/admin/tenants/:id/feature-override",
            post(crate::handlers::admin_handler::set_tenant_feature_override),
        )
        .route(
            "/api/v1/admin/kinetic-cards",
            get(crate::handlers::admin_handler::admin_list_all_cards),
        )
        // Super Admin dashboard counters. The served console's `renderSuperAdmin()` has always read
        // this path; until now nothing served it (404 => the dashboard showed four zeros).
        .route(
            "/api/v1/admin/stats",
            get(crate::handlers::admin_handler::admin_stats),
        )
        // Bulk operations
        .route("/api/v1/bulk/leads", post(bulk_handler::bulk_delete_leads))
        .route(
            "/api/v1/bulk/affiliates",
            post(bulk_handler::bulk_delete_affiliates),
        )
        .route("/api/v1/bulk/users", post(bulk_handler::bulk_delete_users))
        .route(
            "/api/v1/bulk/products",
            post(bulk_handler::bulk_delete_products),
        )
        // SEO endpoints — public sitemap + robots, admin config
        .route("/api/v1/seo/sitemap.xml", get(seo_handler::sitemap_xml))
        .route("/robots.txt", get(seo_handler::robots_txt))
        .route(
            "/api/v1/seo/settings",
            get(seo_handler::get_seo_settings).put(seo_handler::update_seo_settings),
        )
        .route("/api/v1/seo/inject", get(seo_handler::seo_inject_tags))
        // Site Config — consolidated (admin only)
        .route(
            "/api/v1/admin/site",
            get(site_handler::get_site).put(site_handler::update_site),
        )
        // Site settings management (admin only)
        .route(
            "/api/v1/admin/sites",
            get(site_settings_handler::list_site_settings),
        )
        .route(
            "/api/v1/admin/sites/:slug",
            get(site_settings_handler::get_site_settings)
                .put(site_settings_handler::update_site_settings),
        )
        // Admin plan management
        .route("/admin/plans", get(admin_plans_page))
        .route(
            "/api/v1/admin/plans/:id/templates",
            get(template_gating_handler::get_plan_templates)
                .put(template_gating_handler::update_plan_templates),
        )
        .route(
            "/api/v1/admin/plans",
            get(crate::handlers::plan_handler::admin_list_all_plans)
                .post(crate::handlers::plan_handler::admin_create_plan_json),
        )
        .route(
            "/api/v1/admin/plans/assign",
            post(crate::handlers::plan_handler::admin_assign_plan),
        )
        // Feature registry / entitlements (kanban t_35acff73): read the whole key × plan matrix,
        // set one entitlement, or gap-fill the top tier — all three from the admin panel.
        .route(
            "/api/v1/admin/plans/registry",
            get(crate::handlers::plan_handler::admin_plan_registry),
        )
        .route(
            "/api/v1/admin/plans/entitlement",
            put(crate::handlers::plan_handler::admin_set_entitlement),
        )
        .route(
            "/api/v1/admin/plans/grant-top-tier",
            post(crate::handlers::plan_handler::admin_grant_top_tier),
        )
        // Re-open every stored payment page NOW (2026-11-13). A link is proven once, when it is
        // pasted; nothing looked again, so a page retired by the provider left the plan reading
        // sellable while a buyer pressed Upgrade onto a dead page. Read-only, platform-admin.
        .route(
            "/api/v1/admin/plans/payment-pages/check",
            post(crate::handlers::plan_handler::check_plan_payment_pages),
        )
        .route(
            "/api/v1/admin/plans/:id/features",
            put(crate::handlers::plan_handler::admin_update_plan_features),
        )
        // Retire a plan from the catalogue WITHOUT deleting it (2026-11-15). A plan a workspace sits
        // on cannot be deleted (`tenant_plan_subscriptions.plan_id` is ON DELETE NO ACTION) and that
        // refusal told the operator to "switch the plan off instead" — a control `plans` had no column
        // for. This is that switch: `is_active = false` hides the plan from the anonymous price list
        // while every workspace already on it keeps its limits and its features.
        .route(
            "/api/v1/admin/plans/:id/listing",
            put(crate::handlers::plan_handler::set_plan_listing),
        )
        .route(
            "/api/v1/admin/plans/:id",
            get(crate::handlers::plan_handler::get_plan)
                .put(crate::handlers::plan_handler::update_plan)
                .delete(crate::handlers::plan_handler::delete_plan_admin),
        )
        // Provider keys management
        .route(
            "/api/v1/provider-keys",
            get(provider_keys_handler::list_provider_keys)
                .post(provider_keys_handler::upsert_provider_key),
        )
        .route(
            "/api/v1/provider-keys/:provider",
            delete(provider_keys_handler::delete_provider_key),
        )
        .route(
            "/api/v1/available-providers",
            get(provider_keys_handler::list_available_providers),
        )
        .route(
            "/api/v1/provider-keys/:provider/test",
            post(coreswift_integration_handler::test_provider_connection),
        )
        // API keys (kanban t_7863696b): the durable bearer credential a customer pastes into an
        // external caller (the fleet MCP server). Tenant-scoped in every handler — each binds the
        // caller's OWN tenant, so there is no id in the path to spoof across workspaces.
        .route(
            "/api/v1/api-keys",
            get(api_keys::list_api_keys).post(api_keys::create_api_key),
        )
        .route(
            "/api/v1/api-keys/:id/reveal",
            post(api_keys::reveal_api_key),
        )
        .route(
            "/api/v1/api-keys/:id/regenerate",
            post(api_keys::regenerate_api_key),
        )
        .route("/api/v1/api-keys/:id", delete(api_keys::revoke_api_key))
        // THE FLEET-STANDARD MINT SURFACE (kanban t_164fbcc3, plan §P1): the same five arms every
        // product serves at the same paths, so one provisioning step can mint for a principal in
        // any app. A thin door over `handlers::api_keys` — one writer, one audit trail — plus the
        // platform-admin arm that mints into ANOTHER account (`account_id`). See
        // `src/personal_api_keys.rs` for the tenancy rules and why the creator is never the admin.
        .route(
            "/api/personal-api-keys",
            get(personal_api_keys::list).post(personal_api_keys::create),
        )
        .route(
            "/api/personal-api-keys/:id",
            delete(personal_api_keys::revoke),
        )
        .route(
            "/api/personal-api-keys/:id/rotate",
            post(personal_api_keys::rotate),
        )
        .route(
            "/api/personal-api-keys/:id/reveal",
            post(personal_api_keys::reveal),
        )
        // The CoreSwift visual field mapper's SOURCE describe endpoint (spec
        // /opt/swift/docs/coreswift-data-mapping-spec-2026-11-13.md §2). Generic module
        // `src/integration_schema.rs` (fleet-canonical); the app-specific config is `pub const
        // SCHEMA` at crate root. ADMIN ONLY — a plain `require_auth` mount (not under /api/v1/admin/),
        // so the handler owns the role check with `auth.is_admin`; a missing credential is refused
        // 401 by the boundary first.
        .route(
            "/api/v1/integration/schema",
            get(crate::integration_schema::integration_schema),
        )
        // Canonical CoreSwift spoke endpoints (fleet standard 2026-09-20)
        .route(
            "/api/v1/integrations/coreswift/status",
            get(coreswift_integration_handler::coreswift_status),
        )
        .route(
            "/api/v1/integrations/coreswift/lists",
            get(coreswift_integration_handler::coreswift_lists),
        )
        // F-B (kanban t_5a156c82): the per-event delivery state — what is queued, what failed, the
        // ladder attempt and the hub's own last_error for each capture's CRM hand-off.
        .route(
            "/api/v1/integrations/coreswift/events",
            get(coreswift_integration_handler::coreswift_events),
        )
        // F-C (kanban t_93d4e854): the field mapper's LIVE right-hand column — the workspace's own
        // CoreSwift catalogue (standard keys + its active custom fields), read with its BYOK key.
        .route(
            "/api/v1/integrations/coreswift/contact-fields",
            get(coreswift_integration_handler::coreswift_contact_fields),
        )
        // F-C: the WorkflowSwift hand-off's per-event state. Queued in the capture transaction,
        // sent by the outbox worker on the contract ladder; this is the read the console shows.
        .route(
            "/api/v1/integrations/workflowswift/events",
            get(crate::handlers::workflowswift_push::workflowswift_events),
        )
        .route(
            "/api/v1/integrations/coreswift/push",
            post(coreswift_integration_handler::coreswift_push),
        )
        // The lead-sync switch's WRITE door (kanban t_87f66676): the same document the capture doors
        // read, on the route the Integration Center can call. Status already carries the current value.
        .route(
            "/api/v1/integrations/coreswift/sync",
            put(coreswift_integration_handler::coreswift_sync_put),
        )
        // The connection nobody has to make (kanban t_b7ec3e0d): a company we own both sides of
        // connects itself — the hub key is minted, sealed and verified — with no key pasted.
        .route(
            "/api/v1/integrations/coreswift/connect",
            post(coreswift_integration_handler::coreswift_connect),
        )
        // Tag→list routing (kanban t_83b97e41): one workspace, two populations. A lead's own tag
        // picks which CoreSwift list it lands in — the enabled rules are evaluated in array order
        // and the FIRST match wins. GET reads the set, PUT replaces it atomically, on the route the
        // Integration Center's Mappings module calls.
        .route(
            "/api/v1/integrations/coreswift/mappings",
            get(coreswift_integration_handler::coreswift_mappings_get)
                .put(coreswift_integration_handler::coreswift_mappings_put),
        )
        // Payment provider & checkout management
        .route(
            "/api/v1/payment-providers",
            get(checkout_handler::list_payment_providers)
                .post(checkout_handler::upsert_payment_provider),
        )
        .route(
            "/api/v1/payment-providers/:provider_type",
            delete(checkout_handler::delete_payment_provider)
                // Pause/resume WITHOUT destroying the stored key and signing secret. Every read of
                // `payment_providers` filters `is_active = true`, so this is the whole on/off
                // switch for taking money and it previously had no writer at all.
                .patch(checkout_handler::set_payment_provider_active),
        )
        // kanban t_6a192c06 — the operator's own key check. A read-only Stripe call that answers
        // whether a key works BEFORE a customer finds out for them.
        .route(
            "/api/v1/payment-providers/:provider_type/test",
            post(checkout_handler::test_payment_provider),
        )
        .route(
            "/api/v1/checkout/create",
            post(checkout_handler::create_checkout_session),
        )
        // Can this installation take money right now? The dashboard's plan card reads it before it
        // invites a press, so a customer is never sent to a button the install cannot honour.
        .route(
            "/api/v1/checkout/status",
            get(checkout_handler::checkout_status),
        )
        .route(
            "/api/v1/checkout/sessions",
            get(checkout_handler::list_checkout_sessions),
        )
        .route(
            "/api/v1/checkout/session/:id",
            get(checkout_handler::get_checkout_session_public),
        )
        // A workspace ASKS to be moved onto a paid plan (migration 112). This exists because an
        // install with NO payment provider refuses every purchase, and before these routes the
        // customer's ask was an alert that vanished on reload — nothing the operator could see.
        // The two admin arms answer 403 to anyone who is not the platform operator.
        .route(
            "/api/v1/plan-requests",
            get(plan_request_handler::list_mine).post(plan_request_handler::create),
        )
        // The customer's OWN ask can be taken back while it is still unanswered (2026-10-19). The row
        // is the record the operator acts on — and `done` MOVES the workspace onto the plan — so an
        // ask that is no longer wanted must not sit in the queue waiting to be granted.
        .route(
            "/api/v1/plan-requests/:id",
            delete(plan_request_handler::withdraw),
        )
        .route(
            "/api/v1/admin/plan-requests",
            get(plan_request_handler::admin_list),
        )
        .route(
            "/api/v1/admin/plan-requests/:id",
            put(plan_request_handler::admin_update),
        )
        // INVOICES (2026-11-23). Card payments are off, so a plan request is the buying path and
        // `admin/billing-settings` says how to send money — but nothing stored what a customer OWED
        // or had PAID. The tenant door is scoped by the token; the `/api/v1/admin/` pair is gated to
        // a platform operator by `auth::global_auth` AND states the predicate in each handler.
        .route("/api/v1/invoices", get(invoice_handler::list_mine))
        .route(
            "/api/v1/admin/invoices",
            get(invoice_handler::admin_list).post(invoice_handler::admin_create),
        )
        .route(
            "/api/v1/admin/invoices/:id",
            put(invoice_handler::admin_update),
        )
        // A workspace asks for HELP (migration 122, cron 2026-11-06). The fleet's other five apps
        // all give a signed-in customer an in-product way to reach the team; this one's refusals
        // told the customer to "contact support" and offered nothing to contact. `plan_requests`
        // cannot carry it (its queue resolves by moving a plan), so a help request has its own row,
        // its own answer, and the same operator-queue shape.
        .route(
            "/api/v1/support-requests",
            get(support_request_handler::list_mine).post(support_request_handler::create),
        )
        // A message from the LOGIN page: the visitor is not signed in, so this arm takes no
        // credential and attaches the row to no workspace (migration 123). See the handler's own
        // docs for the measured dead-end this closes.
        .route(
            "/api/v1/public/support-request",
            post(support_request_handler::create_public),
        )
        // Reading the ANSWER to a message filed from the login page (2026-11-06). The visitor is
        // not signed in, so the answer cannot sit behind a session: the reference plus the address
        // they filed with ARE the credential, and anything else answers one neutral 404.
        .route(
            "/api/v1/public/support-answer",
            post(support_request_handler::public_answer),
        )
        .route(
            "/api/v1/admin/support-requests",
            get(support_request_handler::admin_list),
        )
        .route(
            "/api/v1/admin/support-requests/:id",
            put(support_request_handler::admin_update),
        )
        // Payment webhooks ARE registered: `/api/v1/webhooks/stripe` sits at the top of this
        // router with its own signature verification (kanban t_6e746b75 shipped it together with the
        // checkout flow), and the create arm above writes the `pending` checkout_sessions row the
        // completion arm keys off. Measured live on the deployed binary 2026-10-15 (t_9522f289):
        // no provider row -> 424 `payment_provider_not_configured` (was 503 until 2026-11-07 — a config
        // fault, not an outage); a Stripe row whose key Stripe
        // refuses -> 424 `checkout_session_failed` carrying the provider's own sentence; a valid key
        // -> 201 plus the session row. The arm's only 501 is the explicit `checkout_not_implemented`
        // arm for a configured provider that is NOT Stripe (kanban t_6e746b75), so "there is no live
        // checkout" was never the state. The routes below are tenancy, not payments.
        // A workspace's OWN name (2026-11-10). `tenants.name` had exactly one writer — the
        // admin-gated `PUT /api/v1/tenants/:id` — so a customer whose business name was entered
        // wrong at signup could never correct it, and no screen even showed it to them. Owner-only
        // (`rename_own_workspace`), and it never touches the slug: that is the public funnel
        // address, so a rename can never break a link already in circulation.
        .route(
            "/api/v1/workspace",
            axum::routing::patch(tenant_handler::rename_own_workspace),
        )
        // Tenant management
        .route(
            "/api/v1/tenants",
            get(tenant_handler::list_tenants).post(tenant_handler::create_tenant),
        )
        .route(
            "/api/v1/tenants/:id",
            get(tenant_handler::get_tenant)
                .put(tenant_handler::update_tenant)
                .delete(tenant_handler::delete_tenant),
        )
        // Static segment registered alongside `:id`; axum matches the literal first, so
        // /tenants/bulk-delete can never be read as a tenant id.
        .route(
            "/api/v1/tenants/bulk-delete",
            post(tenant_handler::bulk_delete_tenants),
        )
        .route(
            "/api/v1/tenants/:id/plan",
            post(tenant_handler::assign_plan),
        )
        // The repair door for a workspace that has no login at all (2026-11-14). Every other console
        // action is keyed on a user id, so a 0-user workspace had no repair short of SQL; this mints
        // its first owner and mails the credentials. It refuses once any user exists.
        .route(
            "/api/v1/tenants/:id/owner",
            post(tenant_handler::create_owner_login),
        )
        // RETIRED (kanban t_d2606968): `POST /api/v1/internal/sync-plan-tag` was registered here
        // (`sync_plan_tag_handler::sync_plan_tag`). The card's open question — which FunnelSwift plan
        // + tag a sibling's plan should map to — was settled by measurement: there is nothing to map
        // TO. `plan_tag_mappings` is read by NO code path (its only readers are its own list/sync CRUD
        // handlers — `GET|POST /api/v1/plan-tag-mappings*`, since retired together with the table in
        // kanban t_dc418458), and the sibling→affiliate link
        // the hook was meant to feed already exists as the per-app system tag
        // (`tags.source_app` + `tags.plan_id`, e.g. "ADASwift — Free"), consumed through
        // `affiliate_products.system_tag_id` and resolved at credit time by
        // `affiliate_tracking_handler::handle_affiliate_upgrade_event` (by source_app). A sibling plan
        // name can never resolve here either: `tags.plan_id` must reference a plan in THIS service, and
        // the `enforce_tags_point_at_free_plans` trigger admits free plans only. So the notify was a
        // no-op by construction; the sender is deleted in ADASwift's own lane. Same class as
        // `sync-affiliate-plan` immediately below (kanban t_141162e7).
        // RETIRED (kanban t_141162e7): `POST /api/v1/internal/sync-affiliate-plan` used to be
        // registered here (`affiliate_product_handler::handle_cross_app_plan_sync`). Two recorded
        // decisions left it nothing legitimate to do — the ONE WRITER contract (t_6d326447) makes
        // it require a plan that exists in THIS service's `plans` table (no sibling plan can), and
        // migration 070 forbids an affiliate product for a paid plan, so a sibling free row is
        // FunnelSwift-owned anyway. The catalogue is FunnelSwift-owned; the three senders
        // (ADASwift, IncentiveSwift, WorkflowSwift) were deleted in the same change.
        // THE AFFILIATE PROGRAMME'S STATUS RECEIVER (kanban t_15c98d09):
        // `POST /api/internal/events/user-upgraded`. Both sibling apps that seat a plan on an account
        // this platform provisioned (MissedCall Respondr, ADASwift) call it from their own payment
        // path, signed with HMAC-SHA256 over `timestamp.body`; the handler verifies on the RAW bytes
        // before parsing anything, fails closed (401) on a bad signature and 503 when no secret is
        // configured. Deliberately OUTSIDE `/api/v1`: the credential is the signature, not a session
        // and not `x-internal-key`. Money does NOT travel here — the dated movement is all this
        // writes — which is why it is separate from the credit door below.
        .route(
            "/api/internal/events/user-upgraded",
            post(crate::handlers::affiliate_event_handler::user_upgraded),
        )
        .route(
            "/api/v1/internal/affiliate/upgrade-event",
            post(affiliate_tracking_handler::handle_affiliate_upgrade_event),
        )
        // David, 2026-10-03: automate the rate rising on customers brought / apps per customer. Internal,
        // like its sibling above: it is a scheduled recompute, not a user action. Idempotent, and it only
        // writes the standing rate — see the handler for why that matters.
        .route(
            "/api/v1/internal/affiliate/apply-rate-bands",
            post(affiliate_rate_band_handler::apply_rate_bands),
        )
        // David, 2026-10-03: the bands are seeded policy, not code — these four are the panel the
        // migration and the admin guide both already promise. Admin-gated in the handler.
        .route(
            "/api/v1/affiliate-rate-bands",
            get(affiliate_rate_band_handler::list_bands)
                .post(affiliate_rate_band_handler::create_band),
        )
        .route(
            "/api/v1/affiliate-rate-bands/:id",
            put(affiliate_rate_band_handler::update_band)
                .delete(affiliate_rate_band_handler::delete_band),
        )
        .route(
            "/api/v1/admin/email-templates/types",
            get(email_template_handler::list_template_types),
        )
        .route(
            "/api/v1/admin/email-templates",
            get(email_template_handler::list_templates)
                .post(email_template_handler::create_template),
        )
        .route(
            "/api/v1/admin/email-templates/:id",
            get(email_template_handler::get_template)
                .put(email_template_handler::update_template)
                .delete(email_template_handler::delete_template),
        )
        .route(
            "/api/v1/admin/email-config",
            get(email_template_handler::get_email_config)
                .post(email_template_handler::update_email_config),
        )
        .route(
            "/api/v1/admin/email-config/test",
            post(email_template_handler::test_email_config),
        )
        .route(
            "/api/v1/admin/email-log",
            get(email_template_handler::email_log),
        )
        // The ACTION beside that history (cron 2026-10-31). The log tells the operator a customer's
        // credentials mail was refused; until this route there was nothing to do about it from the
        // panel — the customer who receives no mail from us cannot complete "forgot password"
        // either. This mints a fresh reset token for that address and sends the app's own
        // password_reset template through the same sender the public flow uses.
        .route(
            "/api/v1/admin/email-log/send-reset",
            post(email_template_handler::admin_send_reset),
        )
        // OCR - business card parsing
        //
        // The envelope is RAISED for this route alone: the customer app offers a 12 MB photo
        // (`ocr::MAX_PHOTO_BYTES`) and base64 puts that at 16 MB of JSON, so axum's default 2 MB
        // read limit refused every photo a phone takes. Measured 2026-10-30 on the live origin: a
        // 3 MB photo answered 413 "The maximum size is 2 MB" and wrote no `ocr_scans` row.
        .route(
            "/api/v1/ocr/parse-card",
            post(ocr::handle_parse_card)
                .layer(axum::extract::DefaultBodyLimit::max(ocr::MAX_BODY_BYTES)),
        )
        // The caller's own scan history (migration 120, cron 2026-10-29). A metered, sold
        // feature whose allowance the plan strip shows must be auditable by the customer; the
        // read is tenant-scoped in the handler, so there is no id in the path to spoof.
        .route("/api/v1/ocr/scans", get(ocr::list_scans))
        // LinkedIn - profile lookup. The three `/api/v1/linkedin/auth*` routes that lived here are
        // RETIRED (2026-11-10): they were an inert stub — `store_linkedin_auth` ignored its payload
        // and answered `{"message":"LinkedIn auth stored"}`, the status arm answered a constant
        // `not_configured`, and the delete arm a constant `deleted`, so every caller was told it had
        // worked and `linkedin_auths` (migration 009) stayed at 0 rows. Nothing in this app, its
        // mirror or its docs called them: connecting a real LinkedIn account needs an OAuth
        // credential this install does not hold, so the honest surface is the URL-only lookup below
        // (which states its own limits) — not a save that saves nothing.
        .route(
            "/api/v1/leads/linkedin-lookup",
            post(linkedin::handle_linkedin_lookup),
        )
        .route(
            "/api/v1/web-to-lead/configs",
            get(web_to_lead_handler::list_web_to_lead_configs)
                .post(web_to_lead_handler::create_web_to_lead_config),
        )
        .route(
            "/api/v1/web-to-lead/configs/:id",
            put(web_to_lead_handler::update_web_to_lead_config)
                .delete(web_to_lead_handler::delete_web_to_lead_config),
        )
        .route(
            "/api/v1/web-to-lead/configs/:id/embed",
            get(web_to_lead_handler::get_web_to_lead_embed),
        )
        // Kinetic bio-links
        .route(
            "/api/v1/kinetic/destinations",
            get(destinations_handler::list_destinations),
        )
        .route(
            "/api/v1/kinetic/cards",
            get(kinetic_handler::list_cards).post(kinetic_handler::create_card),
        )
        // Kinetic 2 (crates/kinetic-cards) card creation from a catalogue template: the console's
        // Kinetic 2 template picker calls this (body: template + title). The rest of the v2
        // editor API (PUT /api/kinetic/cards/:id/content, draft, publish, slug) is merged from
        // the crate at the end of this router (crate::kinetic_v2::router).
        .route(
            "/api/kinetic/cards",
            post(crate::kinetic_v2::create_v2_card),
        )
        // The card editor's block preview: the SAME renderer the public page uses, on the editor's
        // unsaved blocks (kanban t_114b706b). Authenticated — it sits in this group.
        .route(
            "/api/v1/kinetic/preview-blocks",
            post(kinetic_handler::preview_blocks),
        )
        // The page editor's live address check (kanban t_c2b6713d): the same normalisation the card
        // save uses, so the Search panel never says "available" for a name the save would refuse.
        .route(
            "/api/v1/kinetic/cards/availability",
            get(kinetic_handler::check_card_slug_availability),
        )
        .route(
            "/api/v1/kinetic/cards/:id",
            put(kinetic_handler::update_card).delete(kinetic_handler::delete_card),
        )
        // Derive a whole readable palette (monochromatic | analogous) from one base colour and SAVE
        // it (David 2026-12-05). Same credential boundary as the card itself: the tenant is the
        // caller's, and the route is therefore API-key reachable like every other card write.
        .route(
            "/api/v1/kinetic/cards/:id/palette",
            post(kinetic_handler::apply_palette),
        )
        .route(
            "/api/v1/kinetic/cards/:id/buttons",
            get(kinetic_handler::list_buttons).post(kinetic_handler::create_button),
        )
        .route(
            "/api/v1/kinetic/cards/:id/password",
            put(kinetic_handler::set_card_password),
        )
        // Consent + age half of the same `has_card_gating` feature: `gating` is the
        // plan-gated owner setter, `gate` is the anonymous viewer's confirmation
        // (public — see `is_public` in auth/global_auth.rs).
        .route(
            "/api/v1/kinetic/cards/:id/gating",
            put(kinetic_handler::set_card_gating),
        )
        .route(
            "/api/v1/kinetic/cards/:id/gate",
            post(kinetic_handler::confirm_card_gate),
        )
        // Consent + age half of the SAME feature on a MINI PAGE (kanban t_78c342b5): the owner
        // sets the gates through the existing PUT /api/v1/funnels/:id, and this is the anonymous
        // viewer's confirmation/refusal (public — see `is_public` in auth/route_policy.rs).
        .route(
            "/api/v1/funnels/:id/gate",
            post(funnel_handler::confirm_funnel_gate),
        )
        .route(
            "/api/v1/kinetic/buttons/:id",
            delete(kinetic_handler::delete_button),
        )
        .route("/api/v1/kinetic/metrics", get(kinetic_handler::get_metrics))
        .route(
            "/api/v1/kinetic/subdomain",
            get(kinetic_handler::get_subdomain).put(kinetic_handler::set_subdomain),
        )
        .route(
            "/api/v1/kinetic/custom-domain",
            get(kinetic_handler::get_custom_domain).put(kinetic_handler::set_custom_domain),
        )
        // The address step (David, 2026-12-09 — kanban t_25c4a0d0): one read for the onboarding
        // screen and Settings, a live availability check for the field as it is typed, and the
        // custom-domain proof that a name really points at this workspace.
        .route("/api/v1/kinetic/address", get(kinetic_handler::get_address))
        // The HOME CARD setting (David, 2026-12-30): kntcrd.com/<username> redirects to the card
        // picked here (default: the workspace's first card). Read + set, API-key reachable.
        .route(
            "/api/v1/kinetic/home-card",
            get(kinetic_handler::get_home_card).put(kinetic_handler::set_home_card),
        )
        // Brand palette (David, 2026-12-30 — the Colours panel): the workspace's 2-3 brand
        // colours, saved once and applied to every card that has not opted out (ignore_palette);
        // palette-fill derives every colour from them for the editor's "Fill every part" button.
        .route(
            "/api/v1/kinetic/brand-palette",
            get(kinetic_handler::get_brand_palette).put(kinetic_handler::set_brand_palette),
        )
        .route(
            "/api/v1/kinetic/palette-fill",
            post(kinetic_handler::palette_fill),
        )
        .route(
            "/api/v1/kinetic/subdomain/availability",
            get(kinetic_handler::check_subdomain_availability),
        )
        .route(
            "/api/v1/kinetic/custom-domain/verify",
            post(kinetic_handler::verify_custom_domain),
        )
        .route(
            "/api/v1/kinetic/site-meta",
            get(kinetic_handler::get_site_meta).put(kinetic_handler::set_site_meta),
        )
        .route("/api/v1/kinetic/themes", get(theme_endpoint::list_themes))
        // The block palette the card editor's "Add element" box reads, and the image-block
        // upload pair (David, 2026-12-12). Every one takes the workspace from the credential.
        .route(
            "/api/v1/kinetic/block-palette",
            get(kinetic_handler::block_palette),
        )
        .route(
            "/api/v1/kinetic/block-images",
            post(block_image_handler::upload),
        )
        .route(
            "/api/v1/kinetic/templates",
            get(theme_endpoint::list_templates),
        )
        // Funnel routes
        .route(
            "/api/v1/funnels",
            get(funnel_handler::list_funnels).post(funnel_handler::create_funnel),
        )
        .route(
            "/api/v1/funnels/:id",
            get(funnel_handler::get_funnel)
                .put(funnel_handler::update_funnel)
                .delete(funnel_handler::delete_funnel),
        )
        // Fork one of this workspace's own funnels (2026-11-27): the copy keeps the page copy and
        // starts paused, on a fresh link.
        .route(
            "/api/v1/funnels/:id/duplicate",
            post(funnel_handler::duplicate_funnel),
        )
        // QR codes for kinetic cards
        .route(
            "/api/v1/kinetic/qr",
            get(qr_handler::list_qr_codes).post(qr_handler::create_qr_code),
        )
        .route(
            "/api/v1/kinetic/qr/:id",
            put(qr_handler::update_qr_code).delete(qr_handler::delete_qr_code),
        )
        .route("/api/v1/kinetic/qr/:id/svg", get(qr_handler::get_qr_svg))
        .route("/api/v1/kinetic/qr/:id/png", get(qr_handler::get_qr_png))
        // Analytics + UTM
        .route(
            "/api/v1/card-analytics/:card_id",
            get(crate::handlers::card_analytics_handler::get_card_analytics),
        )
        .route(
            "/api/v1/card-analytics/:card_id/utm",
            put(crate::handlers::card_analytics_handler::update_card_utm),
        )
        .route(
            "/api/v1/card-analytics/:card_id/tracking-url",
            get(crate::handlers::card_analytics_handler::get_card_tracking_url),
        )
        .route(
            "/api/v1/analytics/overview",
            get(crate::handlers::card_analytics_handler::get_tenant_analytics),
        )
        // Insights / analytics
        .route(
            "/api/v1/insights",
            get(insight_handler::get_dashboard_insights),
        )
        .route(
            "/api/v1/campaigns",
            get(campaigns_handler::list_campaigns).post(campaigns_handler::create_campaign),
        )
        .route(
            "/api/v1/campaigns/:id",
            get(campaigns_handler::get_campaign)
                .put(campaigns_handler::update_campaign)
                .delete(campaigns_handler::delete_campaign),
        )
        // Mobile app (CAMPAIGNS-API.md): the finished message text for a lead + campaign.
        .route(
            "/api/v1/campaigns/:id/message",
            post(campaigns_handler::campaign_message),
        )
        .route(
            "/api/v1/incentiveswift/config",
            get(incentiveswift_handler::get_incentiveswift_config),
        )
        // The WEB screen's door: same tenant key, resolved server-side, so the browser never holds a
        // bearer that can read the whole loyalty account. Returns links ready to send.
        .route(
            "/api/v1/incentiveswift/campaigns",
            get(incentiveswift_handler::list_incentiveswift_campaigns),
        )
        .route(
            "/api/v1/web-to-lead",
            post(web_to_lead_handler::handle_web_to_lead),
        )
        // ── Mailgun inbound delivery (kanban t_5592e079, ported from ADASwift) ──────────────
        // ANONYMOUS BY NECESSITY: the provider posts here with no session; the credential is the
        // per-domain signing key the handler verifies itself (and an unsigned delivery is stored
        // as nothing). The 25 MB ceiling sits on the route because a message carrying an
        // attachment is posted as multipart with the file's bytes, and the deadline middleware
        // above buffers a body at axum's 2 MB default unless the path is named there too — see
        // `body_deadline`'s own arm for this path.
        .route(
            "/api/v1/webhooks/mailgun/inbound",
            post(crate::private_email::webhook_handler::inbound_webhook)
                .layer(axum::extract::DefaultBodyLimit::max(25 * 1024 * 1024)),
        )
        // The mail provider's DELIVERY events (2026-11-22): hard bounces, complaints and list
        // unsubscribes. Anonymous for the same reason as the inbound route — the provider posts
        // with no session — and the credential is the secret carried IN THE PATH, compared in
        // constant time inside the handler (see `compliance_events`). Before this route existed
        // the account had no webhook registered on any domain, so a hard-bounced address stayed
        // unsuppressed and the next notice mailed it again.
        .route(
            "/api/v1/webhooks/mailgun/events/:token",
            post(crate::compliance_events::events_webhook)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        // SendGrid Inbound Parse — the OTHER receiver a domain can pick. Measured 2026-11-14: the
        // handler and its named router existed and the console handed a SendGrid-hosted customer a
        // `…/api/v1/webhooks/sendgrid/inbound/<token>` URL, but nothing mounted the router, so that
        // URL answered a router 404 and the inbox could receive nothing. SendGrid signs nothing, so
        // the unguessable per-domain token IN THE PATH is the credential — hence the PUBLIC_ROUTES
        // entry beside the Mailgun one.
        .nest(
            "/api/v1/webhooks/sendgrid",
            crate::private_email::webhook_handler::sendgrid_router(body_read_deadline),
        )
        // The /download-app page's iOS "Notify me" form. Anonymous by design (the visitor has no
        // account), so the path is on `auth::route_policy::PUBLIC_ROUTES`; the write has no tenant
        // column and the handler caps every field it accepts.
        .route(
            "/api/v1/mobile-notify",
            post(mobile_notify_handler::notify_mobile_interest),
        )
        // Cross-app push routes
        // NOTE: the CoreSwift LEAD push below is the canonical BYOK handler in
        // coreswift_integration_handler (src/coreswift.rs is the single CoreSwift client).
        // The legacy env/internal-shared-key lead implementation was deleted on 2026-09-20.
        .route(
            "/api/v1/push/coreswift",
            post(coreswift_integration_handler::coreswift_push),
        )
        // REMOVED 2026-09-25 (kanban t_5a9e4eb7): POST /api/v1/push/coreswift/user is gone.
        // It POSTed {"name","email","description"} to {CORESWIFT_URL}/api/admin/portfolio-sync
        // with only an x-internal-key header, so every call was refused at CoreSwift's auth and
        // the route answered 200 {"status":"error","coreswift_status":401} (measured live:
        // CoreSwift 401 {"message":"Authentication required"} on the same body + real key).
        // That CoreSwift router is gated on platform-admin authority
        // (auth::platform_admin::require_platform_admin_middleware, kanban t_d5cf6cad) — a gate
        // FunnelSwift does not hold and must not be loosened. CoreSwift's internal-key surface
        // cannot create a user at all: every route an internal key reaches is contact- or
        // tenant-scoped and rejects this body (measured: /api/v1/internal/tag-provision -> 422
        // missing field `contact`; /api/internal/tenants/lookup -> 400 slug is required;
        // /api/internal/contacts and /api/internal/tags -> 400 tenant_id required), while the
        // handlers that DO create a user are the platform-admin router, self-serve
        // /api/auth/* register and billing checkout — none of them reachable by a producer.
        // FunnelSwift's shipped CoreSwift story is the BYOK Integration Center
        // (/api/v1/integrations/coreswift/*) plus the lead/contact sync below and in
        // tag_logic.rs; neither needs a CoreSwift *user* minted from FunnelSwift. Nothing in the
        // fleet (SPA, mobile, scripts, sibling app) ever called this route, and the same family's
        // /user legs are stubs that fabricate a "provisioned" reply. Same class and same treatment
        // as /api/v1/push/coreswift/tag (t_ae84b186), ADASwift (t_65084d8b) and
        // MissedCallRespondr (t_8803c75e).
        // REMOVED 2026-09-25 (kanban t_ae84b186): POST /api/v1/push/coreswift/tag is gone.
        // It sent {"event","source_app","tags","tenant_id"} to CoreSwift's
        // /api/v1/webhooks/cross-app/tag-sync, whose TagSyncRequest also requires
        // lead{id,name,email,company}, added_tags, removed_tags and triggered_by — the Json
        // extractor rejected the body before the handler ran, so the route answered
        // {"status":"error","message":"CoreSwift returned status 422"} on EVERY call.
        // A tag-only push has no correct payload: CoreSwift's tag sync is lead/contact-scoped
        // (satisfying it would mean fabricating a CRM contact), its tenant-scoped tag route
        // (/api/internal/tags) needs a tenant that CoreSwift already knows — and FunnelSwift
        // tenant ids are not CoreSwift tenant ids (CoreSwift mints one per FunnelSwift tenant
        // only when a lead first syncs) — and /api/v1/internal/tag-provision writes into a
        // brand-new tenant, not the caller's. Tag sync already works on the canonical path:
        // every lead tag change (POST /api/v1/leads/:id/tags, src/handlers/lead_handler.rs)
        // and plan upgrade (src/tag_logic.rs) fire the full field-complete payload and get 200.
        // Same class and same treatment as the ADASwift (t_65084d8b) and MissedCallRespondr
        // (t_8803c75e) legacy-push removals.
        .route(
            "/api/v1/push/coreswift/health",
            get(coreswift_push::coreswift_health),
        )
        // REMOVED 2026-11-25 (kanban t_739722ac): POST /api/v1/push/workflowswift is gone — it had
        // no caller anywhere. The lead-create flow delivers through `deliver_lead` directly
        // (src/handlers/lead_handler.rs), and zero shipped SPA, template, script, fleet tool or n8n
        // workflow ever posted to this path (the only repo hits were the registration, the handler
        // and one comment). Measured after removal: the path answers 404 exactly like a bogus path,
        // while the sibling /api/v1/push/coreswift (which ops scripts DO call) still answers.
        // Do not re-add without a real producer AND a target route that accepts the body.
        // REMOVED 2026-09-25 (kanban t_0a6a93f1): the rest of this family is gone, because every
        // leg below answered a 200 with a success body built from the request payload and wrote
        // NOTHING anywhere (measured live: 0 rows in workflowswift / adaswift / coreswift_crm for a
        // probe that had been "provisioned"/"synced"). Removal, not rewiring, for each:
        //   * POST /api/v1/push/workflowswift/user  — no producer exists to call: WorkflowSwift has
        //     no internal user-provision route at all (t_79d7d1d2 deleted its dead handler and left
        //     a standing do-not-re-add note; cross-app user minting belongs to the CRM hub).
        //   * POST /api/v1/push/workflowswift/tag   — a tag-only push has no correct payload:
        //     WorkflowSwift's /internal/tags/assign needs a WorkflowSwift tenant_id + tag + entity.
        //   * GET  /api/v1/push/workflowswift/health — hardcoded {"connected":true} with no caller,
        //     and WorkflowSwift serves no health route to probe (404 on /health and /api/health).
        //   * POST /api/v1/push/adaswift, /adaswift/user — ADASwift's only FunnelSwift-facing route
        //     is /api/v1/internal/provision, whose request contract requires name+email+**domain**+
        //     plan_tier (it writes a website record); FunnelSwift leads carry no domain and no
        //     shipped surface asks for ADA provisioning, so there is no correct payload here either.
        //     (t_65084d8b / t_8803c75e / t_ae84b186 / t_5a9e4eb7 are the same class and treatment.)
        //   * GET  /api/v1/push/adaswift/health    — same constant, and ADASwift gates every /api/*
        //     path (401), so nothing truthful to report.
        //   * GET  /affiliate-admin.html    — `.nest_service("/affiliate-admin.html",
        //     ServeDir::new("/var/www/funnelswift/affiliate-admin.html"))`: that host path exists nowhere in
        //     the container and is not one of its mounts, so the mount answered 404 for EVERY caller, with
        //     and without a valid admin token, exactly like a bogus path (t_4e2d6270 measured both). The
        //     file it pointed at was itself retired by t_24843ee0 (0 inbound refs; its getToken() read a
        //     session key nothing in the fleet writes) and its product CRUD is the SPA's Affiliates tab.
        //     Removed by t_4e2d6270: static files in this app are served by nginx, never by the router.
        // Do not re-add one of these without a real caller AND a target route that accepts the body.
        // ── Payment processors (kanban t_a1329c01) ───────────────────────────────────────────
        // Three selectable slots per workspace (Stripe direct, NMI, Electronic Payments), ONE of
        // them active for checkout, a no-charge Test connection per slot, and one signed receiver
        // per provider. The receivers are PUBLIC by necessity — a provider cannot present a session
        // token — and are named in `auth::route_policy::PUBLIC_ROUTES`; every other arm is a console
        // request whose tenant comes from the session.
        .merge(crate::payment_processors::router())
        // GDPR (kanban t_7addc695): the consent ledger, per-person export/erasure and the retention
        // read. Four private `/api/v1/gdpr/*` routes scoped to the caller's own workspace; the public
        // withdrawal door is mounted inline above (its token is the credential).
        .merge(crate::gdpr::router())
        .nest(
            "/api/v1/payment-webhooks",
            crate::payment_processors::webhooks::router(state.clone()),
        )
        // Request-body read deadline (kanban t_488a19d4) — mounted INNERMOST, i.e. added BEFORE
        // `require_auth` below, because in axum the first `.layer()` is the one closest to the
        // handler. Order for a request is therefore Trace -> require_auth -> body deadline ->
        // handler, so an unauthenticated request is answered 401 at t+0.00s and never starts
        // waiting for a body, and a declared body is never buffered before the credential is
        // checked. It bounds every request that DECLARES a body on a body-carrying method and is a
        // no-op on the rest (see `src/body_deadline.rs` for the per-route decision).
        .layer(axum::middleware::from_fn_with_state(
            body_read_deadline,
            crate::body_deadline::body_read_deadline_middleware,
        ))
        // MOUNTED WITH `route_layer`, NOT `layer` (cron 2026-11-05). `Router::layer` wraps the
        // FALLBACK as well as the routes, so before this every path that matched no route answered
        // `401 {"error":"Authentication required"}` — measured live: `GET /api/v1/does-not-exist-xyz`
        // -> 401 here, while IncentiveSwift / ADASwift / MissedCall answer 404 for the same request.
        // Two user-visible consequences: a mistyped deep link or a stale console call looked like an
        // EXPIRED SESSION (the SPA treats a 401 as "sign in again") instead of a page that does not
        // exist, and any route census that probes a path with no credential reads a non-existent
        // route as "present but gated". `route_layer` applies the same middleware to exactly the
        // mounted routes, so a guarded request still answers 401 at t+0.00s while an unmounted path
        // falls through to axum's own 404 — the shape the rest of the fleet already ships.
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::auth::global_auth::require_auth,
        ))
        // Malformed path ids answer the app's JSON 404, not axum's parser sentence (measured
        // 2026-10-26: nine authenticated id reads still said `Invalid URL: UUID parsing failed…`).
        // Placed here — outside `require_auth` and outside every handler — because the `Path<Uuid>`
        // refusal is raised by the handler's own extractor; writing this per handler would mean
        // editing ~70 signatures and any new handler would reintroduce the leak. See
        // `src/path_rejection.rs`.
        .layer(axum::middleware::from_fn(
            crate::path_rejection::path_rejection_is_not_found,
        ))
        // Malformed request BODIES answer the app's JSON too, not axum's deserializer sentence.
        // `error::json_rejection` fixed the three doors that call it by hand; every other handler
        // still takes a plain `Json<T>`, whose refusal is text/plain and makes the console's
        // `await r.json()` throw. Measured live 2026-10-26: `/auth/login` with
        // `{"email": 12345, …}` answered "invalid type: integer `12345`, expected a string".
        // Structural sibling of the id rewrite above; prefix-gated, so the two never collide.
        .layer(axum::middleware::from_fn(
            crate::body_rejection::body_rejection_is_app_json,
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(crate::tracing_redact::RedactMakeSpan)
                .on_response(crate::tracing_redact::RedactOnResponse),
        )
        .with_state(state.clone())
        // Kinetic Cards v2 (crates/kinetic-cards): assets + editor/agent API + Save contact /
        // calendar / QR / tap. Merged AFTER `with_state` (both routers are `Router<()>` here), so
        // the crate's own `editor()` bearer check is its credential boundary — the public page and
        // lead form stay on the app's `/k/:slug` handlers above, which dispatch to v2.
        .merge(crate::kinetic_v2::router(state))
}
