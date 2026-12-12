//! Payment processors — THREE selectable slots and ONE active processor per workspace
//! (kanban t_a1329c01, the CoreSwift pattern from t_4241f51d).
//!
//! Every money path in this app was built around ONE provider. The owner is now choosing between
//! Stripe direct, NMI and Electronic Payments (EPI), so the choice is a SETTING: each workspace may
//! hold all three slots, exactly one of them is active for checkout, and switching is one request.
//!
//! What this module owns:
//!   * the three slots, stored in `provider_keys` beside every other credential. The primary secret
//!     is `api_key` and the companion credentials live one-per-value in `provider_keys.secrets`;
//!     both are `enc:v1:` sealed by `security::provider_key_crypto`. Nothing here is ever logged or
//!     returned in clear — reads answer `api_key_masked` / `secrets_masked`, and only the account
//!     administrator can ask.
//!   * the active-processor setting (`payment_processor_settings`, one row per workspace).
//!   * a TEST CONNECTION per slot that never moves money.
//!   * one signed receiver per provider, on its own public prefix.
//!
//! Deliberately out of scope: prices, charging, subscriptions.

pub mod adapters;
pub mod rails;
pub mod slots;
pub mod test_connection;
pub mod webhooks;

use crate::state::AppState;
use axum::Router;

/// The account-administrator surface. Session-authenticated like every other console module; the
/// credential lives in `provider_keys`, which is why this lives next to it rather than in billing.
pub fn router() -> Router<AppState> {
    Router::new()
        // GET  — the three slots, which is active, and the webhook address for each.
        // PUT  — choose the active processor (a setting, not a deploy).
        .route(
            "/api/v1/payment-processors",
            axum::routing::get(slots::list_processors).put(slots::set_active),
        )
        // PUT — save ONE slot's credentials (blank keeps the stored value; a mask is never stored).
        .route(
            "/api/v1/payment-processors/:provider",
            axum::routing::put(slots::save_slot),
        )
        // POST — prove one slot's credentials with a call that cannot move money.
        .route(
            "/api/v1/payment-processors/:provider/test",
            axum::routing::post(test_connection::test_processor),
        )
}
