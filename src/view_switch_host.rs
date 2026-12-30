//! The `view-switch` host for FunnelSwift: who is calling, decoded from the app's own JWT
//! (or, failing that, a durable API key), mapped onto the crate's [`Viewer`].
//!
//! The crate's widget calls `GET /api/view-switch/nav` with `credentials: same-origin` and no
//! cookie-based session — FunnelSwift authenticates with `Authorization: Bearer <jwt>` held in
//! `localStorage`, never a session cookie. So the widget (patched in `crates/view-switch/assets`)
//! sends that same bearer in its `Authorization` header, and this host decodes it exactly the way
//! `src/auth/middleware.rs` does: JWT first (`iss=funnelswift`, `aud=funnelswift-api`, exp
//! required), then the durable-API-key fallback. `is_admin` is platform staff only
//! (`role == "admin"`, via `auth::global_auth::is_platform_admin`) — a tenant `company_admin` or
//! `owner` is NOT an admin here, so they can never reach the Admin view.

use axum::http::{header, HeaderMap};

use view_switch::{ViewHost, Viewer};

/// The app data the host needs: the pool (for the API-key fallback) and the JWT secret.
#[derive(Clone)]
pub struct FsHost {
    pub pool: sqlx::PgPool,
    pub jwt_secret: String,
}

const JWT_ISSUER: &str = "funnelswift";
const JWT_AUDIENCE: &str = "funnelswift-api";

impl ViewHost for FsHost {
    async fn viewer(&self, headers: &HeaderMap) -> Option<Viewer> {
        let token = headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?;

        // Same decode contract as src/auth/middleware.rs.
        let mut validation = jsonwebtoken::Validation::default();
        validation.set_issuer(&[JWT_ISSUER]);
        validation.set_audience(&[JWT_AUDIENCE]);
        validation.validate_exp = true;
        validation.required_spec_claims.clear();
        validation.required_spec_claims.insert("exp".to_string());

        let claims = match jsonwebtoken::decode::<crate::auth::models::Claims>(
            token,
            &jsonwebtoken::DecodingKey::from_secret(self.jwt_secret.as_bytes()),
            &validation,
        ) {
            Ok(data) => data.claims,
            // Not a session JWT — the same durable-API-key fallback the auth boundary uses.
            Err(_) => crate::handlers::api_keys::resolve_api_key(&self.pool, token).await?,
        };

        Some(Viewer {
            user_id: claims.sub,
            // Platform staff only: `is_platform_admin(role)` is exactly `role == "admin"`.
            is_admin: crate::auth::global_auth::is_platform_admin(&claims.role),
            tenant_id: Some(claims.tenant_id),
            // The operator's own id when this is an impersonation session (set by
            // `handlers::admin_handler::impersonate`); the widget shows a "viewing as" banner
            // with a Switch-back control wired to the app's own stop-impersonation.
            viewing_as: claims.impersonating.clone(),
        })
    }
}

/// The bundled menu. Loaded at start-up in `main.rs`; kept here too so the validate test below
/// runs against the exact bytes that ship.
pub fn nav_set() -> view_switch::NavSet {
    view_switch::NavSet::from_json(include_str!("../config/funnelswift-nav.json"))
        .expect("config/funnelswift-nav.json must parse")
}

/// The admin path prefixes this app actually has. The admin API is `/api/v1/admin/*` (there is no
/// `/api/admin`), and `/admin/*` is the path form the menu links use so `validate` can tell an
/// admin link from a workspace link.
pub fn admin_prefixes() -> Vec<String> {
    vec!["/admin".to_string(), "/api/v1/admin".to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The menu must validate clean against the prefixes we ship, and — belt and braces — no
    /// workspace link may ever point into an admin path (an admin link sneaking into the
    /// workspace menu is exactly what `validate` is there to catch).
    #[test]
    fn nav_validates_and_workspace_holds_no_admin_links() {
        let nav = nav_set();
        let prefixes = admin_prefixes();
        let errs = nav.validate(&prefixes, 7);
        assert!(errs.is_empty(), "menu invalid: {errs:?}");

        for g in &nav.workspace {
            for it in &g.items {
                assert!(
                    !it.href.starts_with("/admin"),
                    "workspace link `{}` points into an admin path: {}",
                    it.id,
                    it.href
                );
            }
        }
        // The two home links must exist in their menus (validate covers this; assert it directly
        // so the intent is readable in the test name).
        assert!(nav
            .workspace
            .iter()
            .flat_map(|g| &g.items)
            .any(|i| i.href == nav.home_workspace));
        assert!(nav
            .admin
            .iter()
            .flat_map(|g| &g.items)
            .any(|i| i.href == nav.home_admin));
    }
}
