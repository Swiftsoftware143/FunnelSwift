# FunnelSwift Admin Guide

> Operator reference for the FunnelSwift console. Sections follow the sidebar, top to bottom, so you can read along while looking at the screen.

## My Account

Your own operator profile. No admin-only controls live here.

## MAIN

### Dashboard

The signed-in workspace's own dashboard. No admin-only configuration lives here.

### Team

Team seats and roles for the signed-in workspace. The seat allowance is the plan's `max_team_members` limit.

### Workspaces

A workspace's add / rename / default / delete / switch. Managed per account; no admin-only controls live here.

### Portfolio Companies

Cross-workspace company grouping. No admin-only configuration lives here.

### Plans

**Account & plan flow — there is no purchase flow.**

FunnelSwift has no checkout and no payment webhook receiver (see README's *Checkout & Payments*), so nothing in this app is triggered by a payment. What actually happens:

1. An account is created by signing up (`POST /api/v1/auth/signup`, or `POST /api/v1/auth/register`) or by an admin creating the tenant.
2. The system creates the tenant and seeds `tenant_settings` (e.g. the default lead stages).
3. The plan assigned is the **free tier of the product being signed up**, resolved from the `plans` table itself — `price = 0` plus the row's `side` (`main` for `/api/v1/auth/register`, `kinetic` for `/api/v1/auth/signup`, `both` accepted by either; `src/plan_resolver.rs`). No plan **slug** is hardcoded: a slug the install does not carry can no longer silently leave the new tenant with no subscription. A plan slug sent in the request is ignored, and each signup response reports what it assigned under `plan_assignment` (`assigned: false` when this install has no free plan at all).
4. Only an admin can change it: `POST /api/v1/admin/plans/assign` writes the active `tenant_plan_subscriptions` row (`set_active_plan`, `src/handlers/plan_handler.rs`), cancelling the previous one with `status = 'cancelled'` first.
5. **Creating an account sends exactly one mail — and it is the important one.** The `credentials` mail (generated first password + login link) is sent after the user row and the plan subscription exist, so the details in it are true by the time they arrive; a send failure is logged loudly and never aborts the signup. `welcome` and `purchase_confirmed` have no sender at all.

A workspace with no plan on record is **not** unlimited. Every limit and feature gate (`src/features.rs`) applies the install's own free tier to it — the same price-0 plan a new signup is seated on. An admin override, `POST /api/v1/admin/tenants/:id/feature-override`, still wins over the plan for one tenant.

### Do not mail

The workspace's suppression list (`GET/POST /api/v1/settings/suppressions`).

**Shared consent checks (shadow).** Every sender asks the fleet's shared consent service
(ConsentLayer, consent.mcontrol.fyi) twice per message — once before queueing (playbook
enrolment; the email funnel's entry) and again immediately before the provider call — via
`POST /v1/contact-checks` (source `src/consent_check.rs`). **One credential per workspace**
(kanban t_69fa658b, t_4859e894): each FunnelSwift tenant has its own consent tenant
(`external_ref` `funnelswift:<workspace uuid>`) and a `system_integration` credential for source
system `funnelswift`. The workspaces that existed when the map was written live in the environment
as `CONSENT_LAYER_TENANTS` (a JSON object keyed by workspace uuid → token / consent tenant id /
credential id) with `CONSENT_LAYER_URL`, never in code. **A workspace created since needs no manual
step:** a scheduled job (`/opt/swift/bin/fs-consent-tenant-provision.py`, every 5 minutes) creates
its consent tenant `funnelswift:<workspace uuid>`, stages the 8 channels in shadow, mints its
credential and writes the sealed token into the `consent_layer_tenants` table (migration 208) —
`credential_for(pool, tenant_id)` reads the env map first, that table second (token opened under
the workspace's own scope), then the System tenant fallback below. Checks, opt-out pushes and
completed-send reports for workspace X are recorded under X's consent tenant only. The old single
`CONSENT_LAYER_TOKEN` is retired. A workspace in neither map (the few minutes before its first
provisioning run) uses the System tenant's credential
(`funnelswift:00000000-0000-0000-0000-000000000001`) and logs a warning — never another customer's
credential; with no System entry either it fails closed. Every channel is in
**shadow** (approval "2027-01-01 shadow-only"): `allowed:true` sends,
`allowed:false` with `must_block:false` is logged and the message continues, `must_block:true`
(a suppression) STOPS the message even in shadow, and any error/timeout FAILS CLOSED (message
withheld, no retry). Answers are logged in `consent_check_log` (migration 207) and read on the
Do not mail screen, at `GET /api/v1/settings/consent-checks` and as the `list_consent_checks` MCP
tool. Private Email (the customer's own mailbox) is the customer's own mail and is not checked.

### Leads

Leads land from manual entry, card forms, web-to-lead, CSV import and CoreSwift sync. Lead stages are the workspace's own New → Contacted → Qualified → Converted → Lost. To work a tenant's leads as the operator, open that account and impersonate it (see **Accounts → Login As** below).

**Spam view and bot protection.** Public forms are guarded automatically — a hidden trap field, a submit timer (a form filled in under three seconds is ignored), five submissions an hour per connection, and Cloudflare Turnstile on funnelswift.net, app.funnelswift.net, kntcrd.com and swiftsoftware.net. A submission scored as spam is stored flagged and appears on the Leads screen under **Spam**; it never alerts the owner, never fires a webhook, never shows in Recent Activity and never syncs to CoreSwift. The Turnstile keys are the `TURNSTILE_SITE_KEY` / `TURNSTILE_SECRET_KEY` environment variables.

### Tags

The workspace's own tags. Regular tags are tenant-scoped; the shared, admin-owned ones are **System Tags** (see **SUPER ADMIN → System Tags**).

## LIBRARY

### Library

One section with two tabs — **Legal** and **Playbooks** (plus **Media**). The Legal tab is the account-level legal library below.

**Legal Library (account-level, fleet standard 2026-12-15)**

Each account (workspace/tenant) stores its legal text **once** and every surface inherits it at runtime — no copy-paste, no per-page duplication.

**Doc kinds** (editable in the console's **Library → Legal** tab): `campaign_rules`, `privacy_policy`, `terms_of_service`, `affiliate_disclosure`, `gdpr_notice`, `cookie_consent`. (`reward_terms` is IncentiveSwift-only.) Each document has a `title`, a `body`, and an optional `ack_line` (the acknowledgement/consent sentence). `doc_key` is a free text key, so a new kind needs no migration.

**Data model** — `legal_documents` (migration 189), keyed by `(tenant_id, doc_key)` for the account default (`user_id IS NULL`) and `(tenant_id, doc_key, user_id)` for a user's two-level override. Surface-level overrides are a nullable `legal_overrides jsonb` (`{doc_key: body}`) on `kinetic_cards`, `funnels` and `email_templates`; `NULL` means "inherit".

**Resolution order** (one resolver, `src/handlers/legal_library.rs::resolve`): `item override → user override → account default → pre-populated sample → empty`. Every consumer (card page, lead snippet, email footer, shared page, API, MCP) calls it at runtime, so editing the account default updates every surface that has not overridden it — no redeploy.

**Two-level rule** (David 2026-12-15): the account owner/company-admin sets the default; any user can set their own override (scope `user`) which wins for the surfaces they own and falls back to the default when unset.

**Presentation** — a public surface (kinetic card, funnel, micro page) opens the text in a pop-up modal at the point of use; the console shows a plain link to **one shared page per doc kind** (`GET /legal/:slug?tenant=<slug-or-uuid>`, slugs: `campaign-rules`, `privacy`, `terms`, `affiliate-disclosure`, `gdpr`, `cookies`). There is no page per card/campaign/funnel. The **cookie banner is per-card** (kanban t_8ed82814): a creator turns it on in the card editor (`cookie_banner_enabled`) and may supply a privacy-policy link (`cookie_banner_privacy_url`); the banner's wording still resolves from the account's `cookie_consent` doc and its link falls back to the shared privacy page when blank. The email footer (`email_legal_footer`) resolves at send time.

**Doors** — HTTP `GET /api/v1/legal-library` (list, with source per doc) and `PUT /api/v1/legal-library` (`{doc_key, body, ack_line, scope}`; `scope=account` is owner/admin-only, `scope=user` writes the caller's override). MCP `list_legal_documents` / `get_legal_document` / `set_legal_document`. Public `GET /legal/:slug?tenant=…`.

## AFFILIATE

### Affiliates

FunnelSwift is the affiliate hub. Affiliate products represent the SwiftSoftware products (FunnelSwift, CoreSwift, WorkflowSwift, IncentiveSwift, ADASwift, MissedCallRespondr, MultiDirectory). A product may carry a **system tag** link (`affiliate_products.system_tag_id`), and attribution is tracked on the **user account** a lead flows through — not on a cookie.

**The model**

1. **Affiliate products are the SwiftSoftware products** — they sync in from each app's plan sync (below), and a product may carry a `system_tag_id` link to a System Tag.
2. When a lead is tagged with that System Tag, `tag_logic::attribute_affiliate_on_tags` (`src/tag_logic.rs:336`, fired from `src/handlers/lead_handler.rs:647`) matches it against `affiliate_products.system_tag_id WHERE is_active = true` and records the pending $0 commission. **Assigning a System Tag does not create an account, contact or client in the other app** — see [System Tags](#system-tags). The link is set from the product form's **System Tag** picker, fed by `GET /api/v1/admin/system-tags`; un-set with `clear_system_tag: true`. The anchor fires from **any** workspace the tagged lead belongs to — tag ids resolve as `WHERE tenant_id = $1 OR is_system = true`, so a shared System Tag is not the tag creator's private privilege.
3. When a lead — created under a user account — is tagged, a pending $0 commission is recorded (the free-plan attribution anchor).
4. When that lead later **upgrades to a paid plan** in the product, the other app fires an upgrade event back to FunnelSwift, and the referring affiliate is credited. **No expiry — every upgrade, forever.**

**Data model**

| Table / Column | Purpose |
|---|---|
| `affiliate_products.system_tag_id` | Optional link to the System Tag whose assignment attributes this product |
| `leads.created_by` | The user account a lead flowed through (the affiliate anchor) |
| `affiliates.user_id` | First-class link: which user account an affiliate is |
| `affiliate_commissions.product_id` | Which product a commission is for |
| `affiliate_commissions.metadata` | Upgrade-event traceability + idempotency key (`event_id`) |

Attribution resolution: `leads.created_by` → `affiliates.user_id`. Admin / non-affiliate users resolve to no affiliate.

### Affiliate Leads

The programme's leads (`GET /api/v1/admin/affiliate-leads`). Admin-only, because the route is.

### Affiliate Products

**Admin endpoints**

| Method | Path | Description |
|---|---|---|
| POST | `/api/v1/affiliate-products` | Create a product (admin), accepts `system_tag_id` |
| PUT | `/api/v1/affiliate-products/:id` | Update a product (admin), incl. `system_tag_id` (`clear_system_tag: true` removes it) |
| DELETE | `/api/v1/affiliate-products/:id` | Delete a product (admin) |
| GET | `/api/v1/admin/system-tags` | List System Tags as `{id, name, color}` — answers 200 live; its caller is the product form's System Tag picker |

**The catalogue is FunnelSwift-owned (no plan auto-sync)**

`affiliate_products` is owned here. Nothing pushes plans into it: the endpoint that used to accept them, `POST /api/v1/internal/sync-affiliate-plan`, was RETIRED and deleted (kanban t_141162e7) with its three senders (ADASwift, IncentiveSwift, WorkflowSwift). It could never have worked — it required the plan to exist in this service's own `plans` table (ONE WRITER), and a sibling's `plan_id` is a uuid from another database: a perfectly-keyed sibling call answers `400 plan <uuid> not found` and writes nothing. Migration 070 allows an affiliate product for a **free plan only**, so the only legitimate content is one free row per app.

The live catalogue is 7 rows — one `… Free` / `$0` product per app, each carrying its `system_tag_id`: the two FunnelSwift free plans (`funnelswift`, linked by `plan_id`) plus `coreswift`, `adaswift`, `workflowswift`, `incentiveswift` and `missedcallrespondr`. Manage them on the **Affiliate Products** screen in this console.

The cross-app call the sibling apps DO make is the commission trigger — `POST /api/v1/internal/affiliate/upgrade-event` (`x-internal-key` header) when a referred customer moves onto a paid plan; it resolves the product by `source_app` and credits the affiliate. Product categories are seeded in migration `026_affiliate_product_auto_sync.sql`.

### Affiliate Payouts

**Cross-app upgrade event**

`POST /api/v1/internal/affiliate/upgrade-event` (protected by `x-internal-key`).

Every other Swift app calls this when a user upgrades to a paid plan:

```json
{
  "source_app": "workflowswift",
  "email": "lead@example.com",
  "plan_name": "Pro",
  "plan_price": 79.0,
  "event_id": "unique-per-upgrade"
}
```

FunnelSwift resolves the lead by email → `leads.created_by` → affiliate, and records `commission = plan_price × affiliate_rate / 100`. `event_id` makes it idempotent (replays return `already-credited`).

### Commission Groups

Commission tiers/groups for products. Managed from this screen.

### Rate Bands

**Per-plan payout.** Each plan carries a `commission_rate` — the payout % an affiliate earns. Admin-adjustable per plan:

| Plan | Default Payout % |
|---|---|
| Capture Free / Kinetic Free | 20% |
| Capture Starter / Kinetic Pro | 30% |
| Suite | 40% |
| Agency / Scale | 50% |

Set a plan's rate via `PUT /api/v1/plans/:id` with `{"commission_rate": 50}`. An affiliate's effective rate is stamped from their plan at signup; upgrade the affiliate's plan and their rate follows.

### Affiliate Reports

The operator's four money reports — by affiliate / organic / product / business — reconciled to the ledger. Admin-only: an affiliate's performance never leaks.

## TOOLS

### Email Templates

Transactional emails use database-stored templates in the `email_templates` table. Templates support `{{variable}}` placeholders in `subject`, `body` and `html_body`; the HTML part is sent when `html_body` is non-empty, otherwise the plain-text `body` is used.

**Template types.** `template_type` is a free-form string (the API validates nothing); `GET /api/v1/admin/email-templates/types` advertises four types. Two are the mails this app actually sends, and every one has a row you can edit in the panel's **Email Templates** editor:

| Type | When Sent | Merge Fields (what the sender binds) |
|---|---|---|
| `credentials` | **The new-account mail** — sent at signup and when an admin creates a user. It carries the generated first password | `{{name}}`, `{{email}}`, `{{password}}`, `{{login_url}}` |
| `password_reset` | User requests a password reset — carries the reset code | `{{name}}`, `{{token}}` |
| `welcome` | **Stored only — no sender in this app reaches it** | `{{name}}`, `{{email}}` |
| `purchase_confirmed` | **Stored only — there is no purchase flow** | `{{name}}`, `{{plan_name}}` |

Every type also binds `{{app_name}}` (`FunnelSwift`), `{{app_url}}` (`https://app.funnelswift.net`) and `{{login_url}}` (`https://app.funnelswift.net/login`) — the same names `GET /api/v1/admin/email-templates/types` advertises. Every type also binds `{{brand_name}}` and `{{logo_url}}` (kanban t_c06a32eb): the *recipient account's* email branding, resolved on every send by `crate::email::render_template` and overwritten with the account's own values when the account has set any. An account with no branding renders the app name and an empty logo URL, so neither token ever reaches a recipient literally. See **Email Branding** below.

**Only the double-brace form is a placeholder.** `{{name}}` is substituted; `{name}` is not — it reaches the recipient verbatim. The renderer logs a warning naming every placeholder left unsubstituted, so a half-rendered email appears in the app log instead of going out silently.

**API endpoints**

| Method | Path | Description |
|---|---|---|
| GET | `/api/v1/admin/email-templates` | List all templates |
| POST | `/api/v1/admin/email-templates` | Create template (`template_type`, `name`, `subject` are required) |
| GET | `/api/v1/admin/email-templates/:id` | Get single template |
| PUT | `/api/v1/admin/email-templates/:id` | Update template |
| DELETE | `/api/v1/admin/email-templates/:id` | Delete template |
| GET | `/api/v1/admin/email-templates/types` | Template types **and** their merge fields |

There is no `merge-fields` route: `/api/email-templates/merge-fields` answers 404 and `/api/v1/admin/email-templates/merge-fields` is rejected 400 (it matches `/:id` and is not a UUID).

**Template fields** — `name` (display label); `template_type` (free-form; the panel offers the four types above); `subject` (with `{{variable}}` insertion); `body` (plain-text); `html_body` (HTML body; sent when non-empty, otherwise `body` — there is no `is_html` column); `is_default` (fallback for this type; an account-specific row wins over the default; the panel writes it through a toggle, and setting `is_default = true` demotes the type's previous default in the same transaction via the partial unique index `idx_email_templates_unique`); `aid` (account the template belongs to; nullable — a default row carries none).

**Merge fields available.** Every type binds the shared `{{app_name}}`, `{{app_url}}`, `{{login_url}}` plus the fields in the table above. `credentials` also binds `{{password}}` — the generated first password — because that mail is the customer's only way in: signup collects a name and an email and nothing else. A body may only use the fields its own type binds; any other brace token reaches the recipient literally.

**Fallback content (not database seeds).** Migrations `074` and `097` seed one default row per type, so the copy lives in the database and an admin edits it in the panel. A missing row does **not** drop the mail: `get_inline()` in `src/email.rs` renders a hardcoded fallback for `credentials`, `welcome`, `purchase_confirmed` and `password_reset`. Deleting a row therefore degrades the copy rather than stopping the send.

### Campaigns

The workspace's own campaigns screen (create / edit / archive a campaign: name, type, status and
**Lead tag**).

**Lead tag.** A campaign can carry one or more tags, stamped on every lead it captures. The
campaign editor's **Lead tag** picker lists the workspace's tags and ticks the campaign's current
ones; saving writes the picked ids (`tag_ids`), and ticking none clears the binding. The same field
is writable by id (`tag_ids`) or by name (`tag_names`, create-if-missing) through
`POST/PUT /api/v1/campaigns`, and through the MCP door's `create_campaign` / `update_campaign`
tools — the fleet's zaarhub-ceo lane attaches a city's "Sponsor" tag to its draft campaign through
the MCP door rather than typing "Lead tag: …" into the description.

### Card Analytics

Card performance analytics for the signed-in workspace (`GET /api/v1/analytics/overview`). No admin-only configuration lives here.

### Locations

Views-by-country report, rendered from `GET /analytics/overview` — sits beside Card Analytics.

### Webhooks

The workspace's outbound webhooks (`GET/POST /api/v1/webhooks`, plus deliveries and test).

### Integrations

**MultiDirectory integration (CTA slots).** FunnelSwift's SMS/email funnels can appear as **CTA buttons** on MultiDirectory business listing pages.

**Configuration (Business → Integrations tab in MultiDirectory):**
- Toggle "SMS Funnel" integration on
- Select a CTA: "Text Us", "Get Started", "Send a Message"
- Assign a FunnelSwift funnel to trigger when the CTA is clicked
- The button renders on the business listing; clicking opens FunnelSwift's modal for SMS/funnel capture
- **Controlled vocabulary only** — business owners pick from pre-approved CTAs

The CoreSwift CRM connection lives on this screen too.

### Provider Keys

Third-party credentials (per provider), stored per workspace. Follows the fleet Integration Center standard.

### API Keys

The workspace's own API key — the credential for **this** workspace's own API and MCP server (`GET|POST /api/v1/api-keys` and reveal / regenerate / delete). A workspace auto-mints one at signup. Distinct from **Provider Keys** (third-party credentials).

### Email Branding

Each ACCOUNT can put its own logo and display name at the top of the transactional mail it receives, so a business's users get that business's mail. David 2026-10-08 (kanban t_c06a32eb): *"even though these are transactional emails he wants the branding uniform, with somewhere to put a logo"* — per tenant, not per app.

| Piece | Where |
|---|---|
| `brand_name`, `brand_color`, `logo_url` | the account's own `tenant_settings` row, key `email_branding` — one jsonb document, read and written by `GET`/`PUT /api/v1/settings` |
| the logo's BYTES | `tenant_logos`, one row per tenant (migration 099). `crate::image_store` is the ONE accept/store/serve path, shared with the profile picture |
| the upload cap | `image_store::MAX_IMAGE_BYTES` = **2,031,616 bytes** (2 MB minus a 64 KB multipart-framing reserve). The binding ceiling is the platform's 2 MB REQUEST body (axum's default, applied by `body_deadline::body_read_deadline_middleware`) — image + framing must fit in 2 MB and a bigger body is refused `413` |
| `POST /api/v1/settings/branding/logo` | authenticated multipart upload against the caller's OWN tenant; the ONLY writer of `logo_url`, version-stamped (`?v=<epoch>`) so a browser/CDN cache key moves with the bytes |
| `DELETE /api/v1/settings/branding/logo` | removes the bytes and clears only `logo_url`, keeping name/colour |
| `GET /api/v1/branding/logo/:tenant_id` | PUBLIC by design — a mail client renders `<img src>` with no credential. Returns the image keyed by an unguessable uuid; 404 when there is none |
| `PUT /api/v1/settings` (`key = email_branding`) | writes `brand_name` / `brand_color`, validated there (name ≤ 60 chars and no control characters; colour `#rgb`/`#rrggbb`/`#rrggbbaa`). An OMITTED `logo_url` inherits the stored value |
| the renderer | `src/branding.rs` + `crate::email::render_template`: the header block is prepended to the HTML part (and the brand name to the text part) for every type |

Authorization is that of every other tenant setting (any authenticated member of that account). An account with no branding sends **byte-identical** mail to what it sent before the feature existed. The admin panel's *Send test email* button is a diagnostic that renders no template and is deliberately not branded.

### Lead Capture

Web-to-lead: embed a JavaScript snippet on an external website. When a visitor fills out a form, the data is automatically captured and stored as a lead in the workspace. The screen is **Lead Capture** (`GET|POST /api/v1/web-to-lead/configs`, `PUT|DELETE /:id`, and `GET /:id/embed`).

**Database schema** — two tables:

- **`web_to_lead_configs`** — per-tenant configs: name, active status, tag assignment, field mapping, allowed domains, rate limit
- **`web_to_lead_logs`** — audit trail: IP, origin domain, field count, lead ID, status (received/imported/duplicate/rejected)

**Multi-tag support** — configs support assigning **multiple tags** per widget. When a lead is captured, all configured tags are applied automatically. In the UI, hold Ctrl/Cmd to select multiple tags.

**API endpoints** (all under `/api/v1/`)

| Method | Path | Auth | Description |
|---|---|---|---|
| POST | `/web-to-lead` | Public form key (per-config `public_key`) | Receive lead from external form |
| GET | `/web-to-lead/configs` | JWT | List tenant configs |
| POST | `/web-to-lead/configs` | JWT | Create new config |
| PUT | `/web-to-lead/configs/:id` | JWT | Update config |
| DELETE | `/web-to-lead/configs/:id` | JWT | Delete config |
| GET | `/web-to-lead/configs/:id/embed` | JWT | Get embed code |

**JS snippet** — served at `https://funnelswift.net/funnelswift-capture.js`. It reads `window.FunnelSwiftConfig.apiKey` and `.configId`, auto-attaches to all `<form>` elements on submit, smart-maps field names/labels to lead fields, posts JSON to `/api/v1/web-to-lead`, and is rate-limited by tenant (100/hr default).

**Security** — the public credential is the per-config `public_key` on `web_to_lead_configs` — an identifier, not a secret, resolved by `handle_web_to_lead`. Rate limiting is at tenant level and duplicate email detection runs on the inserted lead. The `api_keys` TABLE no longer exists (kanban t_726416be, `migrations/090_retire_api_key_plan_residue.sql`): it was the store behind the retired api-key credential surface — keys were minted but verified nowhere. Do NOT document an api-key auth path: there is none, and `POST /api/v1/api-keys` answers 404. A real API surface would be a fresh build (mint format with a lookup selector + an auth middleware).

**Admin UI** — the Lead Capture section: list configs with status/source/rate limit, create/edit/delete configs (modal pop-outs), and get the embed code.

## SUPER ADMIN

### Super Admin

The platform-operator screen. Admin-only.

### System Tags

> **Who this is for:** Super Admins who manage the tags every workspace shares.
> These are the same System Tags that affiliate products reference via `system_tag_id` (see [Affiliates](#affiliates) above).

**What are System Tags?** A System Tag is a tag an **admin** creates once (`tags.is_system = true`). Every workspace sees it in its own tag list — `GET /api/v1/tags` answers `WHERE tenant_id = $1 OR is_system = true` (`src/handlers/tag_handler.rs:22`) — and only an admin can create, change or delete it.

**Where to find System Tags:** log in as a Super Admin → **SUPER ADMIN → System Tags**. You'll see a table of all existing System Tags, with **+ Add System Tag**, per-row **Edit** / **Del**, and a bulk delete.

**What an admin can do.** Writes are **admin-only in the handler**, not merely hidden in the UI:

| Action | Route | Non-admin answer |
|---|---|---|
| Create a System Tag | `POST /api/v1/tags` with `is_system: true` (`src/handlers/tag_handler.rs:65`) | `403 Only admins can create system tags` |
| Rename / recolor | `PUT /api/v1/tags/:id` (`src/handlers/tag_handler.rs:111`) | `403` |
| Delete it for every workspace | `DELETE /api/v1/tags/:id` (`src/handlers/tag_handler.rs:171`) | `403 Only admins can delete system tags` |

The form itself has three fields — **Name**, **Tag Group**, **Color**. There is no target app, no webhook URL and no on/off switch on a System Tag.

**What System Tags do NOT do:**

- They do **not** create a free account, contact or client in another Swift app. There is no per-tag target, no provisioning webhook and no cross-app caller: the `tags` table carries no target/webhook/payload column (its nine columns are `id`, `tenant_id`, `name`, `color`, `group_id`, `is_system`, `metadata`, `created_at`, `updated_at`), and `to_regclass('public.system_tags')` is NULL.
- They do **not** hand a lead a free tier of anything. The free/starter/pro/enterprise tiers of ADASwift, CoreSwift, WorkflowSwift, IncentiveSwift and MissedCallRespondr live in those apps' own plans.
- They are **not** a separate object type: the System Tags screen is the same `tags` table filtered on `is_system = true` — that is all 31 live tags today (22 shared tags, 7 per-app Free tags and `Sold`/`Qualified`, restored by migration 060 after the System tenant they were seeded under was deleted).

**Assigning a System Tag.** Applying one to a lead writes the tag name into `leads.tags` like any other tag. Its one extra effect is **affiliate attribution**: FunnelSwift matches the freshly-applied tag ids against `affiliate_products.system_tag_id WHERE is_active = true` (`tag_logic::attribute_affiliate_on_tags`, `src/tag_logic.rs:336`) and records a **pending $0 commission** for the affiliate the lead flowed through (`leads.created_by` → `affiliates.user_id`). Nothing is written to another app.

Two conditions have to hold on the tagging path: the tag id must resolve for the workspace doing the tagging (`WHERE tenant_id = $1 OR is_system = true`), and the product must still be active. A **shared** System Tag resolves for every workspace, not only the one that created it.

The pending commission is filled in later, when the product itself fires the upgrade event back (see [Affiliate Payouts](#affiliate-payouts)).

**FAQ**

**Q: Can a workspace create, rename or delete a System Tag?** No — all three are refused with `403` for a non-admin. A workspace sees System Tags in its tag list and can apply them to its own leads.

**Q: Does assigning a System Tag create anything in another app?** No. Nothing is provisioned and no webhook fires — the only write is the tag name on the lead, plus the pending commission described above.

**Q: How many System Tags are there?** All 31 tags live today are System Tags (22 shared + 7 per-app Free + `Sold`/`Qualified`). Nothing seeds new ones at runtime; an admin creates them.

**Q: A product's tag link is stale — how do I stop it attributing?** Deactivate the product or clear its `system_tag_id`: both attribution readers resolve a product `WHERE is_active = true` only, so a retired product stops producing commissions.

### Tag Groups

System tag groups (admin-created) — the groups that organise the tags. Managed from this screen, beside System Tags.

### Mobile App Interest

The reader for the emails the public `/download-app` "Notify me" form captures (`GET /api/v1/admin/mobile-interest`). The rows belong to no tenant.

### Site Settings

**SEO settings.** All fields stored in the `site_settings` table with an `seo_` prefix. Public cards and funnels auto-inject these tags via SSR.

**Configurable fields**

| Field | Key | Injected As |
|---|---|---|
| Site Name | `seo_site_name` | `<meta property="og:site_name">` |
| Meta Description | `seo_description` | `<meta name="description">` + OG version |
| Keywords | `seo_keywords` | `<meta name="keywords">` |
| OG Image | `seo_og_image` | `<meta property="og:image">` + Twitter image |
| Twitter Handle | `seo_twitter_handle` | `<meta name="twitter:site">` + creator |
| Google Analytics | `seo_google_analytics` | Full gtag.js script block |
| Facebook Pixel | `seo_facebook_pixel` | Full fbq() init + noscript fallback |
| Site Verification | `seo_site_verification` | `<meta name="google-site-verification">` |
| Schema Type | `seo_schema_type` | `<script type="application/ld+json">` |

**Public endpoints**

| URL | Description | Cache |
|---|---|---|
| `/api/v1/seo/sitemap.xml` | Dynamic sitemap with all public cards + funnels | 1 hour |
| `/robots.txt` | Configurable crawl rules (via `seo_robots` setting) | 24 hours |
| `/api/v1/seo/inject` | Returns current meta + script tags as JSON | — |

**API endpoints**

| Method | Path | Auth | Description |
|---|---|---|---|
| GET | `/api/v1/seo/settings` | JWT (admin) | Get all SEO settings |
| PUT | `/api/v1/seo/settings` | JWT (admin) | Update SEO settings |
| GET | `/api/v1/seo/sitemap.xml` | Public | Dynamic XML sitemap |
| GET | `/api/v1/seo/inject` | Public | JSON of meta/script tags |
| GET | `/robots.txt` | Public | Dynamic crawl rules |

**CSP header** — Content-Security-Policy injected via `middleware/security.rs`. Allows `script-src` self + Tailwind CDN + Google Tag Manager + Facebook; `img-src` self + data: URIs + all HTTPS; `frame-src` self + YouTube + Vimeo + Facebook.

**Security headers (via Nginx + Rust middleware)**

| Header | Value |
|---|---|
| Strict-Transport-Security | max-age=63072000; includeSubDomains; preload |
| X-Frame-Options | DENY (allow on card pages) |
| X-Content-Type-Options | nosniff |
| Referrer-Policy | strict-origin-when-cross-origin |
| Permissions-Policy | camera=(), microphone=(), geolocation=(), interest-cohort=() |
| Content-Security-Policy | (see above) |

### Tag Rules

Automatic tagging rules (`GET/POST /api/v1/tag-rules`, `PUT/DELETE /:id`) — apply tags to leads by rule.

### Checkout Sessions

Checkout session records. FunnelSwift integrates no payment provider and registers no payment webhook receiver, so no checkout can complete today: `POST /api/v1/checkout/create` answers `503 payment_provider_not_configured` while the account has no provider configured, `501 checkout_not_implemented` once one is.

### Plan Requests

The queue of workspaces that asked to move onto a paid plan (`GET /api/v1/admin/plan-requests`, `PUT /:id`). A customer's Upgrade screen writes a `plan_requests` row when no payment provider is configured. The count rides in the sidebar label.

### Invoices

The invoice book (`GET|POST /api/v1/admin/invoices`). With card payments off, a raised invoice is the record of what a customer owes.

### Support Requests

The operator's queue for `GET /api/v1/admin/support-requests` (the tenant console files via `POST /api/v1/public/support-request`). The count rides in the sidebar label.

### Feedback

Submit Feedback queue — the platform-only reader of `GET /api/v1/feedback`. Admin-only.

### Accounts

**Workspace status (`Active` / `Inactive`).** Accounts → Edit → Status writes `tenants.status` (migration 053: `NOT NULL DEFAULT 'active'`, `CHECK (status IN ('active','inactive'))`; any other value is rejected as a 400 by the API). New workspaces start `active`.

**What `Inactive` actually does** — decided and enforced server-side (kanban `t_af890bbf`):

| Surface | An `inactive` workspace |
|---|---|
| Login (`POST /api/v1/auth/login`) | **403** `This workspace is inactive. Contact support to restore access.` — checked only *after* the password is verified, so a wrong password is still the usual 401 |
| Every authenticated `/api/v1` call (including a token minted before retirement) | **403**, same message. A JWT lives 30 days, so the flag is re-checked on every request: retiring a workspace also ends its live sessions |
| `POST /api/v1/auth/forgot-password` | 200 with the usual generic line, but **no reset mail is sent** |
| `POST /api/v1/auth/reset-password` | **403** — no new credential is written into a retired workspace |
| Admin → Accounts → 👤 **Login As** (impersonate) | **403** — the session it would mint is refused by the gate above |
| Public cards `/k/ /b/ /c/ /m/`, `/card/:id/track`, public card analytics, public lead capture | **unchanged — still served.** Cards are physical artifacts whose QR codes are already in customers' hands. Retiring a workspace stops the workspace being *used*; it must not silently break a live campaign. Take a card down with its own Delete control |
| A token for a workspace whose row no longer exists | **403** `Workspace no longer exists` — fail closed |
| `role = admin` (platform operator) | **exempt**, so a workspace retired by mistake can always be switched back. Tenant staff (`user`, `company_admin`) are **not** exempt |

**Switching a workspace back on** — edit the tenant → Status → **Active** → Save. There is no grace period, no warning mail and no scheduled reactivation: the 403 above is the customer's first signal. Treat the dropdown as a lockout switch, not a label.

**Admin impersonation.** Admins can impersonate any tenant to view and manage that tenant's data as if logged into their account. An `inactive` workspace cannot be impersonated (403 — see above).

*How to impersonate a tenant:*
1. Log into FunnelSwift as a **Super Admin**
2. Go to **SUPER ADMIN → Accounts**
3. Find the tenant and click the **👤 Login As** button on their row
4. The page reloads with the impersonated tenant's view

*During impersonation:* a **red banner** appears at the top (`⚠️ Impersonating: [Company Name] | [Stop]`). You can view and manage the tenant's data — Kinetic Cards, Leads, Tags, Integrations and every other tenant-scoped resource. The admin sidebar links are hidden — you see what the tenant sees. **Impersonation expires after 1 hour** (the JWT has a 1-hour TTL).

*Stopping impersonation:* click **Stop** in the red banner. This restores your original admin token from `localStorage`, removes the banner, and reloads the page.

*API endpoints*

| Method | Path | Auth | Description |
|---|---|---|---|
| POST | `/api/v1/admin/impersonate` | Admin JWT | Generate an impersonation token. Body: `{"account_id": "..."}` |
| POST | `/api/v1/admin/stop-impersonation` | Any JWT | Confirms the client should stop impersonating |

*Technical details:* the impersonation JWT includes an `impersonating` claim set to the admin's `user_id`; the `tenant_id` is set to the target tenant's ID and `sub` to the target tenant's first active user, so all tenant-scoped queries filter to the impersonated tenant automatically.

### System Settings

**Per-tenant email (Mailgun) resolution.** Transactional email delivery can be **resolved per tenant**, so a tenant can send from its own configured email/Mailgun/SMTP identity instead of the platform default. Everything comes from the **database** — `src/email_provider.rs` reads no environment variables (`EMAIL_API_URL` / `EMAIL_API_KEY` / `EMAIL_FROM` are ignored).

**How resolution works:**
1. `email_provider::resolve` reads `tenant_settings` for the sending tenant, in this order: `email_config` (explicit `provider`: `smtp` | `mailgun` | `sendgrid` | `sendiio`), then the legacy rows `mailgun_config`, then `smtp_config`. The first row that is actually configured (`is_configured()`) wins.
2. With no usable tenant row it falls back to the global **`admin_settings` key `email`** row — the system-mail identity this panel edits.
3. With neither, the send is **skipped with a logged warning** and the caller gets `Email provider not configured. Set it in Admin > Settings > Email Provider.` There is no env-var fallback and no server-wide default.

**Admin bypass** — for system/platform emails with no tenant context, `send_template_email` passes `tenant_id = None` and goes straight to the global `admin_settings.email` row.

**Admin UI** — the panel (**System Settings → Email Provider**, and the **Email Templates** editor) writes those rows through `GET/POST /api/v1/admin/email-config` (+ `/test`) and `GET/POST /api/v1/admin/email-templates`.

**API notes:**
- No new public endpoint is required — resolution happens inside the transactional send path.
- Live state: the global `admin_settings.email` row is configured (provider `mailgun`); **0 tenants** have their own `email_config` / `mailgun_config` / `smtp_config` row, so every tenant currently resolves to the global identity.
- Templates still prioritize account-specific templates, then defaults, then inline fallback, before dispatch.

### Plans & Features

**Plan features editor.** Access at **SUPER ADMIN → Plans & Features** (must be logged in as an admin).

**How plans work:**
- Each plan has a JSONB `features` column in the database.
- Signing up routes to a plan based on the `plan` field sent from the signup form:
  - **funnelswift.net signup** → no plan field → defaults to the free plan
  - **funnelswift.net/kinetic signup** → sends `kinetic_free` → maps to `kinetic_free` plan
- The plan editor lets you toggle features on/off without writing code.

**Feature definitions**

| UI Label | JSON Key | Type | Description |
|---|---|---|---|
| Max Kinetic Cards | `max_kinetic_cards` | number | Max bio-link cards per account |
| Custom Colors | `kinetic_custom_colors` | checkbox | Allow custom primary/accent colors |
| Video Embeds | `kinetic_video` | checkbox | Allow video embeds on cards |
| Source Tracking | `kinetic_source_tracking` | checkbox | Track click sources via UTM params |
| Micro Page Layout | `kinetic_minipage` | checkbox | Enable the Micro Page (extended layout) |
| Show Tenant Name in Footer | `kinetic_branding` | checkbox | Show tenant name above CTA (free plan locked off) |
| Micro Pages | `kinetic_minifunnel` | checkbox | Allow Micro Page offer/hero styles |
| Custom Domain | `kinetic_custom_domain` | checkbox | Attach a custom domain to kinetic cards |
| Analytics / Insights | `kinetic_analytics` | checkbox | Show card analytics dashboard |
| CTA Buttons | `kinetic_cta_buttons_max` | number | Max CTA buttons per card (0=disabled, -1=unlimited) |
| Social Links | `kinetic_social_links_max` | number | Max social link buttons (0=disabled, -1=unlimited) |
| Theme Templates | `kinetic_theme_templates` | number | Number of theme presets (1=default only, -1=all) |
| Footer CTA Text | `kinetic_cta_text` | text | Custom footer CTA (use `{type}` as placeholder) |

**Permission model**

| Feature | Admin | Paid User | Free User |
|---|---|---|---|
| Edit CTA text | ✅ Plan editor | ❌ | ❌ |
| Toggle tenant name in footer | ✅ Per plan | ✅ (if plan allows) | ❌ |
| Change card colors/styling | ✅ | ✅ | ✅ |

**Defaults (free plan)**

```json
{
  "max_kinetic_cards": 1,
  "kinetic_custom_colors": false,
  "kinetic_video": false,
  "kinetic_source_tracking": false,
  "kinetic_minipage": true,
  "kinetic_branding": false,
  "kinetic_minifunnel": false,
  "kinetic_custom_domain": false,
  "kinetic_analytics": false,
  "kinetic_cta_buttons_max": 0,
  "kinetic_social_links_max": 0,
  "kinetic_theme_templates": 1,
  "kinetic_cta_text": "Claim Your {type}"
}
```

**Custom code (header / footer / body)** — a paid, plan-gated feature that lets a workspace drop its own code into each Kinetic card (the driving use case is a third-party widget embed — a chatbot or an ADA widget, both `<script>` tags).

- **Storage** — three nullable columns on `kinetic_cards`: `header_code`, `footer_code`, `body_code` (migration 190). Scripts are ALLOWED, so the code is stored VERBATIM (only the NUL strip every free-text field gets); it is never sanitised. The security boundary is the RENDER, not the store.
- **Two server-side gates** — the code renders only when BOTH hold: (1) the plan grants the `custom_code` feature flag (a boolean in `plans.features`, jsonb-only — the paid Kinetic tiers `Kinetic Pro` / `Suite` / `Agency / Scale`; the free tiers keep it absent), and (2) the card is served on the workspace's VERIFIED custom domain (`custom_domain_status='verified'`), never a `*.kntcrd.com` subdomain and never the shared funnelswift redirect host.
- **Sandbox** — each block renders in its own `<iframe sandbox="allow-scripts allow-forms allow-popups allow-modals">` (NO `allow-same-origin`), so a script runs but has an opaque origin and cannot reach the parent page, other cards, the console or the parent domain.
- **Fallback** — on the subdomain / shared host the code is NEITHER rendered NOR dropped: it stays on the row and the editor shows "Custom code only appears on your custom domain".
- **Enforcement points** — `kinetic_handler.rs` (render gate plus the write gate in `create_card` / `update_card`), `features::enforce_feature_flag` (the flag, jsonb-keyed), and `feature_registry::spec` (the admin panel's feature editor). The write gate refuses a free plan from STORING code; the render gate refuses a free plan (or a fallback host) from RENDERING it.
- **Editor** — the card editor's "Custom code" tab holds the three fields, with the 🔒 PRO treatment on a free plan and the custom-domain notice when the workspace has no verified domain.

## Page Templates and Demo Sites

**Admin > Page Templates** is the landing-page library every workspace starts from, sorted by business type. A new template is hidden until you press **Publish**. Built-in templates can be edited or hidden, not deleted. Editing a template never changes pages people already made. In any text, `{business}`, `{in_city}` and `{phone}` are filled in for each business, and `[square brackets]` mark something the owner must fill before publishing.

**Admin > Demo Sites** lists private pages made for one business before it signs up. Each shows its views, when it was first opened and when it ends (30 days unless changed). The link is hidden from search engines and says "Demo prepared for" the business; its form sends nothing. **Make this live** publishes the page in the workspace you pick. FunnelSwift never contacts the business.

Agent Hub makes demos with an API key created by a platform admin (`POST /api/v1/admin/demo-sites`). Any other key is refused. Both features have a switch at the top of their screen, stored in `system_settings` as `funnelswift_page_features`.

## MCP

FunnelSwift's own MCP door at `app.funnelswift.net/mcp` accepts the workspace's own API key and answers eleven reads and twelve writes. It sits as the **last** item of the user's own menu and is labelled exactly `MCP` (convention revised 2026-11-21): one entry, same label and position in every app.
