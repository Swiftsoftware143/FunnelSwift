use tower::ServiceExt;
use view_switch::axum::{
    body::{to_bytes, Body},
    http::{header, HeaderMap, Request, StatusCode},
    middleware::from_fn_with_state,
    routing::get,
    Router,
};
use view_switch::{guard, router, Config, Mode, NavSet, ViewHost, ViewSwitch, Viewer};

/// Test host: the `x-test-user` header says who is calling.
#[derive(Clone)]
struct TestHost;
impl ViewHost for TestHost {
    async fn viewer(&self, h: &HeaderMap) -> Option<Viewer> {
        match h.get("x-test-user")?.to_str().ok()? {
            "admin" => Some(Viewer { user_id: "u1".into(), is_admin: true, tenant_id: Some("t1".into()), viewing_as: None }),
            "user" => Some(Viewer { user_id: "u2".into(), is_admin: false, tenant_id: Some("t2".into()), viewing_as: None }),
            "viewer-as" => Some(Viewer { user_id: "u1".into(), is_admin: true, tenant_id: Some("t9".into()), viewing_as: Some("Bright Smile Dental".into()) }),
            _ => None,
        }
    }
    fn item_visible(&self, v: &Viewer, item: &view_switch::Item) -> bool {
        item.needs.as_deref() != Some("owner") || v.is_admin
    }
}

fn nav() -> NavSet {
    NavSet::from_json(include_str!("../nav-examples/funnelswift.json")).unwrap()
}

fn app() -> Router {
    let vs = ViewSwitch::new(TestHost, Config { brand: "FunnelSwift".into(), ..Config::default() }, nav()).unwrap();
    Router::new()
        .route("/admin/dashboard", get(|| async { "admin page" }))
        .route("/api/admin/stats", get(|| async { "{}" }))
        .route("/app/dashboard", get(|| async { "workspace page" }))
        .merge(router(vs.clone()))
        .layer(from_fn_with_state(vs, guard::<TestHost>))
}

async fn call(req: Request<Body>) -> (StatusCode, HeaderMap, serde_json::Value, String) {
    let res = app().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let json = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    (status, headers, json, text)
}

fn get_as(path: &str, user: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::get(path).header("x-test-user", user);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}

fn post_mode(user: &str, mode: &str) -> Request<Body> {
    Request::post("/api/view-switch/mode")
        .header("x-test-user", user)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(r#"{{"mode":"{mode}"}}"#)))
        .unwrap()
}

#[tokio::test]
async fn bundled_funnelswift_menu_is_valid_and_short() {
    let n = nav();
    assert!(n.validate(&Config::default().admin_prefixes, 7).is_empty());
    let count: usize = n.workspace.iter().map(|g| g.items.len()).sum();
    assert_eq!(count, 20, "19 links plus the Create card button");
    assert_eq!(n.workspace[1].items[0].style.as_deref(), Some("button"));
    assert_eq!(n.workspace.len(), 7);
}

#[tokio::test]
async fn state_defaults_to_workspace_and_shows_toggle_for_admin() {
    let (s, _, j, _) = call(get_as("/api/view-switch/state", "admin", None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["mode"], "workspace");
    assert_eq!(j["can_admin"], true);
    assert_eq!(j["home"], "/app/dashboard");
}

#[tokio::test]
async fn signed_out_gets_401() {
    let (s, ..) = call(get_as("/api/view-switch/nav", "nobody", None)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn admin_can_switch_and_cookie_is_set() {
    let (s, h, j, _) = call(post_mode("admin", "admin")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["home"], "/admin/dashboard");
    let c = h.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(c.starts_with("vs_mode=admin;") && c.contains("HttpOnly") && c.contains("Secure"), "{c}");
}

#[tokio::test]
async fn non_admin_cannot_switch_to_admin() {
    let (s, h, ..) = call(post_mode("user", "admin")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(h.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn forged_admin_cookie_is_ignored_for_non_admin() {
    let (_, _, j, _) = call(get_as("/api/view-switch/nav", "user", Some("vs_mode=admin"))).await;
    assert_eq!(j["mode"], "workspace");
    assert_eq!(j["can_admin"], false);
    let text = j["groups"].to_string();
    assert!(!text.contains("/admin/"), "admin links leaked: {text}");
    assert!(!text.contains("Billing"), "owner-only item should be hidden for this user");
}

#[tokio::test]
async fn admin_nav_has_only_admin_groups() {
    let (_, h, j, _) = call(get_as("/api/view-switch/nav", "admin", Some("theme=dark; vs_mode=admin"))).await;
    assert_eq!(j["mode"], "admin");
    assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), "no-store");
    let groups = j["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 6);
    assert!(groups.iter().flat_map(|g| g["items"].as_array().unwrap()).all(|i| i["href"].as_str().unwrap().starts_with("/admin/")));
    assert_eq!(j["help"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn non_admin_is_kept_out_of_admin_paths() {
    let (s, h, ..) = call(get_as("/admin/dashboard", "user", None)).await;
    assert!(s.is_redirection());
    assert_eq!(h.get(header::LOCATION).unwrap(), "/app/dashboard");
    let (s, ..) = call(get_as("/api/admin/stats", "user", None)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn admin_deep_link_switches_view() {
    let (s, h, _, body) = call(get_as("/admin/dashboard", "admin", Some("vs_mode=workspace"))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, "admin page");
    assert!(h.get(header::SET_COOKIE).unwrap().to_str().unwrap().starts_with("vs_mode=admin"));
    // already in admin: no cookie churn
    let (_, h, ..) = call(get_as("/admin/dashboard", "admin", Some("vs_mode=admin"))).await;
    assert!(h.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn signed_out_admin_path_passes_to_app_auth() {
    let (s, _, _, body) = call(get_as("/admin/dashboard", "nobody", None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, "admin page", "the app's own sign-in check decides here");
}

#[tokio::test]
async fn workspace_pages_untouched() {
    let (s, h, _, body) = call(get_as("/app/dashboard", "user", None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, "workspace page");
    assert!(h.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn viewing_as_is_reported() {
    let (_, _, j, _) = call(get_as("/api/view-switch/state", "viewer-as", Some("vs_mode=workspace"))).await;
    assert_eq!(j["viewing_as"], "Bright Smile Dental");
}

#[tokio::test]
async fn widget_files_are_served() {
    let (s, h, _, body) = call(get_as("/api/view-switch/assets/view-switch.js", "nobody", None)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h.get(header::CONTENT_TYPE).unwrap().to_str().unwrap().starts_with("text/javascript"));
    assert!(body.contains("window.ViewSwitch"));
    let (s, ..) = call(get_as("/api/view-switch/assets/view-switch.css", "nobody", None)).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn bad_menu_fails_at_startup() {
    let mut n = nav();
    n.admin[0].items[0].href = "/app/oops".into();
    let dup = n.workspace[0].items[0].clone();
    n.workspace[0].items.push(dup);
    let errs = ViewSwitch::new(TestHost, Config::default(), n).err().unwrap();
    assert!(errs.iter().any(|e| matches!(e, view_switch::NavError::AdminLinkOutsideAdmin { .. })));
    assert!(errs.iter().any(|e| matches!(e, view_switch::NavError::DuplicateId(_))));
    assert!(errs.iter().any(|e| matches!(e, view_switch::NavError::HomeMissing(Mode::Admin))));
}

#[tokio::test]
async fn bad_mode_value_is_400() {
    let (s, ..) = call(post_mode("admin", "root")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
