//! What the host app tells view-switch about the person calling.

use std::future::Future;

use crate::axum::http::HeaderMap;
use crate::mode::Mode;
use crate::nav::Item;

/// The signed-in person, as the host app knows them.
#[derive(Debug, Clone, Default)]
pub struct Viewer {
    /// The host's own user id (only used to hand back to `remember_mode` / `saved_mode`).
    pub user_id: String,
    /// May this person use the Admin view? Super admins / platform staff only.
    pub is_admin: bool,
    /// Current workspace / tenant id. Fills `{tenant}` in menu links.
    pub tenant_id: Option<String>,
    /// Display name of the account an admin has switched into, if any. The widget shows a
    /// "You're viewing X's workspace" banner with a way back.
    pub viewing_as: Option<String>,
}

/// Implement this once per app. Everything except `viewer` has a default.
pub trait ViewHost: Clone + Send + Sync + 'static {
    /// Who is calling, from the app's own session (JWT, cookie, ...). `None` = not signed in.
    fn viewer(&self, headers: &HeaderMap) -> impl Future<Output = Option<Viewer>> + Send;

    /// Hide an item this viewer can't use (role, plan). Features ship switched on, so the
    /// default shows everything; use this for permissions, not for feature switches.
    fn item_visible(&self, _viewer: &Viewer, _item: &Item) -> bool {
        true
    }

    /// Optional: keep the choice per user on the server as well as in the cookie.
    fn remember_mode(&self, _viewer: &Viewer, _mode: Mode) -> impl Future<Output = ()> + Send {
        async {}
    }

    /// Optional: the per-user saved choice, used when the browser has no cookie yet.
    fn saved_mode(&self, _viewer: &Viewer) -> impl Future<Output = Option<Mode>> + Send {
        async { None }
    }
}
