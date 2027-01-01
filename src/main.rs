#![recursion_limit = "512"]
#![allow(dead_code)]
#![allow(clippy::vec_init_then_push)]
#![allow(clippy::large_enum_variant)]
#![allow(clippy::type_complexity)]
#![allow(clippy::needless_return)]

use axum::Router;
use std::net::{IpAddr, SocketAddr};
use tower_http::{
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

mod activity;
mod affiliate_products;
mod api_router;
#[path = "middleware/mod.rs"]
mod app_middleware;
mod app_provision;
mod auth;
mod body_deadline;
mod body_rejection;
mod branding;
mod card_blocks;
// The auto-generated link-preview picture for a card with no image of its own (t_94bee226).
mod card_preview;
mod card_types;
mod color_scheme;
mod commission;
mod commission_cap;
// Email compliance: the do-not-mail list + the public one-click opt-out (kanban B214).
mod compliance;
mod compliance_events;
mod consent_check;
mod coreswift;
mod credential_watch;
mod db;
mod email;
mod email_provider;
mod error;
// Exact-decimal request input for money/rate fields (kanban t_72e1fae7): the typed digits reach
// the numeric(14,4) column through Decimal::from_str, never through an f64.
mod exact_decimal;
mod feature_registry;
mod features;
mod feedback;
// Shared bot traps for the public form doors (honeypot, submit timer, per-IP limit, spam score).
mod form_guard;
mod gdpr;
mod handlers;
mod image_store;
mod report_clock;
// The CoreSwift visual field mapper's SOURCE describe endpoint (fleet-canonical generic module).
mod integration_schema;
mod kinetic_v2;
// Landing pages from blocks, the template library, and private demo sites for prospects.
mod landing;
mod login_throttle;
// FunnelSwift's own MCP door (kanban t_aeefb4fb): POST /mcp, 11 read tools, api_keys credential.
mod mcp;
#[cfg(test)]
mod mcp_guard;
mod models;
// Private inbox + workspaces, ported from ADASwift (kanban t_5592e079).
mod ada_scan;
mod module_registry;
mod path_rejection;
mod payment_processors;
mod payouts;
mod personal_api_keys;
mod plan_movement;
mod plan_resolver;
mod platform_settings;
mod playbooks;
mod private_email;
mod probe_harness;
mod probe_sweep;
mod secret_box;
mod security;
mod smtp;
mod state;
mod storage;
mod system_tenant;
mod tag_logic;
mod templates;
mod tracing_redact;
mod view_switch_host;
// Source-level guard, test-only (never in the release binary): `tenant_id` is NULLABLE on eight
// tables here, and `Row::get` on one of those NULLs PANICS (measured live 2026-11-24, kanban
// t_b7c13d76). See the module for the census.
#[cfg(test)]
mod tenant_decode_guard;
mod webhooks;
mod workspaces;

use crate::db::Database;
use crate::error::Result;
use crate::state::AppState;

/// The ONE app-specific datum for `src/integration_schema.rs` (fleet-canonical generic module).
/// Entity shape is `{key, label, table}` — the generic code introspects `information_schema.columns`
/// for the real column list, so a new column appears automatically with no code change here.
pub const SCHEMA: &integration_schema::AppSchema = &integration_schema::AppSchema {
    app: "funnelswift",
    version: 1,
    entities: &[integration_schema::EntityConfig {
        key: "leads",
        label: "Leads",
        table: "leads",
    }],
};

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize tracing
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "funnelswift=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Load environment variables
    dotenvy::dotenv().ok();

    // ── one-shot operator modes (kanban t_b7ec3e0d) ──────────────────────────────────────────────
    // `funnelswift auto-connect-coreswift [--tenant <uuid>] [--interactive]`
    //
    // The BACKFILL arm of the automatic connection: it walks the workspaces and runs the SAME
    // `coreswift::auto_connect` the sync/signup doors run, so an operator can see the verdict for
    // every workspace (and retry a legacy one deliberately) without touching the database by hand.
    // It never prints a key — only the prefix of the one it minted.
    if std::env::args().nth(1).as_deref() == Some("auto-connect-coreswift") {
        // Operator mode walks EVERY workspace: service scope (kanban t_d7a3b27f).
        return db::service_scope(auto_connect_coreswift_cli()).await;
    }

    // `check-routes` (fleet boot-proof contract): CONSTRUCT the entire router graph and exit, with
    // NO database, NO listener, NO worker and NO migration. axum panics WHILE CONSTRUCTING on an
    // overlapping mount, which compiles clean and dies at startup — and if that happened after
    // `migrate()` the schema would be ahead of the last good image, blocking rollback. So this runs
    // before any pool is dialled and before a single migration can apply.
    if std::env::args().nth(1).as_deref() == Some("check-routes") {
        // POSITIVE CONTROL FIRST: mount one path+method twice on purpose. axum panics while
        // constructing ("Overlapping method route"), which is the ONLY way to prove the instrument
        // can fire — a green from a detector nobody has seen trip is worth nothing.
        if std::env::args().nth(2).as_deref() == Some("--self-test-overlap") {
            let _duplicate = axum::Router::<()>::new()
                .route("/__bootproof", axum::routing::get(|| async { "one" }))
                .route("/__bootproof", axum::routing::get(|| async { "two" }));
            println!("SELFTEST-UNEXPECTED-NO-PANIC");
            return Ok(());
        }
        let database = Database::lazy();
        let state = AppState::new(
            database.pool().clone(),
            database.schema().clone(),
            std::env::var("JWT_SECRET").unwrap_or_else(|_| "boot-proof".to_string()),
            std::env::var("INTERNAL_SYNC_KEY").unwrap_or_else(|_| "boot-proof".to_string()),
            std::env::var("WORKFLOWSWIFT_URL")
                .unwrap_or_else(|_| "http://localhost:8085".to_string()),
            std::env::var("CORESWIFT_URL").unwrap_or_else(|_| "http://localhost:8084".to_string()),
        );
        let deadline = body_deadline::BodyReadDeadline::from_env();
        let door = mcp::build_door(state.clone())
            .map_err(|e| std::io::Error::other(format!("MCP door refused: {e}")))?;
        let _router = create_router(state, deadline, door);
        println!("ROUTES-OK");
        return Ok(());
    }

    // Initialize database
    let database = Database::new().await?;

    // Contract v1 (kanban t_42b44773): seal any LEGACY plaintext webhook signing secret BEFORE the
    // migration that installs the fail-closed CHECK constraint on `webhooks.secret` (159). After
    // the constraint exists a plaintext row can no longer be updated, so this is the only window
    // in which a pre-release row can be converted. Idempotent, and a no-op on a from-zero database.
    match webhooks::seal_legacy_secrets(database.service_pool()).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            sealed = n,
            "sealed legacy plaintext webhook signing secrets"
        ),
        Err(e) => {
            tracing::error!(error = %e, "legacy webhook secret seal failed — migration 159 will refuse to validate if a plaintext row exists")
        }
    }

    // Run migrations
    database.migrate().await?;

    // THE TENANT-SEPARATION BOOT GATE (kanban t_d7a3b27f): refuse to serve unless the runtime role
    // is LOGIN/NOSUPERUSER/NOBYPASSRLS and every tenant table is ENABLE + FORCE row-level secured
    // with a policy. `verify_rls_posture` exits the process on any violation; see `db.rs`.
    database.verify_rls_posture().await;

    // Posture line: a missing master key means BYOK writes fail closed by design. Say so in
    // the boot log instead of discovering it on the first customer write.
    if security::provider_key_crypto::is_configured() {
        tracing::info!("Provider key encryption: enabled (AES-256 at rest, enc:v1 format)");
    } else {
        tracing::error!(
            "Provider key encryption: DISABLED — PROVIDER_KEY_ENC_SECRET missing/short; \
             BYOK writes fail closed (a plaintext credential is never stored)"
        );
    }

    let pool = database.pool().clone();
    // Boot backfills and every background worker run CROSS-TENANT by design, so they take the
    // service pool: its checkout hook always sets `app.service = 'on'`, whatever task-local the
    // caller carries (kanban t_d7a3b27f).
    let service_pool = database.service_pool().clone();

    // The fleet's affiliate catalogue lives in this database and is owned by the System tenant.
    // Both halves are one cascade away from vanishing with that tenant row (measured live
    // 2026-10-19: 0 catalogue rows, every cross-app upgrade attribution resolving to nothing), and
    // migration 055 can never re-run because its own `NOT EXISTS` guard is now satisfied by
    // absence. Converge at every boot instead. Never fatal: a seed that cannot run must not stop
    // the app serving.
    match system_tenant::ensure_fleet_catalogue(&service_pool).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            rows = n,
            "affiliate catalogue: re-seeded missing fleet product(s)"
        ),
        Err(e) => tracing::error!("affiliate catalogue seed failed: {}", e),
    }

    // The starter landing-page templates, added once each. Never fatal, like the catalogue above.
    match landing::starters::seed(&service_pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(rows = n, "landing pages: added starter template(s)"),
        Err(e) => tracing::error!("landing-page starter seed failed: {}", e),
    }

    // Seal any credential still in the CLEAR in `admin_settings.email` (kanban t_a794cb09).
    // Both write paths seal before they store, and this makes the row converge at boot as well:
    // a database restored from a dump taken before the change — or a writer added later that
    // forgets — otherwise leaves the fleet-wide Mailgun private key readable in a backup.
    // A failure is logged, never fatal: a broken credential row must not stop the app booting.
    match email_provider::seal_legacy_config_secrets(&service_pool).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            rows = n,
            "admin_settings.email: sealed legacy plaintext credential(s) at rest"
        ),
        Err(e) => tracing::error!(
            "admin_settings.email credential backfill failed (plaintext may remain at rest): {}",
            e
        ),
    }

    // Seal any credential still in the CLEAR in a TENANT's own mail-config rows
    // (`tenant_settings` keys `email_config` / `mailgun_config` / `smtp_config`, kanban t_b040a78e).
    // The tenant settings route seals before it stores; this makes a row that arrives plaintext —
    // from a dump taken before the change, or from a writer added later that forgets — converge at
    // every boot instead of staying readable in a backup. Never fatal.
    match email_provider::seal_legacy_tenant_config_secrets(&service_pool).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            rows = n,
            "tenant_settings email config: sealed legacy plaintext credential(s) at rest"
        ),
        Err(e) => tracing::error!(
            "tenant_settings email config credential backfill failed (plaintext may remain at \
             rest): {}",
            e
        ),
    }

    // Database-level backstop for the same rows (kanban t_b040a78e item 2): `migrations/084_…`
    // installs the CHECK that refuses a plaintext tenant mail credential, and this re-arms it when
    // it is absent (hand-dropped, or lost in a partial restore) and VALIDATEs it once no unsealed
    // row remains. Runs AFTER the seal above on purpose: the seal is what makes the census zero.
    email_provider::ensure_tenant_config_seal_guard(&service_pool).await;
    // Boot-time migration verdict (kanban t_c3823fd1): carried into AppState so `GET /api/health`
    // can report (and 503 on) a schema this binary never managed to apply.
    let schema = database.schema().clone();
    let jwt_secret = std::env::var("JWT_SECRET")
        .map_err(|_| std::io::Error::other("JWT_SECRET must be set in environment"))?;
    let internal_sync_key =
        std::env::var("INTERNAL_SYNC_KEY").expect("INTERNAL_SYNC_KEY must be set in environment");
    let workflowswift_url =
        std::env::var("WORKFLOWSWIFT_URL").unwrap_or_else(|_| "http://localhost:8085".to_string());
    let coreswift_url =
        std::env::var("CORESWIFT_URL").unwrap_or_else(|_| "http://localhost:8084".to_string());
    let app_state = AppState::new(
        pool,
        schema,
        jwt_secret,
        internal_sync_key,
        workflowswift_url,
        coreswift_url,
    );

    // Outbound webhook delivery worker (kanban t_431faa99). The delivery row is the queue: this
    // sweeper makes attempt 2 and attempt 3 for rows the request path left `failed`, and recovers a
    // row left `pending`/`sending` by a crash. Without it `max_attempts` and `next_retry_at` — both
    // columns of migrations/0016 — would stay unread configuration, the same defect one level down.
    webhooks::spawn_retry_worker(service_pool.clone());

    // CoreSwift push retry worker (2026-11-25). A capture that the hub refused used to be dropped
    // with only a log line (measured: six 502s to /api/external/contacts during a deploy window,
    // and no retry anywhere). The failed body is now queued in `coreswift_push_queue` and this
    // sweeper re-posts it with backoff, so a hub blip costs a delay instead of the contact.
    coreswift::spawn_push_retry_worker(
        service_pool.clone(),
        app_state.coreswift_url.clone(),
        app_state.internal_sync_key.clone(),
    );

    // WorkflowSwift outbox worker (F-C, kanban t_93d4e854). The lead -> automation hand-off used to
    // be a detached POST: a WorkflowSwift outage logged one warning and lost the event. It is now
    // queued in the capture's own transaction and this sweeper is the only sender — same 1m/5m/30m/
    // 2h/6h ladder as the CoreSwift outbox, with the destination's own reason kept per row.
    handlers::workflowswift_push::spawn_retry_worker(
        service_pool.clone(),
        app_state.workflowswift_url.clone(),
    );

    // Probe-workspace janitor (2026-11-06). Harnesses mint a real workspace through the real
    // signup route and mark it with `X-Swift-Harness`; they retire their identity but not the
    // workspace, so probe rows accumulate for ever. Measured live: 30 of them across five apps,
    // every one of them already hidden from the operator's own lists as "not a customer". This
    // retires the tagged ones after the 14 days the fleet's residue policy authorises, and never
    // touches a workspace whose owner is the fleet's own provider identity or a fleet-owned real
    // domain.
    probe_sweep::spawn_probe_sweeper(service_pool.clone());

    // ADASwift accessibility check for bio pages (2026-12-30). A card save asks ADASwift for one
    // scan of the card's public page; this poller collects the result into `kinetic_cards.ada_scan`,
    // which is what the "WCAG 2.1 AA Checked by ADASwift" badge requires (finished, zero findings).
    ada_scan::spawn_worker(service_pool.clone());

    // Playbook runner (kanban t_8d827f42). The strategy-as-data spine: a playbook is a versioned
    // record, its events arrive in one inbox, and THIS worker is the only sender — never a request
    // path. It drains the inbox, claims due steps with a stop-state re-check, sends over the
    // workspace's own channels, and keeps the contract's 1m/5m/30m/2h/6h ladder.
    playbooks::spawn_worker(service_pool.clone());

    // Undelivered-credential watch (2026-11-15). A signup mints the first password on the server and
    // mails it; when that mail does not go, the account exists with a password nobody has ever read.
    // The latch and the console badge both existed, but nobody was ever TOLD — measured on ADASwift,
    // where a real customer sat locked out for two days. This mails the operator once per account,
    // and only counts an alert that actually reached them.
    credential_watch::spawn_credential_watch(service_pool.clone());

    // Request-body read deadline (kanban t_488a19d4). Printed here so an operator can see the
    // bound that is actually in force: every request that DECLARES a body on a body-carrying
    // method is answered 408 above it; GETs and empty bodies are untouched. BODY_READ_DEADLINE_SECS
    // overrides the default 30 (clamped 5..=300).
    let body_read_deadline = body_deadline::BodyReadDeadline::from_env();
    tracing::info!(
        "Request body-read deadline: {}s on every request that declares a body \
         (POST/PUT/PATCH/DELETE), 408 above that; GET routes read no body and are untouched \
         (BODY_READ_DEADLINE_SECS)",
        body_read_deadline.duration().as_secs()
    );

    // FunnelSwift's own MCP door (kanban t_aeefb4fb). Built ONCE and before the listener: a bad
    // registry or bad config refuses to boot instead of failing a customer's first call. The door
    // resolves its own `api_keys` bearer on every request; it is NOT behind `require_auth`
    // (that layer accepts session JWTs, which this door deliberately does not).
    let mcp_door = mcp::build_door(app_state.clone())
        .map_err(|e| crate::error::AppError::Internal(format!("MCP door refused to start: {e}")))?;

    // Build router
    let app = create_router(app_state, body_read_deadline, mcp_door);

    // Bind address comes from the deploy env, the same keys the rest of the fleet reads
    // (ADASwift/IncentiveSwift read HOST/PORT; /etc/swift/env/funnelswift.env supplies
    // HOST=127.0.0.1). Before this change the host was a hardcoded INADDR_ANY inside
    // SocketAddr::from, so no env could move the bind off every interface and the
    // operator's old APP_HOST was read by nothing. Defaults unchanged: 0.0.0.0 / 8080.
    let port = std::env::var("PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse::<u16>()
        .expect("PORT must be a valid u16");

    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let ip: IpAddr = host
        .parse()
        .unwrap_or_else(|_| panic!("HOST must be a valid IP address, got {host}"));

    let addr = SocketAddr::from((ip, port));
    tracing::info!("FunnelSwift server starting on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

fn create_router(
    state: AppState,
    body_read_deadline: body_deadline::BodyReadDeadline,
    mcp_door: std::sync::Arc<mcp_door::Door>,
) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .max_age(std::time::Duration::from_secs(86400));

    let security_mw = axum::middleware::from_fn(app_middleware::security::security_headers);

    // ── My Workspace / Admin toggle (the fleet `view-switch` crate) ────────────────────────────
    // Built once, like the MCP door: a broken menu refuses to boot instead of failing in front of
    // a user. The guard is a SECOND lock on top of the app's own admin checks, not a replacement.
    let view_switch_host = view_switch_host::FsHost {
        pool: state.pool.clone(),
        jwt_secret: state.jwt_secret.clone(),
    };
    let view_switch = view_switch::ViewSwitch::new(
        view_switch_host,
        view_switch::Config {
            brand: "FunnelSwift".into(),
            cookie: "fs_view".into(),
            admin_prefixes: view_switch_host::admin_prefixes(),
            secure_cookie: true,
            ..Default::default()
        },
        view_switch_host::nav_set(),
    )
    .unwrap_or_else(|errs| panic!("view-switch menu invalid: {errs:?}"));

    // The DATABASE SCOPE of every request (kanban t_d7a3b27f). Mounted OUTSIDE both routers so the
    // MCP door is scoped by its key exactly like the REST surface — see
    // `middleware::db_scope` for the decision order.
    let db_scope = axum::middleware::from_fn_with_state(
        state.clone(),
        app_middleware::db_scope::db_scope_middleware,
    );

    Router::new()
        // The door carries its OWN credential boundary (the bearer must hash to a live
        // `api_keys` row), so it is merged beside the app router, not under its auth layer.
        .merge(mcp::router(mcp_door))
        .merge(api_router::create_router(state, body_read_deadline))
        // The toggle's three endpoints + widget assets, beside the app's own routes.
        .merge(view_switch::router(view_switch.clone()))
        // Second lock: refuses Admin to anyone who isn't platform staff, on the admin paths only.
        .layer(axum::middleware::from_fn_with_state(
            view_switch,
            view_switch::guard::<view_switch_host::FsHost>,
        ))
        .layer(db_scope)
        .layer(security_mw)
        .layer(cors)
        .layer(CompressionLayer::new())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(crate::tracing_redact::RedactMakeSpan)
                .on_response(crate::tracing_redact::RedactOnResponse),
        )
}

/// The backfill arm of the automatic CoreSwift connection (kanban t_b7ec3e0d).
///
/// `funnelswift auto-connect-coreswift [--tenant <uuid>] [--interactive]`
///
/// It runs the SAME pass the portfolio-sync and signup doors spawn, per workspace, and prints one
/// line each — `already_connected`, `connected`, `no_account`, `skipped` or `failed`, with the
/// sentence that explains it. `--interactive` behaves like a person pressing Connect in the console
/// (it may use this app's own company row id when no sync payload has named the hub id yet, and it
/// ignores the daily retry window). A key is never printed: only its prefix, if one was minted.
async fn auto_connect_coreswift_cli() -> Result<()> {
    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| crate::error::AppError::Internal("DATABASE_URL is not set".into()))?;
    let sync_key = std::env::var("INTERNAL_SYNC_KEY").unwrap_or_default();
    if sync_key.trim().is_empty() {
        return Err(crate::error::AppError::Internal(
            "INTERNAL_SYNC_KEY is not set — the fleet's derived portfolio credential cannot be computed".into(),
        ));
    }
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(std::time::Duration::from_secs(10))
        // The CLI lists EVERY workspace, so its connections must be in the service scope: the
        // pool is created outside [`Database`], and without this hook `SELECT … FROM tenants` ran
        // unscoped and answered 0 rows under FORCE RLS (kanban t_a3a46382). Same registration order
        // as the service pool — after_connect AND before_acquire.
        .after_connect(|conn, _meta| {
            Box::pin(async move { crate::db::apply_service_scope(conn).await })
        })
        .before_acquire(|conn, _meta| {
            Box::pin(async move { crate::db::apply_service_scope(conn).await.map(|()| true) })
        })
        .connect(&database_url)
        .await?;

    let args: Vec<String> = std::env::args().skip(2).collect();
    let interactive = args.iter().any(|a| a == "--interactive");
    let only: Option<uuid::Uuid> = args
        .iter()
        .position(|a| a == "--tenant")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| uuid::Uuid::parse_str(v).ok());

    let tenants: Vec<(uuid::Uuid, String)> = match only {
        Some(id) => {
            sqlx::query_as::<_, (uuid::Uuid, String)>("SELECT id, name FROM tenants WHERE id = $1")
                .bind(id)
                .fetch_all(&pool)
                .await?
        }
        None => {
            sqlx::query_as::<_, (uuid::Uuid, String)>(
                "SELECT id, name FROM tenants ORDER BY created_at",
            )
            .fetch_all(&pool)
            .await?
        }
    };

    println!("{:<34} {:<19} detail", "workspace", "result");
    for (id, name) in tenants {
        let outcome = coreswift::auto_connect(&pool, id, &sync_key, interactive).await;
        let minted = outcome
            .key_prefix
            .as_deref()
            .map(|p| format!("  [key {p}]"))
            .unwrap_or_default();
        println!(
            "{:<34.34} {:<19} {}{}",
            name,
            outcome.status.as_str(),
            outcome.detail,
            minted
        );
    }
    Ok(())
}
