//! cargo run --example demo --features axum07   then open http://127.0.0.1:3077/app/dashboard
//! Add ?as=user to any URL to see the non-admin view (no toggle, admin paths refused).
use view_switch::axum::{http::HeaderMap, middleware::from_fn_with_state, response::Html, routing::get, Router};
use view_switch::{guard, router, Config, NavSet, ViewHost, ViewSwitch, Viewer};

#[derive(Clone)]
struct DemoHost;
impl ViewHost for DemoHost {
    async fn viewer(&self, h: &HeaderMap) -> Option<Viewer> {
        let user = h.get("referer").and_then(|r| r.to_str().ok()).map_or(false, |r| r.contains("as=user"));
        Some(Viewer { user_id: "demo".into(), is_admin: !user, tenant_id: Some("demo".into()), viewing_as: None })
    }
}

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">
<link rel=stylesheet href="/api/view-switch/assets/view-switch.css">
<style>body{margin:0;font-family:system-ui;display:flex;height:100vh}main{flex:1;display:flex;flex-direction:column}
.top{padding:12px 20px;border-bottom:1px solid #e4e6eb;display:flex;gap:10px;align-items:center}
.menu{display:none}@media(max-width:767px){.menu{display:inline}}</style>
<aside id=side></aside><main><div class=top><button class=menu onclick="vs.open()">Menu</button><b id=t></b></div><div id=banner></div>
<div style="padding:20px">Page: <code id=p></code></div></main>
<script src="/api/view-switch/assets/view-switch.js"></script>
<script>document.getElementById('p').textContent=location.pathname;document.getElementById('t').textContent=document.title||'Demo';
var vs=ViewSwitch.mount(document.getElementById('side'),{banner:document.getElementById('banner')});</script>"#;

#[tokio::main]
async fn main() {
    let nav = NavSet::from_json(include_str!("../nav-examples/funnelswift.json")).unwrap();
    let vs = ViewSwitch::new(DemoHost, Config { brand: "FunnelSwift".into(), secure_cookie: false, ..Config::default() }, nav).unwrap();
    let app = Router::new()
        .fallback(get(|| async { Html(PAGE) }))
        .merge(router(vs.clone()))
        .layer(from_fn_with_state(vs, guard::<DemoHost>));
    let l = tokio::net::TcpListener::bind("127.0.0.1:3077").await.unwrap();
    println!("http://127.0.0.1:3077/app/dashboard");
    view_switch::axum::serve(l, app).await.unwrap();
}
