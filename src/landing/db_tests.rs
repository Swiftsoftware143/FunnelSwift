//! End-to-end tests against a real Postgres, through the app's own router: auth boundary, tenant
//! scope and row-level security included. Skipped unless a THROWAWAY database is named:
//!
//! ```text
//! FUNNELSWIFT_TEST_DATABASE_URL=postgres://app_funnelswift:…@localhost/fs_test \
//! FUNNELSWIFT_TEST_OWNER_URL=postgres://owner:…@localhost/fs_test cargo test landing
//! ```
//!
//! The owner URL runs the migrations. Never point either one at the live database.

use crate::state::AppState;
use axum::{
    body::Body,
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use std::sync::Once;
use tower::ServiceExt;
use uuid::Uuid;

const BROWSER: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X)";

struct App {
    router: Router,
    svc: sqlx::PgPool,
    state: AppState,
}

async fn app() -> Option<App> {
    let (Ok(url), Ok(owner)) = (
        std::env::var("FUNNELSWIFT_TEST_DATABASE_URL"),
        std::env::var("FUNNELSWIFT_TEST_OWNER_URL"),
    ) else {
        eprintln!("skipped: FUNNELSWIFT_TEST_DATABASE_URL / FUNNELSWIFT_TEST_OWNER_URL not set");
        return None;
    };
    static ENV: Once = Once::new();
    ENV.call_once(|| {
        std::env::set_var("DATABASE_URL", &url);
        std::env::set_var("MIGRATION_DATABASE_URL", &owner);
    });
    let db = crate::db::Database::new().await.expect("test database");
    static MIGRATED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    MIGRATED
        .get_or_init(|| async {
            db.migrate().await.expect("migrations");
            // Exits the process if a new table lacks forced row-level security.
            db.verify_rls_posture().await;
            super::starters::seed(db.service_pool())
                .await
                .expect("starters");
        })
        .await;
    let state = AppState::new(
        db.pool().clone(),
        db.schema().clone(),
        "test-secret".into(),
        "test-internal".into(),
        "http://localhost:1".into(),
        "http://localhost:1".into(),
    );
    let door = crate::mcp::build_door(state.clone()).expect("door");
    let router = crate::create_router(
        state.clone(),
        crate::body_deadline::BodyReadDeadline::from_env(),
        door,
    );
    Some(App {
        router,
        svc: db.service_pool().clone(),
        state,
    })
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    text: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
    }
}

impl App {
    async fn send(
        &self,
        method: &str,
        host: &str,
        path: &str,
        key: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .header("user-agent", BROWSER);
        if let Some(k) = key {
            r = r.header("authorization", format!("Bearer {k}"));
        }
        let req = match body {
            Some(b) => r
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => r.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        Reply {
            status,
            headers,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn api(&self, method: &str, path: &str, key: &str, body: Value) -> Reply {
        let body = (method != "GET" && method != "DELETE").then_some(body);
        self.send(method, "app.funnelswift.net", path, Some(key), body)
            .await
    }

    /// A workspace with one user of `role`, and an API key that user minted.
    async fn workspace(&self, role: &str) -> (Uuid, String) {
        let (t, u) = (Uuid::new_v4(), Uuid::new_v4());
        let tag = t.simple().to_string();
        sqlx::query("INSERT INTO tenants (id, name, slug) VALUES ($1, 'Acme Pools', $2)")
            .bind(t)
            .bind(format!("w-{tag}"))
            .execute(&self.svc)
            .await
            .unwrap();
        sqlx::query("INSERT INTO users (id, tenant_id, email, password_hash, name, role) VALUES ($1, $2, $3, 'x', 'Pat', $4)")
            .bind(u)
            .bind(t)
            .bind(format!("{tag}@example.com"))
            .bind(role)
            .execute(&self.svc)
            .await
            .unwrap();
        let key = format!("fs_{}{}", tag, Uuid::new_v4().simple());
        let hash = hex::encode(ring::digest::digest(&ring::digest::SHA256, key.as_bytes()));
        sqlx::query("INSERT INTO api_keys (id, tenant_id, name, key_prefix, key_hash, key_sealed, created_by) VALUES ($1, $2, 'test', 'fs_', $3, 'enc:v1:x', $4)")
            .bind(Uuid::new_v4())
            .bind(t)
            .bind(hash)
            .bind(u)
            .execute(&self.svc)
            .await
            .unwrap();
        (t, key)
    }

    async fn setting(&self, tenant: Uuid, key: &str, value: &str) {
        sqlx::query("INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1, $2, $3, to_jsonb($4::text))")
            .bind(Uuid::new_v4())
            .bind(tenant)
            .bind(key)
            .bind(value)
            .execute(&self.svc)
            .await
            .unwrap();
    }

    async fn template(&self, key: &str) -> String {
        let id: Uuid = sqlx::query_scalar("SELECT id FROM page_templates WHERE starter_key = $1")
            .bind(key)
            .fetch_one(&self.svc)
            .await
            .unwrap();
        id.to_string()
    }
}

fn unique(what: &str) -> String {
    format!("{what} {}", &Uuid::new_v4().simple().to_string()[..8])
}

#[tokio::test]
async fn a_template_becomes_a_page_on_the_workspace_domain_and_its_form_makes_a_lead() {
    let Some(app) = app().await else { return };
    let (tenant, key) = app.workspace("owner").await;
    let domain = format!("{}.example.org", tenant.simple());
    app.setting(tenant, "custom_domain", &domain).await;
    app.setting(tenant, "custom_domain_status", "verified")
        .await;

    let list = app
        .api("GET", "/api/v1/page-templates", &key, json!({}))
        .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.text);
    assert!(list.json()["templates"].as_array().unwrap().len() >= 42);

    let t = app.template("pool-service/website").await;
    let made = app
        .api(
            "POST",
            "/api/v1/landing-pages",
            &key,
            json!({"name": unique("Pool page"), "template_id": t}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    let page = made.json();
    let (id, slug) = (
        page["id"].as_str().unwrap().to_string(),
        page["slug"].as_str().unwrap().to_string(),
    );
    assert_eq!(
        page["url"],
        json!(format!("https://{domain}/funnel/{slug}"))
    );
    assert_eq!(page["published"], json!(false));
    let path = format!("/funnel/{slug}");
    let lead = json!({"name": "Ann Lee", "email": "ann@visitor.example", "phone": "+1 305 555 0100", "Pool size (a guess is fine)": "Big", "utm_source": "flyer"});

    // Not public, and takes no lead, until it is published.
    assert_eq!(
        app.send("GET", &domain, &path, None, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.send(
            "POST",
            &domain,
            &format!("{path}/submit"),
            None,
            Some(lead.clone())
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );

    // Edit, then publish.
    let mut doc = page["draft"].clone();
    doc["blocks"][0]["heading"] = json!("Crystal clear, every week");
    doc["seo"]["title"] = json!("Pool cleaning by Acme");
    let saved = app
        .api(
            "PUT",
            &format!("/api/v1/landing-pages/{id}"),
            &key,
            json!({"doc": doc}),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let live = app
        .api(
            "POST",
            &format!("/api/v1/landing-pages/{id}/publish"),
            &key,
            json!({}),
        )
        .await;
    assert_eq!(live.status, StatusCode::OK, "{}", live.text);

    let seen = app.send("GET", &domain, &path, None, None).await;
    assert_eq!(seen.status, StatusCode::OK);
    assert!(
        seen.text.contains("Crystal clear, every week")
            && seen.text.contains("<title>Pool cleaning by Acme</title>")
    );
    assert!(seen.text.contains(&format!(
        "rel=\"canonical\" href=\"https://{domain}{path}\""
    )));
    assert!(!seen.text.contains("noindex"));
    // Another workspace's domain does not serve it.
    let (other, _) = app.workspace("owner").await;
    let other_domain = format!("{}.example.org", other.simple());
    app.setting(other, "custom_domain", &other_domain).await;
    app.setting(other, "custom_domain_status", "verified").await;
    assert_eq!(
        app.send("GET", &other_domain, &path, None, None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // The form uses the funnel's own capture door.
    let sent = app
        .send("POST", &domain, &format!("{path}/submit"), None, Some(lead))
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.text);
    let (email, source, fields): (String, String, Value) =
        sqlx::query_as("SELECT email, source, custom_fields FROM leads WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&app.svc)
            .await
            .unwrap();
    assert_eq!(
        (email.as_str(), source.as_str()),
        ("ann@visitor.example", "funnel")
    );
    assert_eq!(fields["Pool size (a guess is fine)"], json!("Big"));
    assert_eq!(fields["utm_source"], json!("flyer"));

    let after = app
        .api(
            "GET",
            &format!("/api/v1/landing-pages/{id}"),
            &key,
            json!({}),
        )
        .await
        .json();
    assert_eq!(
        (after["views"].clone(), after["leads"].clone()),
        (json!(1), json!(1))
    );

    // A draft change is not public until the next publish; unpublish takes the page down.
    doc["blocks"][0]["heading"] = json!("Draft only");
    app.api(
        "PUT",
        &format!("/api/v1/landing-pages/{id}"),
        &key,
        json!({"doc": doc}),
    )
    .await;
    assert!(!app
        .send("GET", &domain, &path, None, None)
        .await
        .text
        .contains("Draft only"));
    app.api(
        "POST",
        &format!("/api/v1/landing-pages/{id}/unpublish"),
        &key,
        json!({}),
    )
    .await;
    assert_eq!(
        app.send("GET", &domain, &path, None, None).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn an_unfinished_page_is_refused_and_a_hidden_page_leaves_the_sitemap() {
    let Some(app) = app().await else { return };
    let (_, key) = app.workspace("owner").await;
    let t = app.template("handyman/packages").await;
    let page = app
        .api(
            "POST",
            "/api/v1/landing-pages",
            &key,
            json!({"name": unique("Fixit"), "template_id": t}),
        )
        .await
        .json();
    let (id, slug) = (
        page["id"].as_str().unwrap().to_string(),
        page["slug"].as_str().unwrap().to_string(),
    );
    let publish = format!("/api/v1/landing-pages/{id}/publish");
    let no = app.api("POST", &publish, &key, json!({})).await;
    assert_eq!(no.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(no.text.contains("[Your price]"), "{}", no.text);

    let mut doc = page["draft"].clone();
    for p in doc["blocks"][1]["plans"].as_array_mut().unwrap() {
        p["price"] = json!("$150");
    }
    let save = |doc: Value| {
        let (app, id, key) = (&app, id.clone(), key.clone());
        async move {
            app.api(
                "PUT",
                &format!("/api/v1/landing-pages/{id}"),
                &key,
                json!({"doc": doc}),
            )
            .await
        }
    };
    save(doc.clone()).await;
    assert_eq!(
        app.api("POST", &publish, &key, json!({})).await.status,
        StatusCode::OK
    );
    let map = || {
        app.send(
            "GET",
            "funnelswift.net",
            "/api/v1/seo/sitemap.xml",
            None,
            None,
        )
    };
    assert!(map().await.text.contains(&format!("/funnel/{slug}<")));
    doc["seo"]["noindex"] = json!(true);
    save(doc).await;
    app.api("POST", &publish, &key, json!({})).await;
    assert!(!map().await.text.contains(&format!("/funnel/{slug}<")));
    let html = app
        .send(
            "GET",
            "funnelswift.net",
            &format!("/funnel/{slug}"),
            None,
            None,
        )
        .await
        .text;
    assert!(html.contains("noindex,nofollow"));
}

#[tokio::test]
async fn blocks_added_to_an_old_funnel_change_nothing_until_published() {
    let Some(app) = app().await else { return };
    let (_, key) = app.workspace("owner").await;
    let f = app
        .api(
            "POST",
            "/api/v1/funnels",
            &key,
            json!({"name": unique("Webinar"), "headline": "The simple page"}),
        )
        .await
        .json();
    let (id, path) = (
        f["id"].as_str().unwrap().to_string(),
        format!("/funnel/{}", f["slug"].as_str().unwrap()),
    );
    let get = || app.send("GET", "funnelswift.net", &path, None, None);
    let t = app.template("moving/quote").await;
    let made = app
        .api(
            "POST",
            "/api/v1/landing-pages",
            &key,
            json!({"funnel_id": id, "template_id": t}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    assert!(get().await.text.contains("The simple page"));
    app.api(
        "POST",
        &format!("/api/v1/landing-pages/{id}/publish"),
        &key,
        json!({}),
    )
    .await;
    assert!(get().await.text.contains("Where are you headed?"));
    let row = app
        .api("GET", "/api/v1/funnels", &key, json!({}))
        .await
        .json();
    assert_eq!(row[0]["blocks_published"], json!(true));
    // A copy brings the blocks as a draft; deleting the funnel takes them with it.
    let copy = app
        .api(
            "POST",
            &format!("/api/v1/funnels/{id}/duplicate"),
            &key,
            json!({}),
        )
        .await
        .json();
    let copy = app
        .api(
            "GET",
            &format!("/api/v1/landing-pages/{}", copy["id"].as_str().unwrap()),
            &key,
            json!({}),
        )
        .await
        .json();
    assert_eq!(copy["published"], json!(false));
    app.api(
        "POST",
        &format!("/api/v1/landing-pages/{id}/unpublish"),
        &key,
        json!({}),
    )
    .await;
    assert!(get().await.text.contains("The simple page"));
    assert_eq!(
        app.api("DELETE", &format!("/api/v1/funnels/{id}"), &key, json!({}))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        app.api(
            "GET",
            &format!("/api/v1/landing-pages/{id}"),
            &key,
            json!({})
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn templates_stay_on_their_own_shelf() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.workspace("admin").await;
    let (_, a) = app.workspace("owner").await;
    let (_, b) = app.workspace("owner").await;
    let has = |list: &Value, id: &str| {
        list["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(id))
    };

    // A workspace's own template: theirs alone.
    let name = unique("Mine");
    let own = app
        .api(
            "POST",
            "/api/v1/page-templates",
            &a,
            json!({"name": name, "business_type": "moving"}),
        )
        .await;
    assert_eq!(own.status, StatusCode::CREATED, "{}", own.text);
    let own = own.json()["id"].as_str().unwrap().to_string();
    assert!(has(
        &app.api("GET", "/api/v1/page-templates", &a, json!({}))
            .await
            .json(),
        &own
    ));
    assert!(!has(
        &app.api("GET", "/api/v1/page-templates", &b, json!({}))
            .await
            .json(),
        &own
    ));
    for (m, p) in [("GET", ""), ("PUT", ""), ("DELETE", "")] {
        let r = app
            .api(
                m,
                &format!("/api/v1/page-templates/{own}{p}"),
                &b,
                json!({"name": "Stolen"}),
            )
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{m}");
    }
    let r = app
        .api(
            "POST",
            "/api/v1/landing-pages",
            &b,
            json!({"name": "x", "template_id": own}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // A platform template: hidden until the admin publishes it, and read-only for workspaces.
    let plat = app
        .api(
            "POST",
            "/api/v1/admin/page-templates",
            &admin,
            json!({"name": unique("Agency special"), "business_type": "moving"}),
        )
        .await;
    assert_eq!(plat.status, StatusCode::CREATED, "{}", plat.text);
    let plat = plat.json()["id"].as_str().unwrap().to_string();
    assert!(!has(
        &app.api("GET", "/api/v1/page-templates", &a, json!({}))
            .await
            .json(),
        &plat
    ));
    app.api(
        "PUT",
        &format!("/api/v1/admin/page-templates/{plat}"),
        &admin,
        json!({"is_published": true}),
    )
    .await;
    assert!(has(
        &app.api("GET", "/api/v1/page-templates", &a, json!({}))
            .await
            .json(),
        &plat
    ));
    assert_eq!(
        app.api(
            "PUT",
            &format!("/api/v1/page-templates/{plat}"),
            &a,
            json!({"name": "Hacked"})
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.api(
            "PUT",
            &format!("/api/v1/admin/page-templates/{plat}"),
            &a,
            json!({"name": "Hacked"})
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.api(
            "DELETE",
            &format!("/api/v1/admin/page-templates/{plat}"),
            &admin,
            json!({})
        )
        .await
        .status,
        StatusCode::OK
    );

    // A built-in starter can be hidden but not deleted, and a reseed leaves the admin's edit alone.
    let s = app.template("pharmacy/quote").await;
    assert_eq!(
        app.api(
            "DELETE",
            &format!("/api/v1/admin/page-templates/{s}"),
            &admin,
            json!({})
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    app.api(
        "PUT",
        &format!("/api/v1/admin/page-templates/{s}"),
        &admin,
        json!({"name": "Renamed by admin"}),
    )
    .await;
    assert_eq!(super::starters::seed(&app.svc).await.unwrap(), 0);
    let kept: String =
        sqlx::query_scalar("SELECT name FROM page_templates WHERE starter_key = 'pharmacy/quote'")
            .fetch_one(&app.svc)
            .await
            .unwrap();
    assert_eq!(kept, "Renamed by admin");
}

#[tokio::test]
async fn row_level_security_holds_without_the_handlers() {
    let Some(app) = app().await else { return };
    let (a, key) = app.workspace("owner").await;
    let (b, _) = app.workspace("owner").await;
    app.api(
        "POST",
        "/api/v1/landing-pages",
        &key,
        json!({"name": unique("Secret")}),
    )
    .await;
    let count = |t: Uuid| {
        crate::db::tenant_scope(t, async {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM landing_pages")
                .fetch_one(&app.state.pool)
                .await
                .unwrap()
        })
    };
    assert_eq!((count(a).await, count(b).await), (1, 0));
    let write = crate::db::tenant_scope(b, async {
        sqlx::query("INSERT INTO page_templates (tenant_id, name, doc, is_published) VALUES (NULL, 'x', '{}', true)").execute(&app.state.pool).await
    })
    .await;
    assert!(write.is_err(), "a workspace wrote to the platform library");
    let hidden = crate::db::tenant_scope(b, async {
        sqlx::query("UPDATE page_templates SET name = 'x' WHERE tenant_id IS NULL")
            .execute(&app.state.pool)
            .await
            .unwrap()
            .rows_affected()
    })
    .await;
    assert_eq!(hidden, 0);
}

#[tokio::test]
async fn only_an_admin_key_can_make_a_demo() {
    let Some(app) = app().await else { return };
    let (_, owner) = app.workspace("owner").await;
    let (_, company) = app.workspace("company_admin").await;
    let body = json!({"business": "Joe's Pools"});
    let path = "/api/v1/admin/demo-sites";
    assert_eq!(
        app.send(
            "POST",
            "app.funnelswift.net",
            path,
            None,
            Some(body.clone())
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.api(
            "POST",
            path,
            &format!("fs_{}", "0".repeat(64)),
            body.clone()
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    for k in [&owner, &company] {
        assert_eq!(
            app.api("POST", path, k, body.clone()).await.status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            app.api("GET", path, k, json!({})).await.status,
            StatusCode::FORBIDDEN
        );
    }
    let (_, admin) = app.workspace("admin").await;
    assert_eq!(
        app.api("POST", path, &admin, body).await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn a_demo_is_private_counts_its_views_expires_and_goes_live() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.workspace("admin").await;
    let path = "/api/v1/admin/demo-sites";
    let ask = json!({
        "business": "Joe's Pools", "city": "Hialeah", "phone": "(305) 555-0188", "primary_color": "#0055aa",
        "logo": "javascript:alert(1)", "services": ["Leak detection"], "business_type": "pool-service", "external_ref": unique("prospect"),
    });
    let made = app.api("POST", path, &admin, ask.clone()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    let d = made.json();
    assert_eq!(
        d["notes"].as_array().unwrap().len(),
        1,
        "the unusable logo is reported"
    );
    let days = (d["expires_at"]
        .as_str()
        .unwrap()
        .parse::<chrono::DateTime<chrono::Utc>>()
        .unwrap()
        - chrono::Utc::now())
    .num_hours();
    assert!(
        (719..=720).contains(&days),
        "30 days by default, got {days} hours"
    );
    let (id, url) = (
        d["id"].as_str().unwrap().to_string(),
        d["url"].as_str().unwrap().to_string(),
    );
    let link = url
        .strip_prefix("https://funnelswift.net")
        .unwrap()
        .to_string();
    let open = |p: String| {
        let app = &app;
        async move { app.send("GET", "funnelswift.net", &p, None, None).await }
    };
    let info = || async {
        app.api("GET", &format!("{path}/{id}"), &admin, json!({}))
            .await
            .json()
    };

    let seen = open(link.clone()).await;
    assert_eq!(seen.status, StatusCode::OK);
    for want in [
        "Demo prepared for Joe&#39;s Pools",
        "noindex,nofollow",
        "Leak detection",
        "in Hialeah",
        "tel:3055550188",
    ] {
        assert!(seen.text.contains(want), "missing {want}");
    }
    assert!(!seen.text.contains("What customers say") && !seen.text.contains("[Your"));
    assert!(seen.headers["x-robots-tag"]
        .to_str()
        .unwrap()
        .contains("noindex"));
    // Our own look is not the prospect's.
    open(format!("{link}?preview=1")).await;
    let i = info().await;
    assert_eq!(i["views"], json!(1));
    assert!(i["first_viewed_at"].is_string());

    // The same prospect again keeps the link.
    let again = app.api("POST", path, &admin, ask).await;
    assert_eq!(
        (again.status, again.json()["url"].clone()),
        (StatusCode::OK, json!(url))
    );

    // Expired: gone, and nothing about the business is left on the page.
    sqlx::query("UPDATE demo_sites SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(Uuid::parse_str(&id).unwrap())
        .execute(&app.svc)
        .await
        .unwrap();
    let gone = open(link.clone()).await;
    assert_eq!(gone.status, StatusCode::GONE);
    assert!(!gone.text.contains("Joe") && gone.text.contains("noindex"));
    assert_eq!(info().await["status"], json!("expired"));
    assert_eq!(
        app.api(
            "POST",
            &format!("{path}/{id}/extend"),
            &admin,
            json!({"days": 999})
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    app.api(
        "POST",
        &format!("{path}/{id}/extend"),
        &admin,
        json!({"days": 7}),
    )
    .await;
    assert_eq!(open(link.clone()).await.status, StatusCode::OK);

    // They signed up: a real page in THEIR workspace, taking leads.
    let (client, _) = app.workspace("owner").await;
    let live = app
        .api(
            "POST",
            &format!("{path}/{id}/make-live"),
            &admin,
            json!({"workspace_id": client}),
        )
        .await;
    assert_eq!(live.status, StatusCode::OK, "{}", live.text);
    let page = live.json()["page_url"]
        .as_str()
        .unwrap()
        .strip_prefix("https://funnelswift.net")
        .unwrap()
        .to_string();
    let real = open(page.clone()).await;
    assert_eq!(real.status, StatusCode::OK);
    assert!(
        !real.text.contains("Demo prepared for")
            && !real.text.contains("noindex")
            && real.text.contains("Leak detection")
    );
    let lead = app
        .send(
            "POST",
            "funnelswift.net",
            &format!("{page}/submit"),
            None,
            Some(json!({"email": "first@customer.example"})),
        )
        .await;
    assert_eq!(lead.status, StatusCode::CREATED);
    let owner: Uuid = sqlx::query_scalar("SELECT tenant_id FROM leads WHERE email = 'first@customer.example' ORDER BY created_at DESC LIMIT 1").fetch_one(&app.svc).await.unwrap();
    assert_eq!(owner, client);
    // Two address-less workspaces with one business name must never share a link.
    let (rival, _) = app.workspace("owner").await;
    let twin = app
        .api("POST", path, &admin, json!({"business": "Joe's Pools"}))
        .await
        .json();
    let twin = app
        .api(
            "POST",
            &format!("{path}/{}/make-live", twin["id"].as_str().unwrap()),
            &admin,
            json!({"workspace_id": rival}),
        )
        .await
        .json();
    assert!(!twin["page_url"].as_str().unwrap().ends_with(&page));
    let hop = open(link).await;
    assert_eq!(hop.status, StatusCode::SEE_OTHER);
    assert_eq!(
        app.api(
            "POST",
            &format!("{path}/{id}/make-live"),
            &admin,
            json!({"workspace_id": client})
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
}
