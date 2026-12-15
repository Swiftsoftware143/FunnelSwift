# FunnelSwift User Guide

## Overview
FunnelSwift is a lead generation and affiliate management platform. Capture leads from multiple sources including manual entry, mobile app scanning, web forms, and API integration.

## Quick Start

1. **Login** at https://funnelswift.net with your credentials
2. **Create an API Key** — go to API Keys → + New Key (needed for web-to-lead)
3. **Set up Web-to-Lead** — go to Web-to-Lead → + New Config → Get embed code
4. **Paste on your website** — add the snippet before `</body>` on any page
5. **Leads auto-capture** — form submissions appear in your FunnelSwift workspace

## Web-to-Lead

### What is Web-to-Lead?
Embed a JavaScript snippet on your external website. When a visitor fills out a form, the data is automatically captured and stored as a lead in your FunnelSwift workspace.

### Setup Steps
1. Navigate to **Web-to-Lead** in the sidebar
2. Click **+ New Config** and fill in:
   - **Name** — descriptive name (e.g., "Website Contact Form")
   - **Default Source** — how to label captured leads (default: "Web Form")
   - **Auto-tag** — optional tag to apply to all captured leads
   - **Rate Limit** — max submissions per hour (default: 100)
3. Click the **link icon (🔗)** on your config to get the embed code
4. If you don't have an API key, go to **API Keys** and create one
5. Replace `YOUR_FULL_API_KEY_HERE` in the embed code with your actual API key
6. Paste the code on your website just before `</body>`

### Field Mapping
The snippet auto-detects form fields:
- `email` / `e-mail`
- `name` / `full_name`
- `first_name` / `fname` / label "First Name"
- `last_name` / `lname` / label "Last Name"
- `phone` / `tel` / `telephone`
- `company` / `organization`
- `message` / `notes` / `comment`
- `website` / `url`
- `title` / `position`
- `linkedin` / `social`
- `address`

Unknown fields pass through as extra data.

### Duplicate Handling
If the email already exists in your workspace, the system returns success but does not create a duplicate. Duplicates are logged for review.

### API Endpoint
Direct POST endpoint: `POST https://funnelswift.net/api/v1/web-to-lead`
Requires: `api_key`, optional `config_id`, and form fields.

## Managing Leads
- **Add Lead** — manual entry with name, email, phone, company, source, tags
- **Edit Lead** — change fields, add optional fields, update tags
- **Lead Stages** — New → Contacted → Qualified → Converted → Lost

## Mobile App (Android)
Download the APK from: https://funnelswift.net/download-app
- Scan business cards via camera (OCR)
- Import phone contacts in bulk
- Search, select, and batch upload

## Account & Plan

### Plans
- **Plans** are managed by admins with configurable features and limits
- **Every new account starts on a free plan** — assigned by the signup handler itself, and the plan a signup request asks for is ignored. The handler no longer names a slug: it binds the free tier of the product being signed up (`plans.price = 0` with `plans.side = 'main'` for `/api/v1/auth/register`, `plans.side = 'kinetic'` for `/api/v1/auth/signup`, `'both'` accepted by either — see `src/plan_resolver.rs`). On a database whose free tiers are named `capture-free` / `kinetic-free` each path gets its own; on an install that still ships only the generic price-0 tier both paths start there and the server logs a warning naming the fix. The response carries `plan_assignment` — when `assigned` is `false` this install has no price-0 plan at all, so the account was created with no plan and an admin must add a free plan.
- **Changing plan is an admin action**, stored as the active row in `tenant_plan_subscriptions`; a plan can also carry an optional `purchase_url` / `payment_provider` field (admin plans API) — nothing in the app turns either into a checkout
- **A workspace with no plan on record is NOT unlimited.** Every limit and feature gate (`src/features.rs`) applies the install's own free tier to it — the same price-0 plan a new signup is seated on: Capture Free for a workspace that owns no card, Kinetic Free for one that already owns one — and the server logs a warning naming the workspace. This is the state a lapsed, deleted or never-written subscription leaves behind, and it used to grant the whole paid product; it now grants exactly what the free tier sells. Seat a plan on the workspace to grant more (an admin override, `POST /api/v1/admin/tenants/:id/feature-override`, still wins over the plan for one tenant).
- **There is no in-app checkout.** FunnelSwift integrates no payment provider and registers no payment webhook receiver, so no payment can be taken and nothing is triggered by one: `POST /api/v1/checkout/create` always refuses and creates nothing — `503 payment_provider_not_configured` while the account has no provider configured (every account today), `501 checkout_not_implemented` once one is configured
- **Accounts are created at signup** (or by an admin) and the plan is applied as above — no purchase is involved

### Email Templates
Transactional emails are rendered from database-stored templates in `email_templates` with `{{variable}}` placeholders:

| Template Type | When Sent | Merge Fields |
|---|---|---|
| `credentials` | **The new-account email** — sent when you sign up, and when an admin creates a user. It carries the first password the system generated for you | `{{name}}`, `{{email}}`, `{{password}}`, `{{login_url}}` |
| `password_reset` | You ask for a password reset — carries the reset code | `{{name}}`, `{{token}}` |
| `welcome` | **Not sent by any code path** — stored and editable, but nothing sends it; your new-account email is `credentials` | `{{name}}`, `{{email}}` |
| `purchase_confirmed` | **Not sent — there is no payment flow**; `send_purchase_confirmed_email()` has no caller | `{{name}}`, `{{plan_name}}` |

All types also bind `{{app_name}}`, `{{app_url}}`, `{{login_url}}`, `{{brand_name}}` and
`{{logo_url}}` — the last two are your workspace's own branding (see *Email Branding* below).
Placeholders must be written with
**double braces** — `{name}` is treated as literal text and is sent to the recipient as-is.

Admins can edit these templates in the admin panel (`Email Templates`) — modify subject lines, the plain-text body and the HTML body (two separate boxes, so neither overwrites the other), and tick *Default for this type* to make a template the one that type's emails are rendered from. The panel lists the merge fields each type supports (read from `GET /api/v1/admin/email-templates/types`), but the editor is plain text: the placeholders are typed by hand.

### Email Branding

Every transactional email your workspace sends can carry **your** logo and display name instead of the
app's. Set it once in **Settings → Email branding**:

- **Brand display name** — the name printed at the top of the message.
- **Brand colour** — the rule under the header.
- **Logo** — a PNG, JPEG, GIF or WebP, up to 2 MB. It sits above every message, so pick one that
  still reads small (about 56 px tall).

How it behaves:

- Branding is **per workspace**, and it applies to *every* transactional email — the sign-in details
  sent to a new user, and password-reset mail. The header is added by the renderer, so you do not have
  to edit any template to get it.
- A message body may also use `{{brand_name}}` and `{{logo_url}}` if you want the branding inline.
- **Nothing changes until you set it.** A workspace with no branding sends exactly the mail it always
  sent: the app's own name and no header.
- The very first email of a brand-new account goes out before that account has had a chance to set a
  logo, so it carries the app's own identity.
- Removing the logo keeps your display name and colour (they are separate fields).

These are the same endpoints the panel card calls, if you script against them:
`PUT /api/v1/settings` with `{key:"email_branding"}`, `POST|DELETE /api/v1/settings/branding/logo`, and
the public `GET /api/v1/branding/logo/:tenant_id` a mail client fetches (no session needed).

## Affiliate Program

Earn a commission by referring people to the SwiftSoftware products. When a lead that flows through your account upgrades to a paid plan in any Swift product, you're credited — every upgrade, forever, no expiry.

- **No separate login** — your existing account is your affiliate account.
- **Opt in** from the Affiliate section of your portal, accept the terms, and you're auto-approved.
- **Payout rate** is tied to your plan (Free 20% → Agency 50%).

For the full, plain-language guide see **AFFILIATE_GUIDE.md**.

## Tags & Tag Groups
Organize leads by categories. Tags can be grouped into: Source, Status, Events, Services, Engagement, Custom.

## Custom Code

On a paid plan, you can drop your own code into each Kinetic card — a chatbot, an accessibility
(ADA) widget, or any other HTML or JavaScript embed.

- **Three slots per card** — open a card and choose the **Custom code** tab, then paste into
  **Header code**, **Body code** and **Footer code**. Header and footer sit at the top and bottom of
  the card; body code sits around your content. The card's own content stays exactly as it is —
  custom code is added around it, never in place of it.
- **Scripts are allowed** — a chatbot or ADA widget is a `<script>` tag, so it runs. Each block runs
  inside its own **sandbox** (an isolated frame), so it cannot reach the rest of the page, your other
  cards, or the admin console.
- **Paid plans only** — the Custom code tab is marked 🔒 PRO on the free plan.
- **Custom code only appears on your custom domain.** It renders only when the card is opened on your
  own verified custom domain — never on the `*.kntcrd.com` subdomain or the shared link. Your code is
  kept safe either way; it is simply hidden until the card is opened on your own domain.

## Legal Library

Your legal text — campaign rules, privacy policy, terms of service, affiliate disclosure, GDPR
notice and cookie consent — is stored **once** for your whole account, in **Library → Legal**.
Every public page, lead form and email reads it automatically, so there is nothing to paste into
each page.

- **Store once, inherit** — new cards, forms and emails pick up your saved text automatically.
- **One edit point** — change the default and every page and email that has not been changed
  individually updates at once. No redeploy.
- **An override if you need one** — a single card or form can carry its own text; everything else
  keeps the account default.
- **Who edits what** — the account owner sets the default. A team member can set their *own*
  override, which applies to the pages they own and falls back to the default otherwise.
- **At the point of use** — a visitor opens your legal text in a pop-up on the page, and the
  cookie banner explains what cookies you use. Each document also has a link to its one shared
  page you can hand out.

New accounts start with sample text ready to edit — save it to make it yours.
