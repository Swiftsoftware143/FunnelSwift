//! The database tenant scope of a request (ARCHITECTURE D4 / rule 7, kanban t_d7a3b27f).
//!
//! The app connects as `app_funnelswift` — a login that owns no table and carries no BYPASSRLS —
//! and every tenant table is ENABLE + FORCE ROW LEVEL SECURITY. The policy reads two session
//! variables that this middleware decides, and `db::apply_scope` writes them on every connection
//! checkout:
//!
//!   * a customer request     → `app.tenant_id = <the caller's tenant>` — only that tenant's rows exist
//!   * system / platform work → `app.service = 'on'`               — cross-tenant BY DESIGN
//!   * neither                → matches NOTHING (fail closed)
//!
//! HOW THE SCOPE IS DECIDED, in order:
//!   1. A valid session JWT → its tenant. A platform-admin session → the service scope: the operator
//!      console lists tenants, plans, invoices and the delivery log BY DESIGN, and several operator
//!      handlers are mounted outside `/api/v1/admin/` (the boundary already refused a non-admin, so
//!      this widens nothing).
//!   2. Any other bearer → tried as a durable API key (`fs_…`), resolved inside the SERVICE scope
//!      because the `api_keys` table itself is now RLS-protected. The request then runs under the
//!      key's tenant. This is also the `/mcp` door: its bearer is the same `api_keys` row and the
//!      same sha256 lookup, so an MCP call is tenant-scoped exactly like a console call.
//!   3. No credential → the SERVICE scope on the public routes (`route_policy::PUBLIC_ROUTES`), the
//!      internal routes, and every non-`/api/` path (the SSR card/funnel pages and static assets).
//!      Everything else fails CLOSED: the auth boundary answers 401 anyway, and a request that
//!      somehow reached a handler would read nothing.
//!
//! A credential that parses as neither a JWT nor an API key is treated as no credential at all and
//! fails closed — there is no path where an unreadable token widens the scope.

use axum::{
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::Response,
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use uuid::Uuid;

use crate::auth::models::Claims;
use crate::db;
use crate::state::AppState;

const JWT_ISSUER: &str = "funnelswift";
const JWT_AUDIENCE: &str = "funnelswift-api";

/// Decode a session JWT with the same issuer/audience/expiry rules the extractor uses. Returns
/// `None` for anything that is not a valid, unexpired session token.
fn decode_session(state: &AppState, token: &str) -> Option<Claims> {
    let mut validation = Validation::default();
    validation.set_issuer(&[JWT_ISSUER]);
    validation.set_audience(&[JWT_AUDIENCE]);
    validation.validate_exp = true;
    validation.required_spec_claims.clear();
    validation.required_spec_claims.insert("exp".to_string());
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &validation,
    )
    .ok()
    .map(|d| d.claims)
}

fn bearer(req: &Request) -> Option<&str> {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// The nil uuid names no workspace: under the policy it reads and writes NOTHING. It is the
/// fail-closed value, never "everything".
fn fail_closed(next: Next, req: Request) -> impl std::future::Future<Output = Response> {
    db::tenant_scope(Uuid::nil(), next.run(req))
}

pub async fn db_scope_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();

    if let Some(token) = bearer(&req) {
        if let Some(claims) = decode_session(&state, token) {
            if crate::auth::global_auth::is_platform_admin(&claims.role) {
                return db::service_scope(next.run(req)).await;
            }
            return match Uuid::parse_str(claims.tenant_id.trim()) {
                Ok(tenant) => db::tenant_scope(tenant, next.run(req)).await,
                Err(_) => {
                    // A credential that names no usable tenant cannot be scoped: fail closed.
                    tracing::warn!(
                        claim = %claims.tenant_id,
                        path = %path,
                        "session carries no usable tenant id — running fail-closed"
                    );
                    db::tenant_scope(Uuid::nil(), next.run(req)).await
                }
            };
        }

        // Not a session JWT: try it as a durable API key, resolved in the SERVICE scope because
        // `api_keys` is itself tenant-protected. The key's own tenant then scopes the request.
        if let Some(claims) = db::service_scope(crate::handlers::api_keys::resolve_api_key(
            &state.pool,
            token,
        ))
        .await
        {
            if crate::auth::global_auth::is_platform_admin(&claims.role) {
                return db::service_scope(next.run(req)).await;
            }
            return match Uuid::parse_str(claims.tenant_id.trim()) {
                Ok(tenant) => db::tenant_scope(tenant, next.run(req)).await,
                Err(_) => fail_closed(next, req).await,
            };
        }

        // An unreadable credential fails closed; the auth boundary answers 401.
        return fail_closed(next, req).await;
    }

    // No credential. The public and internal surfaces are how a caller BECOMES authenticated
    // (login, register, reset, provider webhooks, the unsubscribe link) — and the SSR pages the
    // binary serves carry no session at all. Those run in the service scope; every other private
    // API path fails closed.
    if !crate::auth::route_policy::is_api_path(&path)
        || crate::auth::route_policy::is_public_route(&path)
        || crate::auth::route_policy::is_internal_route(&path)
    {
        return db::service_scope(next.run(req)).await;
    }

    fail_closed(next, req).await
}
