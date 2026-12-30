//! HTTP side: three small endpoints, the widget files, and a guard for admin paths.
//!
//! | Method | Path                              | What it does                                  |
//! |--------|-----------------------------------|-----------------------------------------------|
//! | GET    | `{base}/state`                    | current view, whether Admin is allowed, home  |
//! | POST   | `{base}/mode`  `{"mode":"admin"}` | switch view (403 for non-admins), sets cookie |
//! | GET    | `{base}/nav`                      | the menu for the current view, filtered       |
//! | GET    | `{base}/assets/view-switch.js`    | the sidebar widget                            |
//! | GET    | `{base}/assets/view-switch.css`   | its styles                                    |

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use crate::host::{ViewHost, Viewer};
use crate::mode::{self, Mode};
use crate::nav::{path_under, NavError, NavSet};

#[derive(Debug, Clone)]
pub struct Config {
    /// Where the endpoints live. Default `/api/view-switch`.
    pub base: String,
    /// Cookie name. Default `vs_mode`. Give each app its own if they share a domain.
    pub cookie: String,
    /// Paths that belong to the Admin view, pages and API both, e.g. `["/admin", "/api/admin"]`.
    pub admin_prefixes: Vec<String>,
    /// Add `Secure` to the cookie. Turn on behind HTTPS (all live apps).
    pub secure_cookie: bool,
    /// Where an admin lands the first time, before they've picked. Default: My Workspace.
    pub admin_by_default: bool,
    /// Longest group allowed by `validate`. Default 7.
    pub max_per_group: usize,
    /// App name for the widget header.
    pub brand: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            base: "/api/view-switch".into(),
            cookie: "vs_mode".into(),
            admin_prefixes: vec!["/admin".into(), "/api/admin".into()],
            secure_cookie: true,
            admin_by_default: false,
            max_per_group: 7,
            brand: "App".into(),
        }
    }
}

struct Inner<H> {
    host: H,
    cfg: Config,
    nav: NavSet,
}

/// Shared handle. Cheap to clone.
pub struct ViewSwitch<H> {
    inner: Arc<Inner<H>>,
}

impl<H> Clone for ViewSwitch<H> {
    fn clone(&self) -> Self {
        ViewSwitch { inner: self.inner.clone() }
    }
}

impl<H: ViewHost> ViewSwitch<H> {
    /// Validates the menu first, so a broken menu fails at start-up, not in front of a user.
    pub fn new(host: H, cfg: Config, nav: NavSet) -> Result<Self, Vec<NavError>> {
        let errs = nav.validate(&cfg.admin_prefixes, cfg.max_per_group);
        if !errs.is_empty() {
            return Err(errs);
        }
        Ok(ViewSwitch { inner: Arc::new(Inner { host, cfg, nav }) })
    }

    pub fn config(&self) -> &Config {
        &self.inner.cfg
    }
    pub fn nav(&self) -> &NavSet {
        &self.inner.nav
    }

    fn is_admin_path(&self, path: &str) -> bool {
        self.inner.cfg.admin_prefixes.iter().any(|p| path_under(path, p))
    }

    fn cookie_mode(&self, headers: &HeaderMap) -> Option<Mode> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(|c| mode::cookie_value(c, &self.inner.cfg.cookie))
            .and_then(Mode::parse)
    }

    /// The view this request is in. Public so host pages can use it too.
    pub async fn current_mode(&self, viewer: &Viewer, headers: &HeaderMap) -> Mode {
        let requested = self.cookie_mode(headers);
        let saved = if requested.is_none() && viewer.is_admin {
            self.inner.host.saved_mode(viewer).await
        } else {
            None
        };
        mode::resolve(requested, saved, viewer.is_admin, self.inner.cfg.admin_by_default)
    }

    fn set_cookie(&self, m: Mode) -> HeaderValue {
        HeaderValue::from_str(&mode::set_cookie(&self.inner.cfg.cookie, m, self.inner.cfg.secure_cookie))
            .expect("cookie is ascii")
    }
}

/// The routes, ready to `.merge()` into the app's router.
pub fn router<H: ViewHost, S>(vs: ViewSwitch<H>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let b = vs.inner.cfg.base.trim_end_matches('/').to_string();
    Router::new()
        .route(&format!("{b}/state"), get(state_h::<H>))
        .route(&format!("{b}/mode"), post(mode_h::<H>))
        .route(&format!("{b}/nav"), get(nav_h::<H>))
        .route(&format!("{b}/assets/view-switch.js"), get(js_h))
        .route(&format!("{b}/assets/view-switch.css"), get(css_h))
        .with_state(vs)
}

fn unauthorized() -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": "Sign in first" }))).into_response()
}

async fn state_h<H: ViewHost>(State(vs): State<ViewSwitch<H>>, headers: HeaderMap) -> Response {
    let Some(v) = vs.inner.host.viewer(&headers).await else { return unauthorized() };
    let m = vs.current_mode(&v, &headers).await;
    Json(json!({
        "mode": m,
        "can_admin": v.is_admin,
        "home": crate::nav::fill(vs.inner.nav.home(m), v.tenant_id.as_deref()),
        "brand": vs.inner.cfg.brand,
        "viewing_as": v.viewing_as,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ModeBody {
    mode: String,
}

async fn mode_h<H: ViewHost>(State(vs): State<ViewSwitch<H>>, headers: HeaderMap, Json(body): Json<ModeBody>) -> Response {
    let Some(v) = vs.inner.host.viewer(&headers).await else { return unauthorized() };
    let Some(m) = Mode::parse(&body.mode) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "mode must be workspace or admin" }))).into_response();
    };
    if m == Mode::Admin && !v.is_admin {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "This account can't open the Admin view" }))).into_response();
    }
    vs.inner.host.remember_mode(&v, m).await;
    let mut res = Json(json!({
        "mode": m,
        "home": crate::nav::fill(vs.inner.nav.home(m), v.tenant_id.as_deref()),
    }))
    .into_response();
    res.headers_mut().append(header::SET_COOKIE, vs.set_cookie(m));
    res
}

async fn nav_h<H: ViewHost>(State(vs): State<ViewSwitch<H>>, headers: HeaderMap) -> Response {
    let Some(v) = vs.inner.host.viewer(&headers).await else { return unauthorized() };
    let m = vs.current_mode(&v, &headers).await;
    let host = &vs.inner.host;
    let groups = vs.inner.nav.for_viewer(m, v.tenant_id.as_deref(), |i| host.item_visible(&v, i));
    let help: Vec<_> = vs.inner.nav.help.iter().filter(|i| host.item_visible(&v, i)).cloned().collect();
    let mut res = Json(json!({
        "mode": m,
        "can_admin": v.is_admin,
        "home": crate::nav::fill(vs.inner.nav.home(m), v.tenant_id.as_deref()),
        "brand": vs.inner.cfg.brand,
        "viewing_as": v.viewing_as,
        "groups": groups,
        "help": help,
    }))
    .into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn js_h() -> Response {
    asset(crate::WIDGET_JS, "text/javascript; charset=utf-8")
}
async fn css_h() -> Response {
    asset(crate::WIDGET_CSS, "text/css; charset=utf-8")
}
fn asset(body: &'static str, ct: &'static str) -> Response {
    let mut r = body.into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=300"));
    r
}

/// Middleware for the whole app (`axum::middleware::from_fn_with_state(vs.clone(), guard::<H>)`).
///
/// On admin paths only:
/// * not signed in: passes through, so the app's own sign-in handling answers;
/// * signed in, not an admin: API paths get 403, pages redirect to the workspace home;
/// * admin whose view is My Workspace: the request goes through and the response switches
///   the view to Admin, so a bookmarked admin link opens with the admin menu.
///
/// This is a second lock, not the only one: keep the app's own admin checks.
pub async fn guard<H: ViewHost>(State(vs): State<ViewSwitch<H>>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if !vs.is_admin_path(&path) {
        return next.run(req).await;
    }
    let headers = req.headers().clone();
    let Some(v) = vs.inner.host.viewer(&headers).await else { return next.run(req).await };
    if !v.is_admin {
        if path.starts_with("/api") {
            return (StatusCode::FORBIDDEN, Json(json!({ "error": "Admin only" }))).into_response();
        }
        let home = crate::nav::fill(vs.inner.nav.home(Mode::Workspace), v.tenant_id.as_deref());
        return Redirect::to(&home).into_response();
    }
    let switch = vs.current_mode(&v, &headers).await != Mode::Admin && !path.starts_with("/api");
    let mut res = next.run(req).await;
    if switch {
        res.headers_mut().append(header::SET_COOKIE, vs.set_cookie(Mode::Admin));
        vs.inner.host.remember_mode(&v, Mode::Admin).await;
    }
    res
}
