# view-switch: install notes per app

The **My Workspace / Admin** toggle at the top of the sidebar, as a drop-in add-on.
Same behaviour in every app:

* Admins see the toggle at the top of the menu. Everyone else never sees it.
* My Workspace shows only workspace links; Admin shows only admin links, in groups. No admin block
  at the bottom of the menu any more.
* Both views open on analytics (workspace dashboard, company dashboard). Always on, no switch.
* The server decides who may use Admin. A forged `admin` cookie from a non-admin is ignored, admin
  pages redirect them to the workspace home, admin API calls get 403.
* An admin who opens an admin link directly lands in the Admin view (deep links and bookmarks work).
* The choice is remembered in a cookie (`vs_mode`, HttpOnly, SameSite=Lax, Secure) and optionally per user.
* Admin view has a light amber tint and a one-line banner, so it's always clear which view you're in.
* When an admin has switched into a client account, the banner says "You're viewing X's workspace"
  with Switch back (fill `Viewer.viewing_as` from the app's existing switch-into-account feature).
* Keyboard: Alt+Shift+A flips the view. Phone: the menu is a drawer (`handle.open()`), toggle on top.
* Ships switched on. There is no feature switch for it.

What's in the folder

```
view-switch/
  Cargo.toml            features: axum07 | axum08 (pick one, match the app)
  src/lib.rs            re-exports
  src/mode.rs           Mode, cookie read/write, resolve() (non-admins can never get Admin)
  src/host.rs           ViewHost trait: the app tells us who is calling
  src/nav.rs            NavSet / Group / Item, validate(), for_viewer(), path_under()
  src/routes.rs         router(): GET /state, POST /mode, GET /nav, widget files; guard() middleware
  assets/view-switch.js the sidebar widget (vanilla JS, no build step)
  assets/view-switch.css its styles, themed with --vs-* variables
  nav-examples/funnelswift.json   FunnelSwift's new menu (19 links + Create card button, 7 groups) + 6 admin groups + Help links
  tests/api_tests.rs    15 HTTP tests; src has 5 unit tests
  examples/demo.rs      cargo run --example demo --features axum07, open :3077/app/dashboard
```

Tested here: `cargo test --features axum07` and `cargo test --features axum08` both pass
(20 tests each). The widget was driven against the running demo server in a headless DOM
(toggle, switch, banner, groups, help menu). Not seen in a real browser.

## Common steps (every Rust app)

1. Copy `view-switch/` into the repo, e.g. `crates/view-switch/`.
2. `Cargo.toml` of the app:
   ```toml
   view-switch = { path = "crates/view-switch", features = ["axum07"] }   # or axum08
   ```
   It uses the app's own axum (same major version), so nothing else changes in the lock file
   except serde/serde_json, which every app already has.
3. Implement `ViewHost` once, reading the app's existing session:
   ```rust
   #[derive(Clone)]
   struct Host { db: sqlx::PgPool, jwt: JwtKeys }
   impl view_switch::ViewHost for Host {
       async fn viewer(&self, h: &axum::http::HeaderMap) -> Option<view_switch::Viewer> {
           let claims = self.jwt.from_headers(h)?;          // the app's own JWT/cookie check
           Some(view_switch::Viewer {
               user_id: claims.sub.clone(),
               is_admin: claims.is_super_admin,              // platform staff only
               tenant_id: Some(claims.tenant_id.to_string()),
               viewing_as: claims.impersonating_name.clone(), // if the app has switch-into-account
           })
       }
       // optional: hide owner-only items, keep the choice per user in the DB
       fn item_visible(&self, v: &view_switch::Viewer, i: &view_switch::Item) -> bool {
           i.needs.as_deref() != Some("owner") || v.is_admin /* or the user's role */
       }
   }
   ```
4. Build the menu (JSON file or code) and wire it in `main.rs`:
   ```rust
   let nav = view_switch::NavSet::from_json(include_str!("../config/nav.json"))?;
   let vs = view_switch::ViewSwitch::new(host, view_switch::Config {
       brand: "FunnelSwift".into(),
       cookie: "fs_view".into(),                            // one name per app
       admin_prefixes: vec!["/admin".into(), "/api/admin".into()],
       ..Default::default()
   }, nav).map_err(|e| anyhow::anyhow!("menu: {e:?}"))?;   // bad menu = fails at start-up
   let app = app
       .merge(view_switch::router(vs.clone()))
       .layer(axum::middleware::from_fn_with_state(vs, view_switch::guard::<Host>));
   ```
   Put the `guard` layer outside (after) the app's routes so it sees every request. Keep the app's
   own admin checks: the guard is a second lock.
5. Front end (non-React): replace the sidebar markup with
   ```html
   <link rel="stylesheet" href="/api/view-switch/assets/view-switch.css">
   <aside id="sidebar"></aside>   <!-- and, at the top of the page body: --> <div id="vs-banner"></div>
   <script src="/api/view-switch/assets/view-switch.js"></script>
   <script>
     const menu = ViewSwitch.mount(document.getElementById('sidebar'), {
       banner: document.getElementById('vs-banner'),
       match: 'path',                 // 'hash' if the app routes with #/...
       onNavigate: (href) => { router.go(href); return true; },   // SPA: let its router handle links
       onUnview: () => myApp.stopViewingAs()   // the app's own switch-back
     });
     // phone menu button: menu.open();  unread counts: menu.setBadge('inbox_unread', 3)
   </script>
   ```
   React apps can skip the widget and read `GET /api/view-switch/nav`, or keep their own sidebar
   (see the Agent Hub patch).
6. Add a unit test in the app that runs `nav.validate(...)` so nobody adds an admin link to the
   workspace menu by mistake.
7. Proof for David: phone (390 px) and desktop screenshots of both views, plus a non-admin login
   showing no toggle and `/admin/...` sending them home.

## FunnelSwift (app.funnelswift.net)

* Stack from the Dec 29 export notes: axum 0.7, sqlx 0.7, Postgres, served SPA in `www-app/`,
  admin console in `www-admin/`. Use `features = ["axum07"]`. Toolchain pinned 1.97.1 is fine
  (crate needs 1.75+).
* FunnelSwift already has the toggle. Either keep it and copy the new menu, or switch to the crate so
  all apps behave the same (recommended). `nav-examples/funnelswift.json` is the new menu: the
  link paths there (`/app/...`, `/admin/...`) are placeholders, so replace them with the SPA's real
  routes (or `#/...` with `match: 'hash'`).
* The dashboard and Billing changes are in `../index.html` (the mockup): analytics home, plan +
  usage meters + plan request with its note + payments with failed attempts folded away + invoices
  on Billing & plan; header cut to page name, workspace switcher, search, theme, account; one support
  button; tabs replace Analytics/Insights (now Overview, Kinetic Cards, Funnels & forms, Insights),
  Lead Stages, Tag Groups/Tag Automation, Webhooks/MCP,
  Do Not Mail/Compliance as menu items.
* FunnelSwift is two products in one, so the menu keeps them apart (David, Dec 29):
  * **Kinetic Cards**: a Create card button at the top, then My Cards (the gallery of cards already made).
  * **Lead Capture**: Funnels, Lead Forms, Card Scanner, QR Codes (all ways to capture a lead).
  * **Leads**: Leads, Tags, Campaigns.
  Each is its own collapsible group. The dashboard has a Kinetic Cards tab and a Funnels & forms tab.
  A menu entry with `"style": "button"` draws as the filled Create card button.
* Create card opens a type picker first (David, Dec 29), then a layout from the template library,
  then the editor. **Use the card type names, link formats and the list of types customers see
  exactly as they already are in FunnelSwift's code.** The names in the mockup (Business Card,
  Bio Link, Hero Page, Thank You Page, Basic Card) are placeholders.
* Customer-facing wording to change: "Upgrades are not switched on for this installation yet" →
  "Plan changes are switched on by our team for now. Pick a plan and we'll set it up for you.
  Nothing is charged until then." Show the plan request's note itself instead of "see the note".
* Payments table: hide rows whose outcome is "could not start" behind one line
  ("26 checkout attempts didn't go through ... Nothing was charged"), 10 rows a page, dates as
  `Nov 20, 2026` on one line, "Plan purchase (name not recorded)" shown as "Plan not named".
* Admins being sent to the user panel after sign-in (the older redirect bug) is separate: the
  guard only switches the view when an admin opens an admin link, it doesn't fix the login redirect.
* I couldn't open the source export (only the newest 100 drop files are listed to me, so parts
  000 to 024 have no ids I can fetch), so file and line pointers are missing.

## CoreSwift (coreswiftcrm.com)

* axum 0.7, sqlx 0.8, reqwest 0.12, tower 0.4 → `features = ["axum07"]`. The crate has no runtime
  tower dependency, so tower 0.4 is fine.
* Move the ADMIN block from the bottom of the sidebar into the Admin view. Suggested groups:
  * **Overview**: Company dashboard (analytics home, Sister companies and Tenants tabs)
  * **Accounts**: Portfolio Companies, Users
  * **Operations**: Operator Actions, Tag Provisioning, Communication Admin
  * **Platform**: Platform, Features & Plans, Admin Settings
* The workspace side keeps the Dec 29 regroup (9 groups, pins, Docs ? and the Guide pill) as is.
  Only the ADMIN block moves. The cross-app invite cards for apps an account doesn't use stay.
* I haven't seen CoreSwift's web front end; if it's React, copy the Agent Hub patch's pattern,
  otherwise use the widget.

## Swift Agent Hub (agents.mcontrol.fyi)

* axum 0.8 (`{tid}` routes), React + Tailwind front end.
* `../agent-hub/agent-hub-sidebar-toggle.patch` changes `web/src/components/Sidebar.tsx` only:
  * super admins get My Workspace | Admin at the top of the menu;
  * the 14-item "Super admin" block at the bottom is gone; the same 14 links show in the Admin view in
    four groups (Overview, Plans and billing, Platform, Keys and system);
  * Admin view opens on `/admin/analytics`, My Workspace on `/{tid}/home` (analytics home);
  * the existing Responder / Agents toggle stays in My Workspace and hides in Admin;
  * any `/admin/...` link opens in the Admin view; amber tint on the active item and the toggle.
  Typechecks with `tsc --strict` against stubs. Made against the Dec 27 copy plus the custom-domain
  add-on, so the live file may need a hand merge.
* Optional: add the crate with `features = ["axum08"]` for the server-side guard. Agent Hub already
  checks super admin on its admin routes, so this is belt and braces.

## MissedCall Respondr

* Check `Cargo.toml` for the axum version and pick the feature. I haven't seen its source.
* Move its admin items into the Admin view, grouped, 7 links or fewer per group. Its agency portal
  stays a workspace screen.

## Engine (engine.mcontrol.fyi)

* Internal tool, so `is_admin` is true for David. The toggle still helps: workspace tools on one
  side, system screens (Resilience, keys, MCP, API, guides admin) on the other, as planned in the
  Dec 28 redesign. Check `Cargo.toml` for the axum version.
* Engine's sidebar is static HTML (`static/app.html`); use the widget and theme it with the green
  accent: `:root{--vs-accent:#0f4d36;--vs-accent-soft:#e3efe9;--vs-accent-text:#0f4d36}`.
