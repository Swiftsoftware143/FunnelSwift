use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    Pool, Postgres,
};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use uuid::Uuid;

use crate::error::Result;

// ── THE TENANT SCOPE ──────────────────────────────────────────────────────────────────────────
// ARCHITECTURE D4 / rule 7, kanban t_d7a3b27f. The app connects as `app_funnelswift` — a role that
// owns no table and carries no BYPASSRLS — and every tenant table is ENABLE + FORCE ROW LEVEL
// SECURITY (migrations/170_rls_tenant_isolation.sql). Every connection checkout therefore sets one
// of two session variables from the task-local below:
//
//   Scope { tenant: Some(A), service: false }  → app.tenant_id = A, app.service = 'off'
//   Scope { tenant: None,    service: true  }  → app.tenant_id = '', app.service = 'on'
//
// NO SCOPE AT ALL is fail-closed on purpose: the acquire hook writes an empty tenant with service
// off, and `tenant_id = NULL` matches no row. A query that escapes the request scope therefore
// reads NOTHING rather than everything — never flip the default to the service arm.
tokio::task_local! {
    static SCOPE: Scope;
}

#[derive(Clone, Copy, Debug)]
struct Scope {
    tenant: Option<Uuid>,
    service: bool,
}

/// Run `fut` with every database read/write bound to `tenant` (a customer request).
pub async fn tenant_scope<F, T>(tenant: Uuid, fut: F) -> T
where
    F: std::future::Future<Output = T>,
{
    SCOPE
        .scope(
            Scope {
                tenant: Some(tenant),
                service: false,
            },
            fut,
        )
        .await
}

/// Run `fut` with every database read/write in the SERVICE scope: boot backfills, background
/// workers, the public/internal routers, the MCP door and the platform-admin surface. Cross-tenant
/// BY DESIGN — never wrap a customer request in it.
pub async fn service_scope<F, T>(fut: F) -> T
where
    F: std::future::Future<Output = T>,
{
    SCOPE
        .scope(
            Scope {
                tenant: None,
                service: true,
            },
            fut,
        )
        .await
}

/// The scope currently in force, if any (used by [`spawn_scoped`] and by tests).
pub fn current_scope() -> Option<(Option<Uuid>, bool)> {
    SCOPE.try_with(|s| (s.tenant, s.service)).ok()
}

/// `tokio::spawn`, carrying the CURRENT scope into the new task.
///
/// A tokio task-local does not cross a `spawn` boundary, so a handler that enqueues work with a
/// plain `tokio::spawn` would start in the fail-closed scope and every tenant write would be
/// refused by the policy. Every spawn from a request path goes through here.
pub fn spawn_scoped<F>(fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    match SCOPE.try_with(|s| *s).ok() {
        Some(scope) => tokio::spawn(SCOPE.scope(scope, fut)),
        None => tokio::spawn(fut),
    }
}

/// Write the scope into the session variables on one pooled connection.
///
/// `always_service` is the hook of the service pool: those connections are ALWAYS cross-tenant,
/// whatever task-local the caller happens to carry.
async fn apply_scope(
    conn: &mut sqlx::PgConnection,
    always_service: bool,
) -> std::result::Result<(), sqlx::Error> {
    let (tenant, service) = if always_service {
        (String::new(), "on")
    } else {
        match SCOPE.try_with(|s| *s).ok() {
            Some(s) => (
                s.tenant.map(|t| t.to_string()).unwrap_or_default(),
                if s.service { "on" } else { "off" },
            ),
            // No declared scope: fail closed. Empty tenant + service off matches no row.
            None => (String::new(), "off"),
        }
    };
    sqlx::query(
        "SELECT set_config('app.tenant_id', $1, false), set_config('app.service', $2, false)",
    )
    .bind(tenant)
    .bind(service)
    .execute(conn)
    .await?;
    Ok(())
}

/// The service-scope connection hook for the ONE pool outside [`Database`] — the
/// `auto-connect-coreswift` CLI. Same closure the service pool uses, so the CLI's connections are
/// cross-tenant exactly like the workers'; without it its `SELECT … FROM tenants` ran with no scope
/// and answered 0 rows under FORCE RLS (kanban t_a3a46382).
pub(crate) async fn apply_service_scope(
    conn: &mut sqlx::PgConnection,
) -> std::result::Result<(), sqlx::Error> {
    apply_scope(conn, true).await
}

fn connect_options(url: &str) -> PgConnectOptions {
    url.parse::<PgConnectOptions>()
        .unwrap_or_else(|e| panic!("database URL is not a valid Postgres URL: {e}"))
}

/// Boot-time verdict on the schema this binary ships vs the schema the database carries
/// (kanban t_c3823fd1).
///
/// The migration error arm is still non-fatal: schema changes are also applied out-of-band, and a
/// ledger-shape complaint (an already-applied file whose checksum changed) would otherwise turn a
/// perfectly served app into an outage — measured on CoreSwift-CRM, where a duplicate `080_*.sql`
/// made EVERY boot raise `VersionMismatch(80)` while the schema was fully present.
///
/// What changed is that the failure is now RECORDED and QUERYABLE instead of being one line in
/// `docker logs`: `GET /api/health` reports the schema component, and answers **503** whenever the
/// database's ledger is short of the versions this binary ships — i.e. whenever the service is
/// serving traffic on a schema it never applied. The fleet uptime watchdog probes exactly that
/// route (scripts/fleet-uptime-watch.sh: `funnelswift:8080:/api/v1/health`, non-200 => down), so
/// the degraded boot now raises an alert without a human reading the container log.
#[derive(Clone, Debug)]
pub struct SchemaStatus {
    inner: Arc<RwLock<SchemaVerdict>>,
}

/// One boot-time migration verdict. Everything here is a fact about the run, never a guess.
#[derive(Clone, Debug, Default)]
pub struct SchemaVerdict {
    /// `migrate()` has produced a verdict. Always true by the time the server binds, since
    /// `main` awaits `Database::migrate()` before serving; a `false` here is an unreachable state
    /// reported as `pending` rather than as a failure.
    pub decided: bool,
    /// `sqlx::migrate!().run()` returned `Ok`.
    pub applied: bool,
    /// Highest version compiled into THIS binary (`sqlx::migrate!` embeds the `.sql` files at
    /// build time — the runtime never reads `./migrations`, so the binary is the source of truth
    /// for what it expects).
    pub expected_version: i64,
    /// Highest version recorded in `_sqlx_migrations`. `None` = the ledger itself could not be
    /// read (missing table or an unreachable pool), which is treated as "short" on purpose.
    pub ledger_version: Option<i64>,
    /// Stable machine token for the failure shape, safe to publish on a public route (it is a
    /// fixed vocabulary, not SQL text): `version_mismatch`, `version_missing`, `dirty`,
    /// `execute`, ... The verbatim message stays in the log line.
    pub error_class: Option<&'static str>,
    /// The migrator's own message, single-lined and capped, for the log/diagnostics.
    pub error: Option<String>,
}

impl SchemaStatus {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(SchemaVerdict::default())),
        }
    }

    pub fn snapshot(&self) -> SchemaVerdict {
        self.inner
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| SchemaVerdict::default())
    }

    fn record(&self, verdict: SchemaVerdict) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = verdict;
        }
    }

    /// The service is serving on a schema it never applied: the migration run failed AND the
    /// database does not carry every version this binary ships.
    pub fn schema_missing(&self) -> bool {
        let v = self.snapshot();
        if !v.decided || v.applied {
            return false;
        }
        // A ledger-shape complaint is NOT "the schema is absent": the versions are recorded, the
        // files just do not match the ledger anymore (a modified or foreign file). Measured on
        // CoreSwift-CRM, a duplicate `080` raised `VersionMismatch(80)` on every boot for hours
        // while the app kept serving the correct schema; fail-closing on that shape would have
        // been an outage. It is still reported (health + WARN), just not fatal.
        let ledger_shape = matches!(
            v.error_class,
            Some("version_mismatch")
                | Some("version_missing")
                | Some("version_not_present")
                | Some("version_too_old")
                | Some("version_too_new")
        );
        if ledger_shape && v.ledger_version.is_some_and(|l| l >= v.expected_version) {
            return false;
        }
        true
    }
}

impl Default for SchemaStatus {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct Database {
    /// The REQUEST pool, as the app role, scoped per checkout from [`SCOPE`] (fail-closed outside
    /// a scope). Every customer query goes here.
    pool: Pool<Postgres>,
    /// The SERVICE pool: same app role, always in the service scope. Boot backfills and background
    /// workers use it. Cross-tenant by construction.
    service_pool: Pool<Postgres>,
    /// The MIGRATION pool: the OWNING role (`MIGRATION_DATABASE_URL`). `sqlx::migrate!` and the
    /// boot DDL guards run here; the app role deliberately cannot run DDL.
    owner_pool: Pool<Postgres>,
    /// The role name the REQUEST/SERVICE pools dial (the `DATABASE_URL` user). The boot gate reads
    /// its `pg_roles` attributes and refuses to serve if it is a superuser or carries BYPASSRLS.
    runtime_role: String,
    schema: SchemaStatus,
}

impl Database {
    pub async fn new() -> Result<Self> {
        let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
        // Migrations run as the OWNING role. Absent a separate URL the app runs as before (one
        // role does everything) — the acceptance script reports that posture rather than hiding it.
        let migration_url = std::env::var("MIGRATION_DATABASE_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| database_url.clone());

        // The scope MUST be registered on `after_connect` AND `before_acquire` (kanban
        // t_a3a46382). sqlx 0.8 runs `before_acquire` only from `check_idle_conn`, i.e. when an
        // IDLE connection is checked out; a pool that has to CREATE one calls `connect()`, which
        // runs `after_connect` only and hands the new connection to the caller with
        // `app.tenant_id`/`app.service` UNSET. RLS then fails CLOSED and every query answers 0
        // rows — invisibly at low traffic, under load for pool growth and workers. Measured on
        // ADASwift (t_e063e2bc / 504d673) and XrideDispatch (t_ca195cd6 / 10e7299).
        let pool = PgPoolOptions::new()
            .max_connections(20)
            .min_connections(5)
            .acquire_timeout(Duration::from_secs(30))
            .idle_timeout(Duration::from_secs(600))
            .after_connect(|conn, _meta| Box::pin(async move { apply_scope(conn, false).await }))
            .before_acquire(|conn, _meta| {
                Box::pin(async move { apply_scope(conn, false).await.map(|()| true) })
            })
            .connect_with(connect_options(&database_url))
            .await?;

        let service_pool = PgPoolOptions::new()
            .max_connections(8)
            .min_connections(1)
            .acquire_timeout(Duration::from_secs(30))
            .idle_timeout(Duration::from_secs(600))
            .after_connect(|conn, _meta| Box::pin(async move { apply_scope(conn, true).await }))
            .before_acquire(|conn, _meta| {
                Box::pin(async move { apply_scope(conn, true).await.map(|()| true) })
            })
            .connect_with(connect_options(&database_url))
            .await?;

        let owner_pool = PgPoolOptions::new()
            .max_connections(3)
            .min_connections(1)
            .acquire_timeout(Duration::from_secs(30))
            .connect_with(connect_options(&migration_url))
            .await?;

        tracing::info!(
            app_role = %role_of(&database_url),
            migration_role = %role_of(&migration_url),
            "Database pools established (request = tenant-scoped, service = system, owner = migrations)"
        );

        Ok(Self {
            pool,
            service_pool,
            owner_pool,
            runtime_role: role_of(&database_url),
            schema: SchemaStatus::new(),
        })
    }

    /// THE DB-FREE BUILD (fleet boot-proof contract). Same pool OPTIONS and same scope hooks as
    /// [`Database::new`], but `connect_lazy_with` dials nothing until a connection is first acquired.
    /// It exists so `check-routes` can construct the whole router graph — the step that panics on an
    /// overlapping mount — BEFORE any pool is opened and before `migrate()` can advance the schema.
    /// A deploy whose router cannot be built must never reach the database.
    pub fn lazy() -> Self {
        let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
        let migration_url = std::env::var("MIGRATION_DATABASE_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| database_url.clone());

        let pool = PgPoolOptions::new()
            .max_connections(20)
            .min_connections(0)
            .acquire_timeout(Duration::from_secs(30))
            .after_connect(|conn, _meta| Box::pin(async move { apply_scope(conn, false).await }))
            .before_acquire(|conn, _meta| {
                Box::pin(async move { apply_scope(conn, false).await.map(|()| true) })
            })
            .connect_lazy_with(connect_options(&database_url));

        let service_pool = PgPoolOptions::new()
            .max_connections(8)
            .min_connections(0)
            .acquire_timeout(Duration::from_secs(30))
            .after_connect(|conn, _meta| Box::pin(async move { apply_scope(conn, true).await }))
            .before_acquire(|conn, _meta| {
                Box::pin(async move { apply_scope(conn, true).await.map(|()| true) })
            })
            .connect_lazy_with(connect_options(&database_url));

        let owner_pool = PgPoolOptions::new()
            .max_connections(3)
            .min_connections(0)
            .connect_lazy_with(connect_options(&migration_url));

        Self {
            pool,
            service_pool,
            owner_pool,
            runtime_role: role_of(&database_url),
            schema: SchemaStatus::new(),
        }
    }

    /// The request pool. Tenant-scoped per checkout; FAIL-CLOSED outside a scope.
    pub fn pool(&self) -> &Pool<Postgres> {
        &self.pool
    }

    /// The service pool. ALWAYS cross-tenant — boot backfills and background workers only.
    pub fn service_pool(&self) -> &Pool<Postgres> {
        &self.service_pool
    }

    /// The boot-time migration verdict, read by `GET /api/health` (kanban t_c3823fd1).
    pub fn schema(&self) -> &SchemaStatus {
        &self.schema
    }

    pub async fn migrate(&self) -> Result<()> {
        tracing::info!("Running database migrations...");
        // `sqlx::migrate!` EMBEDS the migrations at build time (the generated code is
        // `include_str!` per file — sqlx-macros-core-0.8.6/src/migrate.rs:63), so the runtime never
        // reads `./migrations` and the compiled-in set is exactly the schema this binary expects.
        let migrator = sqlx::migrate!("./migrations");
        let expected_version = migrator.iter().map(|m| m.version).max().unwrap_or(0);

        match migrator.run(&self.owner_pool).await {
            Ok(_) => {
                tracing::info!(
                    "Database migrations applied successfully (ledger version {expected_version})"
                );
                self.schema.record(SchemaVerdict {
                    decided: true,
                    applied: true,
                    expected_version,
                    ledger_version: Some(expected_version),
                    error_class: None,
                    error: None,
                });
            }
            Err(e) => {
                let ledger_version = self.ledger_version().await;
                let error_class = classify_migration_error(&e);
                // The same predicate `GET /api/health` uses, computed here so the log line and the
                // route can never disagree.
                self.schema.record(SchemaVerdict {
                    decided: true,
                    applied: false,
                    expected_version,
                    ledger_version,
                    error_class: Some(error_class),
                    error: Some(one_line(&e.to_string())),
                });
                let verdict = self.schema.snapshot();
                let ledger = ledger_version
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "unreadable".to_string());
                if self.schema.schema_missing() {
                    // The loud arm: the app is up but serving on a schema it never applied.
                    tracing::error!(
                        "SCHEMA-GATE FAILED {error_class}: migrations did not apply and the \
                         database ledger ({ledger}) is short of the schema this binary ships \
                         ({expected_version}) — serving DEGRADED, GET /api/health answers 503 \
                         until this is resolved: {e}"
                    );
                } else {
                    // The benign arm: the ledger carries everything this binary ships, so the
                    // schema is present and the complaint is about the files, not the schema.
                    tracing::warn!(
                        "SCHEMA-GATE: migration run failed ({error_class}) but the ledger \
                         ({ledger}) is complete for this binary ({expected_version}) — the schema \
                         this binary expects is present, continuing to serve; GET /api/health \
                         reports schema.status={} : {e}",
                        health_schema_status(&verdict)
                    );
                }
            }
        }
        Ok(())
    }

    /// Highest version in `_sqlx_migrations`. `None` = the ledger could not be read at all
    /// (no table yet, or the pool is unusable) — deliberately treated as "short" by the gate.
    async fn ledger_version(&self) -> Option<i64> {
        sqlx::query_scalar::<_, Option<i64>>("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&self.owner_pool)
            .await
            .ok()
            .flatten()
    }

    /// THE BOOT GATE for tenant separation (kanban t_d7a3b27f).
    ///
    /// A tenant table without ENABLE+FORCE RLS is a table a forgotten `WHERE tenant_id` can cross,
    /// and a runtime role that is a superuser or carries BYPASSRLS makes every RLS policy inert
    /// (ARCHITECTURE §6 trap #3). Both are REFUSED at boot: this gate `exit(1)`s the process
    /// rather than serving traffic on a posture that is not tenant-isolated. It runs on the OWNER
    /// pool (`pg_class`/`pg_roles` are visible to any role, but the owner is the one that can see
    /// every table) after the migration — the same predicate the cross-tenant acceptance asserts
    /// (`scripts/arch/rls-posture.sql`).
    pub async fn verify_rls_posture(&self) -> RlsPosture {
        // 0. the RUNTIME role must be LOGIN, NOSUPERUSER, NOBYPASSRLS — otherwise RLS is silently
        // inert and a bare `SELECT` returns every tenant's rows. Fail closed (an unknown role reads
        // as superuser) so a typo'd URL or a missing role can never read as protected.
        let (rolsuper, rolbypassrls, rolcanlogin) = match sqlx::query_as::<_, (bool, bool, bool)>(
            "SELECT rolsuper, rolbypassrls, rolcanlogin FROM pg_roles WHERE rolname = $1",
        )
        .bind(&self.runtime_role)
        .fetch_optional(&self.owner_pool)
        .await
        {
            Ok(Some(row)) => row,
            _ => (true, true, false),
        };
        if rolsuper || rolbypassrls || !rolcanlogin {
            tracing::error!(
                role = %self.runtime_role,
                rolsuper,
                rolbypassrls,
                rolcanlogin,
                "RLS-GATE FAILED: the runtime role must be LOGIN, NOSUPERUSER, NOBYPASSRLS — a superuser or BYPASSRLS role makes every RLS policy inert"
            );
            std::process::exit(1);
        }

        let row: std::result::Result<Option<(Option<String>, Option<String>, i64, i64, Option<String>)>, sqlx::Error> =
            sqlx::query_as(
                "WITH tenant_tables AS (
                     SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
                       FROM pg_class c
                       JOIN pg_namespace n ON n.oid = c.relnamespace
                      WHERE n.nspname = 'public'
                        AND c.relkind = 'r'
                        AND c.relname <> '_sqlx_migrations'
                        AND (c.relname = 'tenants'
                             OR EXISTS (SELECT 1 FROM information_schema.columns ic
                                         WHERE ic.table_schema = 'public'
                                           AND ic.table_name = c.relname
                                           AND ic.column_name = 'tenant_id')))
                 SELECT
                   (SELECT string_agg(relname, ', ' ORDER BY relname) FROM tenant_tables
                     WHERE NOT (relrowsecurity AND relforcerowsecurity))        AS unprotected,
                   (SELECT string_agg(relname, ', ' ORDER BY relname) FROM tenant_tables
                     WHERE NOT EXISTS (SELECT 1 FROM pg_policies p
                                        WHERE p.schemaname = 'public' AND p.tablename = tenant_tables.relname))
                                                                                AS policyless,
                   (SELECT count(*) FROM tenant_tables)                         AS tables,
                   (SELECT count(*) FROM tenant_tables
                     WHERE relrowsecurity AND relforcerowsecurity)              AS guarded,
                   -- A MISSING-tenant_id ARM: a table that carries a tenant-shaped reference
                   -- (tenant_ref / aid / account_id / account_tenant_id / owner_tenant_id /
                   -- referred_tenant_id) but has no `tenant_id` column is a tenant table the RLS
                   -- loop above cannot see. Every such column is scoped today; a new one is a
                   -- table shipping with no database-side tenant boundary.
                   (SELECT string_agg(c.relname, ', ' ORDER BY c.relname)
                      FROM pg_class c
                      JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = 'public' AND c.relkind = 'r'
                       AND EXISTS (SELECT 1 FROM information_schema.columns ic
                                    WHERE ic.table_schema = 'public'
                                      AND ic.table_name = c.relname
                                      AND ic.column_name IN ('tenant_ref', 'aid', 'account_id',
                                                             'account_tenant_id', 'owner_tenant_id',
                                                             'referred_tenant_id'))
                       AND NOT EXISTS (SELECT 1 FROM information_schema.columns ic2
                                        WHERE ic2.table_schema = 'public'
                                          AND ic2.table_name = c.relname
                                          AND ic2.column_name = 'tenant_id'))        AS unscoped",
            )
            .fetch_optional(&self.owner_pool)
            .await;

        match row {
            Ok(Some((unprotected, policyless, tables, guarded, unscoped))) => {
                let posture = RlsPosture {
                    tables: tables.max(0) as u64,
                    guarded: guarded.max(0) as u64,
                    unprotected: unprotected.clone().unwrap_or_default(),
                    policyless: policyless.clone().unwrap_or_default(),
                    unscoped: unscoped.clone().unwrap_or_default(),
                };
                if posture.is_clean() {
                    tracing::info!(
                        rls_tables = posture.tables,
                        "RLS-GATE ok: every tenant table is ENABLE+FORCE with a policy"
                    );
                } else {
                    tracing::error!(
                        rls_tables = posture.tables,
                        guarded = posture.guarded,
                        unprotected = %if posture.unprotected.is_empty() { "none" } else { &posture.unprotected },
                        policyless = %if posture.policyless.is_empty() { "none" } else { &posture.policyless },
                        no_tenant_id = %if posture.unscoped.is_empty() { "none" } else { &posture.unscoped },
                        "RLS-GATE FAILED: tenant tables without ENABLE+FORCE RLS, without a policy, \
                         or carrying a tenant reference but NO tenant_id \
                         — row-level tenant separation is NOT enforced on them (run migrations/170_rls_tenant_isolation.sql)"
                    );
                    std::process::exit(1);
                }
                posture
            }
            Ok(None) | Err(_) => {
                tracing::error!(
                    "RLS-GATE could not be read (pg_class/pg_policies query failed) — posture UNKNOWN; \
                     refusing to start rather than serve on an unverified posture"
                );
                std::process::exit(1);
            }
        }
    }
}

/// The boot-gate verdict. `unknown` is distinct from `clean` on purpose: a gate that could not run
/// must never read as a pass.
#[derive(Clone, Debug, Default)]
pub struct RlsPosture {
    pub tables: u64,
    pub guarded: u64,
    /// Comma-joined tables lacking ENABLE+FORCE (empty = none).
    pub unprotected: String,
    /// Comma-joined tables with RLS but no policy (empty = none).
    pub policyless: String,
    /// Comma-joined tables carrying a tenant-shaped reference but NO `tenant_id` (empty = none).
    pub unscoped: String,
}

impl RlsPosture {
    pub fn is_clean(&self) -> bool {
        self.tables > 0
            && self.unprotected.is_empty()
            && self.policyless.is_empty()
            && self.unscoped.is_empty()
    }
}

/// The role name carried by a connection URL, for the boot log. Never the password.
pub fn role_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|rest| rest.split(':').next())
        .unwrap_or("?")
        .to_string()
}

/// The single source of truth for the `schema.status` token in `GET /api/health` and in the
/// SCHEMA-GATE log line.
pub fn health_schema_status(v: &SchemaVerdict) -> &'static str {
    if !v.decided {
        "pending"
    } else if v.applied {
        "applied"
    } else if v
        .error_class
        .is_some_and(|c| matches!(c, "version_mismatch" | "version_missing"))
        && v.ledger_version.is_some_and(|l| l >= v.expected_version)
    {
        "error-ledger-complete"
    } else {
        "missing"
    }
}

/// Map a `sqlx::MigrateError` onto a small, publishable vocabulary. `MigrateError` is
/// `#[non_exhaustive]`, so the catch-all is required by the compiler and not a guess.
fn classify_migration_error(e: &sqlx::migrate::MigrateError) -> &'static str {
    use sqlx::migrate::MigrateError as M;
    match e {
        M::VersionMismatch(_) => "version_mismatch",
        M::VersionMissing(_) => "version_missing",
        M::VersionNotPresent(_) => "version_not_present",
        M::VersionTooOld(_, _) => "version_too_old",
        M::VersionTooNew(_, _) => "version_too_new",
        M::Dirty(_) => "dirty",
        M::Execute(_) => "execute",
        M::Source(_) => "source",
        _ => "error",
    }
}

/// One line, no ANSI, capped — an error message must not be able to flood a log line or a
/// response body.
fn one_line(s: &str) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let squashed = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if squashed.chars().count() > 400 {
        squashed.chars().take(400).collect::<String>() + "..."
    } else {
        squashed
    }
}
