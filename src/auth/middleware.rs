use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde_json::json;

use crate::auth::models::Claims;
use crate::state::AppState;

const JWT_ISSUER: &str = "funnelswift";
const JWT_AUDIENCE: &str = "funnelswift-api";

/// NO MACHINE CREDENTIAL TOUCHES MONEY (David, 2026-12-11, a standard for every app in the fleet).
///
/// An API key is a long-lived string that lives in someone's script, CI job or Zap. Affiliate
/// commissions and the billing/payment routes move real money, so they are closed to keys entirely —
/// admin keys included — and stay reachable only through a signed-in person in the console. Creating
/// or editing a PLAN is not money moving and stays open.
///
/// Provider callbacks (Stripe/NMI/EPI webhooks) are not here: they authenticate with a signature, not
/// with an API key, and never reach this middleware.
const FINANCE_PREFIXES: &[&str] = &[
    "/api/v1/affiliate",
    "/api/v1/admin/affiliate",
    "/api/v1/commissions",
    "/api/v1/admin/commissions",
    "/api/v1/admin/payouts",
    "/api/v1/payouts",
    "/api/v1/billing",
    "/api/v1/checkout",
    "/api/v1/subscriptions",
    "/api/v1/invoices",
    "/api/v1/admin/payments",
    "/api/v1/payment-processors",
];

fn is_finance_path(path: &str) -> bool {
    FINANCE_PREFIXES.iter().any(|p| path.starts_with(p))
}

pub struct AuthUser {
    pub user_id: String,
    pub tenant_id: String,
    pub email: String,
    pub role: String,
    pub is_admin: bool,
    pub token: String,
    pub impersonating: Option<String>,
    pub wsid: Option<String>,
    /// The credential was a durable API KEY, not a person's session (2026-11-24). The account
    /// erasure door refuses it even though the boundary would otherwise admit it.
    pub via_api_key: bool,
    /// When the token was minted (unix seconds), carried so the money/mail doors can tell a
    /// session issued before the provenance claim existed (kanban t_a14ad547).
    pub iat: i64,
    /// Where this token came from — set by every mint site in this app, absent on a token minted
    /// by hand with `JWT_SECRET` (`auth::session_provenance`).
    pub origin: Option<String>,
}

#[async_trait::async_trait]
impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app_state = AppState::from_ref(state);

        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"error": "Missing authorization header"})),
                )
                    .into_response()
            })?;

        let token = auth_header.strip_prefix("Bearer ").ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "Invalid authorization format"})),
            )
                .into_response()
        })?;

        let mut validation = Validation::default();
        validation.set_issuer(&[JWT_ISSUER]);
        validation.set_audience(&[JWT_AUDIENCE]);
        validation.validate_exp = true;
        validation.required_spec_claims.clear();
        validation.required_spec_claims.insert("exp".to_string());

        let token_data = match decode::<Claims>(
            token,
            &DecodingKey::from_secret(app_state.jwt_secret.as_bytes()),
            &validation,
        ) {
            Ok(data) => data,
            Err(e) => {
                tracing::debug!("JWT decode error: {e}");
                // Not a valid JWT — before refusing, try it as a durable API key (kanban
                // t_7863696b), the same fallback the auth boundary uses, so a key holder reaches
                // the same handlers a session token does.
                match crate::handlers::api_keys::resolve_api_key(&app_state.pool, token).await {
                    Some(claims) => {
                        // A key may not touch money, admin key or not (see FINANCE_PREFIXES).
                        if is_finance_path(parts.uri.path()) {
                            tracing::warn!(
                                path = %parts.uri.path(),
                                "refused a finance route for an API key — money routes need a signed-in person"
                            );
                            return Err((
                                StatusCode::FORBIDDEN,
                                Json(json!({
                                    "error": "This route moves money, so it cannot be called with an API key. Sign in to the console and use the screen instead.",
                                    "status": 403
                                })),
                            )
                                .into_response());
                        }
                        return Ok(AuthUser {
                            user_id: claims.sub.clone(),
                            tenant_id: claims.tenant_id.clone(),
                            email: claims.email.clone(),
                            is_admin: claims.role == "admin",
                            role: claims.role.clone(),
                            token: token.to_string(),
                            impersonating: claims.impersonating.clone(),
                            wsid: claims.wsid.clone(),
                            // A durable key, not a person. The erasure handler refuses it.
                            via_api_key: true,
                            iat: claims.iat as i64,
                            origin: claims.origin.clone(),
                        });
                    }
                    None => {
                        return Err((
                            StatusCode::UNAUTHORIZED,
                            Json(json!({"error": "Invalid or expired token"})),
                        )
                            .into_response());
                    }
                }
            }
        };

        let token_str = token.to_string();

        Ok(AuthUser {
            user_id: token_data.claims.sub,
            tenant_id: token_data.claims.tenant_id,
            email: token_data.claims.email,
            is_admin: token_data.claims.role == "admin",
            role: token_data.claims.role,
            token: token_str,
            impersonating: token_data.claims.impersonating,
            wsid: token_data.claims.wsid,
            // A decoded JWT is always a person's session, never a key.
            via_api_key: false,
            iat: token_data.claims.iat as i64,
            origin: token_data.claims.origin,
        })
    }
}

/// Helper trait to extract AppState from a ref (avoids cloning)
pub trait FromRef<T> {
    fn from_ref(input: &T) -> Self;
}

impl FromRef<AppState> for AppState {
    fn from_ref(input: &AppState) -> Self {
        input.clone()
    }
}

#[cfg(test)]
mod money_door_tests {
    use super::is_finance_path;

    /// David's rule (ARCHITECTURE 4.14): a machine credential never touches money. These are the
    /// routes that move it, and the ones that must stay open so the rule cannot swallow the product.
    #[test]
    fn money_routes_are_closed_to_keys() {
        for p in [
            "/api/v1/affiliates",
            "/api/v1/affiliate-referrals",
            "/api/v1/affiliate/payouts",
            "/api/v1/admin/affiliate-commissions",
            "/api/v1/commissions",
            "/api/v1/admin/payouts",
            "/api/v1/billing/plan",
            "/api/v1/checkout/create",
            "/api/v1/subscriptions",
            "/api/v1/invoices",
            "/api/v1/admin/payments",
            "/api/v1/payment-processors",
        ] {
            assert!(
                is_finance_path(p),
                "{p} moves money and must be refused to a key"
            );
        }
    }

    #[test]
    fn the_product_stays_open_to_keys() {
        for p in [
            "/api/v1/plans",
            "/api/v1/admin/plans",
            "/api/v1/kinetic/cards",
            "/api/v1/leads",
            "/api/v1/affiliate-products", // a catalogue, not money — but see the note below
        ] {
            let closed = is_finance_path(p);
            if p == "/api/v1/affiliate-products" {
                // Deliberately still closed: the prefix rule is coarse on purpose. A catalogue read
                // that shares a prefix with commissions is cheaper to keep closed than to audit.
                assert!(closed);
            } else {
                assert!(
                    !closed,
                    "{p} is product surface and must stay open to a key"
                );
            }
        }
    }
}

/// THE AFFILIATE PANEL BELONGS TO THE ACCOUNT OWNER (David, 2026-12-11).
///
/// A team member cannot see or change the affiliate programme, and there is deliberately no control
/// anywhere that could grant it — the rule is enforced here, at the door, so a crafted request fails the
/// same way the missing tab does. An affiliate is its own account with its own email (ARCHITECTURE 4.15),
/// which is exactly why somebody's teammate must not be able to read commission data or payout details.
///
/// WHICH ROLES ARE THE ACCOUNT OWNER (measured live 2026-12-12, kanban t_ef7052c9). The public signup
/// door writes `users.role = 'user'` for the person who creates the workspace — every real customer
/// account in this app carries it (`bvpp143@gmail.com`, `xridedrivers@yahoo.com`, …), and an invited
/// teammate is `member`. A gate that only accepted `owner`/`admin` therefore refused the panel to the
/// account's own person and showed every self-serve customer the "team member" sentence. `user`,
/// `account_owner` and `company_admin` are the account's own roles and are accepted; `member` (the
/// invited teammate) is still refused.
pub struct OwnerAuth(pub AuthUser);

impl std::ops::Deref for OwnerAuth {
    type Target = AuthUser;
    fn deref(&self) -> &AuthUser {
        &self.0
    }
}

#[async_trait::async_trait]
impl<S> FromRequestParts<S> for OwnerAuth
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = AuthUser::from_request_parts(parts, state).await?;
        let owner = auth.is_admin
            || auth.role.eq_ignore_ascii_case("owner")
            || auth.role.eq_ignore_ascii_case("account_owner")
            || auth.role.eq_ignore_ascii_case("admin")
            || auth.role.eq_ignore_ascii_case("company_admin")
            || auth.role.eq_ignore_ascii_case("user");
        if owner {
            Ok(OwnerAuth(auth))
        } else {
            tracing::warn!(
                user = %auth.user_id,
                role = %auth.role,
                path = %parts.uri.path(),
                "refused the affiliate panel for a non-owner role"
            );
            Err((
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "The affiliate programme belongs to the account owner. A team member cannot see or change it — an affiliate is its own account with its own email.",
                    "status": 403
                })),
            )
                .into_response())
        }
    }
}
