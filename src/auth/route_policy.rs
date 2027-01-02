//! Default-deny routing for the API surface (kanban t_1f29c01f, precedent
//! `IncentiveSwift/src/security/route_policy.rs` @47c909a4).
//!
//! # The rule
//!
//! **A mounted `/api/` route is PRIVATE unless it appears in [`PUBLIC_ROUTES`]**. FunnelSwift
//! already had a global fail-closed gate ([`crate::auth::global_auth::require_auth`], wired in
//! `api_router::create_router`), so — unlike IncentiveSwift, where a handler that forgot its
//! `AuthenticatedUser` extractor answered an anonymous caller — nothing was anonymously reachable
//! by accident. What was *not* committed was the decision: the whitelist lived as an ad-hoc
//! `PUBLIC_EXACT` array plus two `path.starts_with(..)` prefix arms inside the middleware, and one
//! blanket default-allow shape. This module is the committed list, and the middleware now reads
//! only from it.
//!
//! # The census (re-measured 2026-10-24 by the test's own counter over `api_router.rs`)
//!
//! Re-measured 2026-10-28: TWO more private mounts. `GET /api/v1/leads/:id/provisioning`
//! (the lead form's own view of the tag-driven free-account flow) and
//! `GET /api/v1/settings/branding/preview-body` (the branded email
//! RENDERED for the pane instead of mailed, cron 2026-10-28) — both plain `require_auth` routes
//! scoped to the caller's own tenant, so nothing about the boundary moved: only the numbers.
//!
//! Re-measured 2026-10-25: ONE more private mount, `POST /api/v1/settings/branding/preview`
//! (commit b39b9bf, the operator's branded-email preview), which was committed without bumping
//! this census — the test below was RED on HEAD until this line and the numbers were corrected.
//! It is a plain `require_auth` route, so nothing about the boundary moved.
//!
//! The 2026-10-24 recount picked up three PRIVATE routes committed after the 2026-10-21 census
//! and never folded in: a campaign DELETE, a teammate DELETE on the operator surface, and the
//! operator's purchase-request screen. Nothing about the boundary moved — those three are plain
//! `require_auth` routes — so only the numbers changed.
//!
//! 2026-11-06 recount: THREE private mounts — `GET|POST /api/v1/support-requests` (one mount, two
//! methods on one path, the customer's own help request) plus the operator's
//! `GET /api/v1/admin/support-requests` and `PUT /api/v1/admin/support-requests/:id`. All three
//! are plain `require_auth`; the two admin arms are additionally role-checked by
//! `admin_surface_denied`. Nothing about the boundary moved: only the numbers.
//!
//! 2026-11-13 recount: FIVE more private mounts landed since the 2026-11-10 census — the
//! API-keys surface (`GET|POST /api/v1/api-keys`, `DELETE /api/v1/api-keys/:id`, and the
//! `:id/regenerate` + `:id/reveal` pair), the customer's `POST /api/v1/auth/close-account`, and
//! the console's `GET|POST /api/v1/feedback`. Every one is a plain `require_auth` route scoped to
//! the caller's own tenant (the API-key writers are additionally owned by the caller's account), so
//! the public and internal buckets did NOT move: nothing became reachable without a credential.
//! Only the numbers changed. Found by the nightly gate (cargo test was RED on HEAD), not by a card.
//!
//! 2026-11-13 recount (CoreSwift mapper schema): ONE more private mount —
//! `GET /api/v1/integration/schema`, the CoreSwift visual field mapper's SOURCE describe endpoint
//! (spec /opt/swift/docs/coreswift-data-mapping-spec-2026-11-13.md §2). It is a plain `require_auth`
//! route (NOT under `/api/v1/admin/`), so the role check lives in the handler (`auth.is_admin` ->
//! 403); the public and internal buckets did NOT move.
//!
//! 2026-11-14 recount (inbound attachments): ONE more private mount —
//! `GET /api/v1/private-email/messages/:id/attachments/:attachment_id`, the file a message
//! carried (kanban t_f919924f, ported from ADASwift). It sits on the private-email router beside
//! the message reader and is `require_auth` + tenant-scoped in the handler, so the public and
//! internal buckets did NOT move.
//!
//! 2026-11-15 recount (the customer's own data export): ONE more private mount —
//! `GET /api/v1/account/export`, the whole-account JSON download added to the customer console's
//! Profile screen. It is a plain `require_auth` route scoped to the SESSION's tenant (no id in the
//! path), so the public and internal buckets did NOT move: only the numbers.
//!
//! 294 `.route(..)` mounts / 294 unique paths, classified three ways (re-measured 2026-12-12):
//!
//! (The 2026-11-06 recount also folds in TWO public `/api` mounts that the same day's contact-page
//! work landed without bumping this census — `POST /api/v1/public/support-request` (a visitor with
//! no account files a help request) and `POST /api/v1/public/support-answer` (that visitor reads
//! the operator's answer back with the reference they were given). Both are anonymous BY
//! CONSTRUCTION and each is narrow in its own handler, so the boundary is unchanged: the public
//! bucket moved 21 -> 23 and the API total 200 -> 202, while the private count stayed at 176.)
//!
//! (The 2026-11-04 recount folds in TWO private `/api` mounts, `GET|PUT
//! /api/v1/admin/platform-settings` — the System Settings screen's installation-wide controls,
//! which had a screen promising them and no backend until that date. Both are role-checked by
//! `admin_surface_denied` exactly like their neighbours, so nothing about the boundary moved:
//! only the numbers.)
//!
//! (The 2026-10-31 recount folds in ONE private `/api` mount, `POST
//! /api/v1/admin/email-log/send-reset` — the operator console's remedy for a credentials email
//! that never left, commit 4593f8b. It is a plain `require_auth` route on the operator surface
//! (role-checked by `admin_surface_denied` like its 38 neighbours), so nothing about the boundary
//! moved: only the numbers. That commit landed the route without bumping this census, which left
//! `cargo test` RED on HEAD from 06:38 until this line — the same shape the 2026-10-25 entry
//! below records, and the reason the test prints WHICH bucket moved.)
//!
//! (The 2026-10-30 recount folded in ONE private `/api` mount added after the 2026-10-24 numbers —
//! no boundary moved, only the count. The same day's pricing page added ONE public mount,
//! `/api/v1/public/plans`, which is the anonymous price list it prints; that is the `20 -> 21`
//! below. This test is the guard that says so out loud.)
//!
//! ```text
//!  233 mounts  /api/**           233 unique paths, no duplicate (the retired
//!                                 `/api/v1/linkedin/auth` pair — POST + DELETE on one path — was
//!                                 the last duplicate; the stub trio is gone, 2026-11-10)
//!     26        public            -> PUBLIC_ROUTES below (the two card-QR image READs
//!                                    joined them on 2026-10-21: a QR is fetched by a bare
//!                                    `<img src>` that carries no Authorization header; the
//!                                    public price list joined on 2026-10-30, the anonymous
//!                                    help desk pair on 2026-11-06)
//!      3        internal          -> INTERNAL_ROUTES below (own shared key at the boundary)
//!    204        private           -> require_auth: app JWT, tenant-status checked
//!                                    (44 of them `/api/v1/admin/**` = the operator surface,
//!                                     additionally role-checked by admin_surface_denied)
//!    26 mounts   served surfaces   -> SSR card/funnel pages, public lead + unlock POSTs,
//!                                    tracking pixel, `/`, `/robots.txt`, `/admin/plans`.
//!                                    Deliberately outside the credential boundary (`is_api_path`);
//!                                    none of them reads a credential and none returns tenant data
//!                                    — they render a public page or accept a public form post
//!                                    keyed by a public slug.
//! ```
//!
//! 2026-11-10: three routes left the API surface — `POST|DELETE /api/v1/linkedin/auth` and
//! `GET /api/v1/linkedin/auth/status` were an inert stub (they answered success while
//! `linkedin_auths` stayed at 0 rows and no served page called them), so they were RETIRED rather
//! than left to lie. That is the `202 -> 200` API mounts and the `176 -> 174` private bucket. The
//! numbers above are MEASURED from the router by the census test below, not carried forward: the
//! block had drifted to 200/199/21/176 against a real 228/227/23/176 before this recount.
//!
//!
//! The count moved TWICE on 2026-10-18 and only one of the two bumped this census: the
//! sign-in-address pair (`POST /api/v1/auth/email-change` + its confirm leg, commit cb19fbf) added
//! a mount and left the numbers here (and in the test below) one short, so `cargo test` was RED on
//! HEAD. The CSV lead import (`POST /api/v1/leads/import`, this commit) added the next one, and both
//! are counted now.
//!//! Three movements since the first census. The first two share one shape — an image the recipient's
//! own client fetches with a bare `<img src>`, which cannot present a bearer token:
//!
//! * the profile-picture pair (`POST /api/v1/auth/avatar` + `GET /api/v1/auth/avatar/:user_id`,
//!   kanban t_ff948669): the write stays private, the read joins the public list below;
//! * the email-branding pair (`POST|DELETE /api/v1/settings/branding/logo` +
//!   `GET /api/v1/branding/logo/:tenant_id`, kanban t_c06a32eb): same split, and the read is
//!   fetched by a MAIL CLIENT, which has no session at all;
//! * `POST /api/v1/tenants/bulk-delete` (the admin bulk tenant delete, commit d85b5fd) — a NEW
//!   private route with no public twin, which is why the mount count moved and the classification
//!   below moved with it.
//!
//! The fourth movement is the pair the workspace Email Provider screen required (kanban
//! t_7ac7ceb5): `GET /api/v1/settings/email-config` (read the workspace's own sender and which
//! configuration a send would actually use) and `POST /api/v1/settings/email-config/test` (send one
//! message through that workspace's own configuration). Both are private — the WRITE stays the
//! existing `PUT /api/v1/settings`, so this pair adds no second writer and nothing anonymous.
//!
//! The fifth movement REMOVES two entries rather than adding any (kanban t_34987283, found by the
//! fleet allowlist census t_e5e86046). `GET /api/v1/web-to-lead/configs/:id/embed` and
//! `POST /api/v1/checkout/create` each carried a comment promising an anonymous contract their
//! handler refuses — and the handler was right in both cases: the embed route is the tenant's own
//! snippet generator, which returns its config's `public_key` (the very credential the public
//! `POST /api/v1/web-to-lead` resolves a tenant from), and checkout/create loads the authenticated
//! tenant's own payment-provider row. Both are documented as JWT routes (`docs/ADMIN_GUIDE.md`,
//! `README.md`), the one shipped caller of checkout (`www-app/upgrade.js`) sends a bearer token, and
//! nothing credential-less calls either. Measured anonymous, both answered 401 before and after, so
//! the removal changes no live behaviour — it makes the committed list say what the app already does.
//! The census above moved 18 -> 16 public and 148 -> 150 private with it.
//!
//! **No route was found answering an anonymous caller by accident** — the `require_auth` gate was
//! doing its job. The two changes this module makes are structural, and both close a default-allow
//! shape rather than a live leak:
//!
//! 1. `INTERNAL_ROUTES`. `/api/v1/internal/**` used to be a blanket bypass
//!    (`is_internal()` -> `next.run(req)`) that relied on every handler remembering its own
//!    `x-internal-key` check. All three current handlers do check it, but a *new* route under that
//!    prefix would have been anonymous until its author remembered. Now the three routes are named
//!    here and the shared key is required at the boundary, so the fourth one is private by
//!    default.
//! 2. The public arms are **templates matched segment-wise**, not `path.starts_with(..)`. Before,
//!    `path.starts_with("/api/v1/checkout/session/")` made *any* future route under that prefix
//!    public. Now only the mounted `/api/v1/checkout/session/:id` shape is, and a new sibling route
//!    is private until somebody writes it down here.
//!
//! # Credentials accepted
//!
//! An app JWT (`Authorization: Bearer`, HS256 over `JWT_SECRET`, `iss=funnelswift`,
//! `aud=funnelswift-api`) — the only caller credential this app issues; the `api_keys` table and
//! the credential surface were retired (migration 090 / kanban t_5a3c2d9c, t_726416be), so there is
//! no "issued API key" arm here. For [`INTERNAL_ROUTES`] the credential is the app's own shared
//! secret (`INTERNAL_SYNC_KEY`) presented as `X-Internal-Key`. The credential decision never
//! *widens* a caller's reach: the handler still owns authorisation (which tenant, which role), so
//! this can only refuse an anonymous caller.
//!
//! # Adding a route
//!
//! Leave it out of both lists and it is private. Add an entry only when the route must answer a
//! caller that presents no credential — and add the shape to the test module below so the decision
//! and its reason are recorded with the code.

/// Routes that may be reached with NO credential at all.
///
/// Templates use axum's `:param` spelling and match by segment (see [`is_public_route`]), so
/// `/api/v1/checkout/session/:id` accepts `/api/v1/checkout/session/anything` but never
/// `/api/v1/checkout/session/a/b`.
pub const PUBLIC_ROUTES: &[&str] = &[
    // --- liveness ---------------------------------------------------------------
    // Read by the fleet uptime watchdog (`funnelswift:8080:/api/v1/health`) and by
    // `funnelswift-deploy.sh`, which fails the deploy on anything but 200. Both spellings the
    // router mounts are listed.
    "/api/health",
    "/api/v1/health",
    // --- account entry points ---------------------------------------------------
    // The signup flow has to be anonymous by definition: this is where a credential is created.
    "/api/v1/auth/register",
    "/api/v1/auth/signup",
    "/api/v1/auth/login",
    "/api/v1/auth/forgot-password",
    "/api/v1/auth/reset-password",
    // The confirmation half of the sign-in-address change (cron 2026-10-18). The customer opens the
    // link from the NEW mailbox in a browser with no session; the mailed token IS the credential,
    // and the handler accepts nothing else. Its request twin (`/api/v1/auth/email-change`) stays
    // PRIVATE — the exact-template matcher below is what keeps the pair apart.
    "/api/v1/auth/email-change/confirm",
    // --- public catalogues / served marketing surfaces --------------------------
    "/api/v1/seo/sitemap.xml",
    // The marketing site injects the platform-level `seo_*` rows from `site_settings` (no tenant
    // column) into its HTML; the handler reads only those keys.
    "/api/v1/seo/inject",
    // The price list the ANONYMOUS marketing pricing page prints. A stranger is exactly who needs
    // to know what a plan costs; the handler serves names, slugs and the two prices and nothing a
    // tenant owns (measured 2026-10-30 — the page claimed its prices were the install's, and they
    // were hand-authored HTML).
    "/api/v1/public/plans",
    // The page/checkout owner's playbook event ingest (kanban t_8d827f42). The token in the path
    // names exactly ONE workspace and is signed with a value only this install holds, so it is a
    // credential, not an identifier. Narrow by construction: it writes ONE inbox row and answers
    // 202 — no tenant data is read, nothing is sent, and no customer system is called.
    "/api/public/playbook-events/:token",
    // The opt-out page a notification mail links to (kanban B214, 2026-11-21). Public on purpose:
    // the HMAC token in the path is the credential, and a mail client holds no session.
    "/api/public/unsubscribe/:token",
    // The one-click MARKETING-CONSENT withdrawal (kanban t_7addc695). Public for the same reason the
    // unsubscribe link is: the HMAC token in the path is the credential, and a mail client holds no
    // session. The handler records the withdrawal as a consent record and suppresses the address.
    "/api/public/consent/withdraw/:token",
    // A visitor who is NOT signed in files a help request (2026-11-06). The login page's own
    // "still locked out?" sentence named a support address whose domain publishes no mail
    // exchanger, so a locked-out customer's message bounced; the form now files the message into
    // the operator's support queue instead. The handler takes no credential and reads no tenant —
    // it writes ONE row with a NULL tenant, an address the visitor typed and a bounded message,
    // and refuses a fourth message from one address within the hour.
    "/api/v1/public/support-request",
    // --- reading the ANSWER to that message (2026-11-06) ---------------------------------------
    // The visitor who filed it is not signed in, so the answer cannot sit behind a session. The
    // reference (an unguessable uuid) plus the address they filed with ARE the credential;
    // anything that does not match BOTH answers one neutral 404. Narrow by construction: ONE
    // workspace-less row, returning the subject, the status and the operator's answer.
    "/api/v1/public/support-answer",
    // --- inbound mail for the private inbox (kanban t_5592e079) -----------------
    // Mailgun posts a delivered message here with NO session; the credential is the per-domain
    // signing key the handler verifies itself, and a delivery whose signature does not check out
    // is stored as nothing. Narrow by construction: ONE handler, which resolves the domain from
    // the recipient address and refuses anything it cannot match.
    "/api/v1/webhooks/mailgun/inbound",
    // The provider's DELIVERY events (2026-11-22): a hard bounce, a spam complaint and a list
    // unsubscribe, posted with no session like every provider webhook. The credential is a secret
    // this app generates and carries IN THE PATH (`mailgun_events_token`), compared in constant
    // time before anything is written; a wrong token is a 403 and records nothing.
    "/api/v1/webhooks/mailgun/events/:token",
    // The OTHER receiver a domain can choose (measured live 2026-11-14: the console hands a
    // SendGrid-hosted customer this URL, and the router existed but was never mounted, so it
    // answered 404). SendGrid signs nothing — the unguessable per-domain `inbound_token` in the
    // path IS the credential, and a token that names no domain writes nothing.
    "/api/v1/webhooks/sendgrid/inbound/:token",
    // --- public lead capture / checkout -----------------------------------------
    // The lead-capture form on a served funnel posts here with no session (the visitor is
    // anonymous by construction); the handler scopes the write to the tenant it resolves from the
    // submitted context.
    "/api/v1/web-to-lead",
    // --- TWO ENTRIES REMOVED, and their handlers are the reason (kanban t_34987283) ----------
    // Both were INERT: each asserted an anonymous contract its handler refuses, and refusing is
    // correct — so the entry list, not the handler, was wrong. Reinstating either path here would
    // reopen the hole the removal closes.
    //
    //   * `GET /api/v1/web-to-lead/configs/:id/embed` was commented "Public embed for a web-to-lead
    //     form". It is the tenant's OWN embed-code generator
    //     (`handlers::web_to_lead_handler::get_web_to_lead_embed`): it takes a hard `AuthUser` and
    //     returns the CALLER's config's `public_key`. Admitted anonymously it would hand out another
    //     tenant's public key — and that key is precisely the credential the `POST /api/v1/web-to-lead`
    //     entry above resolves a tenant from, so the entry was asking the boundary to leak the POST's
    //     own credential. Building the snippet is an authenticated action in the workspace UI (the
    //     link icon on the Web-to-Lead screen, which holds a session); the public half of the pair is
    //     the POST, and it stays above.
    //   * `POST /api/v1/checkout/create` was commented "the handler creates the session and scopes it
    //     to the tenant named in the request". It does not: `handlers::checkout_handler::
    //     create_checkout_session` takes a hard `AuthUser` and loads THAT tenant's own
    //     `payment_providers` row to reach that tenant's Stripe key. Its only shipped caller,
    //     `www-app/upgrade.js`, sends `Authorization: Bearer`. Anonymous it would let anyone start a
    //     checkout in any tenant, so that sentence is false and must not be made true.
    //
    // Measured live with no credential, on 127.0.0.1:8080: both paths answer 401 before and after the
    // removal — the STATUS is unchanged, which is the point (no caller loses anything). The refusing
    // LAYER is what moved, and it is visible in the body: an anonymous probe used to reach the handler
    // and be refused by its `AuthUser` extractor (`{"error":"Missing authorization header"}`), and now
    // the boundary refuses it one step earlier (`require_auth` -> `{"error":"Authentication required",
    // "status":401}`, `global_auth::reject`). That body change is the deploy proof for this card: the
    // entry list, not just the handler, is doing the refusing.
    // The buyer lands back from the payment provider with no JWT. The route is session-id-scoped
    // and returns only that session's own non-sensitive summary.
    "/api/v1/checkout/session/:id",
    // Public viewer confirmation of a card's consent / age gate. The viewer is anonymous and has
    // no JWT; the handler issues the HMAC for the card's *current* gate configuration only (an
    // unconfigured gate is refused).
    "/api/v1/kinetic/cards/:id/gate",
    // Public viewer confirmation of a MINI PAGE's consent / age gate (kanban t_78c342b5). Same
    // contract as the card door above: the anonymous viewer, the page addressed by id, the row's
    // CURRENT configuration decides which gates exist. The decision is recorded as evidence.
    "/api/v1/funnels/:id/gate",
    // The address verifier's own token (kanban t_25c4a0d0). Public BY CONSTRUCTION: it answers only
    // on a hostname that already claims a workspace, with that workspace's opaque random token, and
    // it is the proof a custom-domain verification compares against. No card data, no ids, no PII.
    "/api/v1/public/address-token",
    // A card's image-block picture (David, 2026-12-12). Public for the same reason the profile
    // picture read is: an `<img src>` cannot carry a bearer token, the id is an unguessable uuid,
    // and the route returns only a picture its owner already published on a public page.
    "/api/v1/public/block-image/:id",
    // A card's auto-generated link-preview picture (kanban t_94bee226). Public for the same reason
    // the block image is: a social crawler fetches an og:image with no credential, and the only
    // bytes the route returns are drawn from a card that is already published (archived cards 404).
    "/api/v1/public/card-preview/:slug",
    // --- inbound webhooks (their own signature / shared key is the credential) --
    // The fleet's sibling apps (WorkflowSwift, ADASwift, missedcallrespondr) post conversions here
    // and carry no JWT; the handler gates itself on `x-internal-key`.
    "/api/v1/webhooks/conversion",
    // The affiliate programme's STATUS event (kanban t_15c98d09): MissedCall Respondr and ADASwift
    // post here after a plan is seated, with HMAC-SHA256 over `timestamp.body` in `X-Signature`. A
    // sender cannot present a session, so this ONE path is anonymous — the handler verifies the RAW
    // body before parsing it, fails closed on a bad signature and writes nothing, and refuses with
    // 503 when no secret is configured. It is NOT an internal route: `x-internal-key` is not this
    // door's credential, and listing it there would make the boundary demand the wrong header.
    "/api/internal/events/user-upgraded",
    // Stripe's receiver. Stripe cannot present a JWT; the ONLY thing that authenticates a delivery
    // is the `Stripe-Signature` HMAC against the tenant's stored signing secret, with the `t=`
    // freshness arm and a per-event idempotency guard, in `checkout_handler::stripe_webhook`.
    "/api/v1/webhooks/stripe",
    // --- payment processor receivers (kanban t_a1329c01) -------------------------
    // One receiver per selectable processor (Stripe direct / NMI / Electronic Payments). A provider
    // cannot present a session token, so the ONLY thing that authenticates a delivery is the HMAC
    // over its raw body against the matching workspace's sealed signing secret; an unsigned, forged
    // or stale body is refused 4xx before anything is parsed, and a verified event is RECORDED as
    // evidence, never acted on. The workspace is whoever's secret verifies the delivery, which is why
    // there is no tenant in the path. See `payment_processors::webhooks`.
    "/api/v1/payment-webhooks/stripe",
    "/api/v1/payment-webhooks/nmi",
    "/api/v1/payment-webhooks/epi",
    // --- profile pictures (kanban t_ff948669) -----------------------------------
    // A rendered `<img src>` cannot carry the `Authorization` header, so a customer's own profile
    // picture has to be fetchable without one — the same reason the fleet serves card images from a
    // URL. The route returns ONE thing: the image that user uploaded, keyed by an unguessable uuid,
    // with the content type sniffed from the bytes at upload time (`auth::handlers::get_avatar`).
    // It carries no tenant column, no credential and no row of user data, and a user with no picture
    // answers 404. The UPLOAD twin (`POST /api/v1/auth/avatar`) is deliberately NOT here: writing a
    // picture is an authenticated action.
    "/api/v1/auth/avatar/:user_id",
    // --- tenant email branding (kanban t_c06a32eb) ------------------------------
    // The logo an account puts at the top of its transactional mail. A mail client fetches this with
    // no credential whatsoever, so a token-gated logo would simply never appear — the same reason
    // the avatar above is here. The route returns ONE thing: the image that tenant uploaded, keyed by
    // an unguessable uuid, with the content type sniffed from the bytes at upload time
    // (`handlers::branding_handler::get_logo`); it carries no tenant data, no credential and no row
    // of customer information, and a tenant with no logo answers 404. The UPLOAD and DELETE twins
    // (`/api/v1/settings/branding/logo`) are deliberately NOT here: writing a logo is an
    // authenticated action against the caller's own tenant.
    "/api/v1/branding/logo/:tenant_id",
    // --- mobile-app interest capture --------------------------------------------
    // The marketing site's /download-app page asks an anonymous visitor for their email so they can
    // be told when the iOS app ships. There is no account and no credential at that point: the ask
    // IS the anonymous case, so the route is here by definition. Its write has no tenant column
    // (the interest is in the product's own mobile app, not in a workspace) and the handler caps
    // every field, which is what keeps an anonymous door from storing arbitrary text.
    "/api/v1/mobile-notify",
    // --- card QR images (cron 2026-10-21) ---------------------------------------
    // A QR is fetched by a bare `<img src>` in the console, on a card page or in a mail client: no
    // `Authorization` header travels with it, so a token-gated image never renders. Measured in a
    // real browser before this entry existed — the console's QR panel answered 401 and the code
    // showed as a broken image, which is indistinguishable from "the QR feature is broken". The
    // route returns ONE thing: a PNG/SVG encoding the card's PUBLIC address, keyed by an
    // unguessable uuid; it carries no tenant data and no row of customer information, and a
    // missing or switched-off row answers 404. The WRITE twins (POST/PUT/DELETE
    // `/api/v1/kinetic/qr`) stay private — minting a code is an authenticated action.
    "/api/v1/kinetic/qr/:id/png",
    "/api/v1/kinetic/qr/:id/svg",
    // --- signup username check (David's username model, 2026-12-30) ---------------------------
    // The signup form's live availability field: no account exists yet, and the route answers ONE
    // thing — whether a username (3-63 chars, same validator the save uses) can be claimed, plus
    // the kntcrd.com/<username> it would become. No tenant data and no write.
    "/api/v1/public/username-availability",
];

/// Internal (service-to-service) routes: reachable with the app's own shared key and nothing else.
///
/// These are the `/api/v1/internal/**` mounts, previously a blanket bypass. The key is checked at
/// the boundary in `global_auth::require_auth` (constant-time) *in addition to* the handler's own
/// check, so a route added under this prefix without an entry here is refused as an ordinary
/// private route instead of being anonymously reachable.
pub const INTERNAL_ROUTES: &[&str] = &[
    "/api/v1/internal/portfolio-sync",
    "/api/v1/internal/affiliate/upgrade-event",
    "/api/v1/internal/affiliate/apply-rate-bands",
];

/// Routes a durable API KEY may never call, whoever minted it (2026-11-24, fleet standard §3).
///
/// An API key authenticates as its minting user, so without this list an agent holding a
/// customer's key — the fleet MCP server's normal credential — could end or wipe the account if it
/// were asked to. The standard is explicit: "no AI agent, API key or MCP tool may ever do it. A
/// signed-in human, with their password, is the only path."
///
/// The boundary (`global_auth::require_auth`) refuses a key here BEFORE any handler runs, and the
/// handlers refuse it again from `AuthUser::via_api_key`, so the rule does not depend on one layer.
/// Membership is NOT an allowlist: these routes stay private like every other `/api/` route, they
/// are only narrower. `erasure_guard` (the §6 test module) fails if either entry leaves this list
/// or if a route naming close/erase is added without joining it.
pub const HUMAN_ONLY_ROUTES: &[&str] = &[
    // The account is CLOSED (a state): access ends, sessions and keys die.
    "/api/v1/auth/close-account",
    // The account's DATA IS DESTROYED. No undo.
    "/api/v1/auth/erase-data",
    // A person chooses the FIRST password of their account. A key holder could otherwise set the
    // password on an account whose credentials mail never arrived, and then use it at the erasure
    // door — the same class, one step earlier.
    "/api/v1/auth/initial-password",
];

/// Is `path` one of the committed human-only templates?
pub fn is_human_only_route(path: &str) -> bool {
    HUMAN_ONLY_ROUTES.iter().any(|t| matches_template(t, path))
}

/// Is `path` (a concrete request path) one of the committed public templates?
pub fn is_public_route(path: &str) -> bool {
    PUBLIC_ROUTES.iter().any(|t| matches_template(t, path))
}

/// Is `path` (a concrete request path) one of the committed internal templates?
pub fn is_internal_route(path: &str) -> bool {
    INTERNAL_ROUTES.iter().any(|t| matches_template(t, path))
}

/// Does this request path belong to the API surface the credential boundary covers?
///
/// Everything else the router mounts is a SERVED surface: the SSR card/funnel pages, the public
/// lead/unlock form posts, the tracking pixel, `/`, `/robots.txt` and `/admin/plans` (a static
/// Askama shell with no query). Keeping them out of the boundary is the pre-existing, deliberate
/// split (`require_auth` always guarded `/api/` only): a served page carries no tenant data, it
/// renders and then asks the API with the session the browser holds. The census of those 26 mounts
/// is in the module docs.
pub fn is_api_path(path: &str) -> bool {
    path.starts_with("/api/")
}

/// Does one template match one concrete path?
///
/// Segment-wise: the split lengths must agree and every template segment is either a `:param`
/// (any one non-empty segment) or the identical literal. Deliberately stricter than a string
/// prefix — `/api/v1/plansX` is a different route and must not be caught, and a template can never
/// accidentally swallow a longer path.
fn matches_template(template: &str, path: &str) -> bool {
    let t: Vec<&str> = template.split('/').collect();
    let p: Vec<&str> = path.split('/').collect();
    if t.len() != p.len() {
        return false;
    }
    t.iter().zip(p.iter()).all(|(tseg, pseg)| {
        if tseg.strip_prefix(':').is_some() {
            !pseg.is_empty()
        } else {
            tseg == pseg
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        is_api_path, is_internal_route, is_public_route, matches_template, INTERNAL_ROUTES,
        PUBLIC_ROUTES,
    };

    /// The `.route("…")` literals in one router source file, in mount order.
    fn route_literals(src: &str) -> Vec<String> {
        let bytes = src.as_bytes();
        let needle = b".route(";
        let mut out = Vec::new();
        let mut i = 0usize;
        while i + needle.len() <= bytes.len() {
            if &bytes[i..i + needle.len()] == needle {
                let mut j = i + needle.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    let mut k = j + 1;
                    while k < bytes.len() && bytes[k] != b'"' {
                        k += 1;
                    }
                    out.push(src[j + 1..k].to_string());
                }
                i = j;
            } else {
                i += 1;
            }
        }
        out
    }

    /// The route templates `api_router.rs` mounts, read from the source at compile time. A route
    /// joining or leaving the router changes this set, which is what makes the parity tests below
    /// fail loudly instead of the allowlist silently rotting.
    fn mounted_routes() -> Vec<String> {
        route_literals(include_str!("../api_router.rs"))
    }

    /// Sub-routers that `api_router.rs` mounts with `.nest("<prefix>", …)` and that carry routes of
    /// their OWN: `(prefix, module source)`. Their `.route("…")` literals live in the module, so an
    /// allowlist entry naming one of those paths looks unmounted to [`mounted_routes`].
    ///
    /// Measured 2026-11-14: the SendGrid inbound receiver (`/api/v1/webhooks/sendgrid` +
    /// `/inbound/:token`) was mounted as a nest and is deliberately PUBLIC — SendGrid signs
    /// nothing, so the unguessable per-domain token in the path IS the credential — and this test
    /// went red on HEAD with no code wrong. The table is explicit rather than a general nest
    /// expander so a typo cannot widen the whitelist: only a path that really appears as a
    /// `.route(..)` literal in the named module is accepted under that prefix.
    const NESTED_ROUTERS: &[(&str, &str)] = &[
        (
            "/api/v1/webhooks/sendgrid",
            include_str!("../private_email/webhook_handler.rs"),
        ),
        // Payment processor receivers (kanban t_a1329c01): the public allowlist above names their
        // concrete paths, and the `.route(..)` literals live in this module.
        (
            "/api/v1/payment-webhooks",
            include_str!("../payment_processors/webhooks.rs"),
        ),
    ];

    /// True when an allowlist entry names a route the app really serves — mounted at top level, or
    /// contributed by one of the `.nest()`ed routers above.
    fn names_a_served_route(entry: &str, mounted: &[String]) -> bool {
        if mounted.iter().any(|m| m == entry) {
            return true;
        }
        NESTED_ROUTERS.iter().any(|(prefix, src)| {
            entry
                .strip_prefix(prefix)
                .is_some_and(|rest| route_literals(src).iter().any(|r| r == rest))
        })
    }

    /// Every committed allowlist entry must name a route the router actually mounts. A typo, or an
    /// entry left behind after a route is renamed, is a live hole the moment some other route takes
    /// that path — so it fails here instead.
    #[test]
    fn every_allowlist_entry_names_a_mounted_route() {
        let mounted = mounted_routes();
        assert!(
            mounted.len() > 150,
            "route census found only {} routes — the extractor is broken, not the allowlist",
            mounted.len()
        );
        for entry in PUBLIC_ROUTES.iter().chain(INTERNAL_ROUTES.iter()) {
            assert!(
                names_a_served_route(entry, &mounted),
                "{entry:?} is not a mounted route (the router's own spelling must match exactly)"
            );
        }
    }

    /// The census the module docs quote: the mount count and how it splits.
    ///
    /// RE-MEASURED 2026-11-14 (fleet cron): the anonymous Mailgun inbound receiver
    /// (`/api/v1/webhooks/mailgun/inbound`) and the SendGrid nest landed in `api_router.rs` without
    /// bumping this tuple, so `cargo test` was RED on HEAD again. Measured from the router today:
    /// 236 mounts, 236 unique, 210 on the API surface, 24 public, 3 internal, 183 private, 26 served.
    ///
    /// NOTE (kanban t_5592e079): this counts the `.route(..)` mounts in `api_router.rs` only. The
    /// workspaces and private-inbox routers are `.nest()`ed (their routes live in
    /// `src/workspaces/` and `src/private_email/`), so they are not in these numbers — every one
    /// of those paths is under `/api/` and therefore PRIVATE (behind `require_auth`) unless named
    /// above, which is the property this test exists to protect. If a route is
    /// added or removed, this test is the reminder to re-measure the docs above with it.
    ///
    /// RE-MEASURED 2026-11-18 (fleet cron): `POST /api/v1/team/members/:id/reissue` (commit
    /// 9542e7b, "a workspace can send a teammate's login details again") landed without moving this
    /// tuple, so `cargo test` was RED on HEAD for every later run. It is a console write that takes
    /// the tenant from the session, so it belongs in `private`. RE-MEASURED 2026-11-21 (cron
    /// `default`): the opt-out page (public) and three operator doors onto the do-not-mail list
    /// (private) — 243 mounts, 243 unique, 217 on the API surface, 25 public, 3 internal,
    /// 189 private, 26 served.
    #[test]
    fn the_census_shape_is_what_the_docs_say() {
        let mounted = mounted_routes();
        let mut unique: Vec<&String> = mounted.iter().collect();
        unique.sort_unstable();
        unique.dedup();
        let api = mounted.iter().filter(|p| is_api_path(p)).count();
        let public = mounted.iter().filter(|p| is_public_route(p)).count();
        let internal = mounted.iter().filter(|p| is_internal_route(p)).count();
        // Everything on the API surface that neither list claims is behind `require_auth`.
        let private = mounted
            .iter()
            .filter(|p| is_api_path(p) && !is_public_route(p) && !is_internal_route(p))
            .count();
        let served = mounted.len() - api;
        // One tuple, so a movement names WHICH bucket moved instead of only that the total did.
        assert_eq!(
            (
                mounted.len(),
                unique.len(),
                api,
                public,
                internal,
                private,
                served
            ),
            // 2026-11-16: +1 mounted API route, private — `GET /api/v1/account/export` (commit
            // 3836015, "a customer can download their own workspace's data"). It takes the tenant
            // from the session like every other console read, so it belongs in `private`; the
            // census simply was not moved with it, which left this guard red for every later run.
            // 2026-11-18: +1 more, private — `POST /api/v1/team/members/:id/reissue` (9542e7b).
            // 2026-11-21: +1 mounted API route, public — `GET|POST /api/public/unsubscribe/:token`
            // (kanban B214, the email opt-out page). The token in the path is the credential, so it
            // belongs in `public`: 240 mounts, 240 unique, 214 on the API surface, 25 public, 3
            // internal, 186 private, 26 served.
            // 2026-11-21 (cron `default`): +3 mounted API routes, all PRIVATE — the operator's
            // do-not-mail doors (`GET|POST /api/v1/settings/suppressions`,
            // `GET /api/v1/settings/suppressions.csv`, `DELETE /api/v1/settings/suppressions/:id`).
            // They take the tenant from the session, so they belong in `private`: 243 mounts, 243
            // unique, 217 on the API surface, 25 public, 3 internal, 189 private, 26 served.
            // 2026-11-21: +1 more, private — `GET /api/v1/settings/mail-log` (b5664fd, "a workspace
            // can see whether its own mail actually left"). Session-scoped like every other console
            // read, so `private`: 244 mounts, 244 unique, 218 on the API surface, 25 public,
            // 3 internal, 190 private, 26 served. (That commit left this pin behind, so the suite
            // was red at HEAD for every run in between.)
            // 2026-11-22: +2 mounted API routes, one PUBLIC and one PRIVATE — the mail provider's
            // delivery-events receiver `POST /api/v1/webhooks/mailgun/events/:token` (the URL token
            // is the credential, so `public`) and the operator's read of that URL,
            // `GET /api/v1/settings/do-not-mail/webhook` (session-scoped, so `private`). The commit
            // that added them left this pin behind, so the suite was red at HEAD: 246 mounts, 246
            // unique, 220 on the API surface, 26 public, 3 internal, 191 private, 26 served.
            // 2026-11-23 (cron `default`): +3 mounted API routes, all PRIVATE — the operator's
            // invoice ledger (`GET /api/v1/invoices` scoped to the caller's own workspace, plus the
            // `/api/v1/admin/invoices` read+raise pair and `PUT /api/v1/admin/invoices/:id`). Every
            // one takes its tenant from the session and the admin pair is operator-gated, so all
            // three belong in `private`: 249 mounts, 249 unique, 223 on the API surface, 26 public,
            // 3 internal, 194 private, 26 served.
            // 2026-11-24: +1 mounted API route, PRIVATE — `POST /api/v1/auth/erase-data` (the
            // owner's right to erasure, fleet standard §3-§7). It takes both the tenant and the
            // person from the session, so it belongs in `private` (and additionally in the
            // narrower `HUMAN_ONLY_ROUTES`): 250 mounts, 250 unique, 224 on the API surface,
            // 26 public, 3 internal, 195 private, 26 served.
            // 2026-11-25 (kanban t_164fbcc3): +4 mounted API routes, all PRIVATE — the
            // fleet-standard per-account key surface (`GET|POST /api/personal-api-keys`,
            // `DELETE /api/personal-api-keys/:id`, `POST /:id/rotate`, `POST /:id/reveal`). Every
            // arm binds the caller's own tenant from the session (the admin `account_id` arm is
            // `is_admin`-gated), so all four belong in `private`: 254 mounts, 254 unique, 228 on
            // the API surface, 26 public, 3 internal, 199 private, 26 served.
            // 2026-11-25 (kanban t_739722ac): -1 mounted API route, PRIVATE — the uncalled
            // `POST /api/v1/push/workflowswift` was deleted. That commit left this pin behind, so
            // the suite was red at HEAD. 253 mounts, 253 unique, 227 on the API surface,
            // 26 public, 3 internal, 198 private, 26 served.
            // 2026-11-27 (kanban t_20a614c7, card-page vcard): +6 SERVED routes, no API movement —
            // `GET /k|/b|/m|/c|/f|/h/:slug/vcard` (commit 184791c, "Save contact" on a Kinetic card)
            // were mounted on the six shared card prefixes and committed without moving this pin, so
            // the suite was red at HEAD for every run in between. They are public by design (a shared
            // card link is the credential), and they sit OFF the `/api/` surface, so only the served
            // bucket moved: 259 mounts, 259 unique, 227 on the API surface, 26 public, 3 internal,
            // 198 private, 32 served.
            // 2026-11-28 (kanban t_c50db970, found while running the gate for the funnel-address
            // change): +1 mounted API route, PRIVATE — `POST /api/v1/funnels/:id/duplicate` (commit
            // 4131015, "a funnel can be duplicated"). It was committed without moving this pin, so
            // the suite was red at HEAD again. It reads and writes only the caller's own workspace
            // (the source row is scoped by `tenant_id`, a foreign row answers 404), so it belongs in
            // `private`: 260 mounts, 260 unique, 228 on the API surface, 26 public, 3 internal,
            // 199 private, 32 served.
            // 2026-11-28 (kanban t_a5150a75, found while pinning the "no list" arm): +1 mounted API
            // route, PRIVATE — `PUT /api/v1/integrations/coreswift/sync` (commit 5051a05, "the
            // CoreSwift lead-sync switch saves through its own door"). It takes the tenant from the
            // session like every other console write, and it was committed without moving this pin,
            // so the suite was red at HEAD. 261 mounts, 261 unique, 229 on the API surface, 26
            // public, 3 internal, 200 private, 32 served.
            // 2026-11-28 (kanban t_b7ec3e0d, automatic connection): +1 mounted API route, PRIVATE —
            // `POST /api/v1/integrations/coreswift/connect`. Session-scoped like its siblings: it
            // connects only the caller's own workspace and takes no tenant id from the body.
            // 262 mounts, 262 unique, 230 on the API surface, 26 public, 3 internal, 201 private,
            // 32 served.
            // 2026-11-30 (kanban t_a1329c01, payment processor slots): NO movement in this census.
            // The three processor arms (`GET|PUT /api/v1/payment-processors`, `PUT
            // /api/v1/payment-processors/:provider`, `POST /api/v1/payment-processors/:provider/test`)
            // live in that module and are mounted with `.merge()`, and the three receivers
            // (`/api/v1/payment-webhooks/{stripe,nmi,epi}`) with `.nest()`, exactly like the
            // workspaces/private-inbox routers — this count reads `api_router.rs`'s own `.route(..)`
            // literals only. Every one of the six is under `/api/`, so all six are PRIVATE by default
            // (`require_auth`), and the receivers are the only ones named in PUBLIC_ROUTES above.
            // 2026-12-01 (kanban t_4a350c4d, monthly commission cap): +1 mounted API route, PRIVATE —
            // `GET /api/v1/affiliate-payouts/cap/:affiliate_user_id` (the payout form reads the
            // affiliate's current-month cap before recording a payout). It is admin-gated in the
            // handler and sits under `/api/` on no allowlist, so it belongs in `private`: 263 mounts,
            // 263 unique, 231 on the API surface, 26 public, 3 internal, 202 private, 32 served.
            // 2026-12-02 (kanban t_617e957b, endpoint census): −1 mounted API route, PRIVATE —
            // `POST /api/v1/affiliate-conversions` (`track_conversion`) removed: zero callers
            // fleet-wide and a PARTIAL `affiliate_commissions` insert. 262 mounts, 262 unique, 230
            // on the API surface, 26 public, 3 internal, 201 private, 32 served.
            // 2026-12-04 (kanban t_83b97e41, tag→list routing): +1 mounted API route, PRIVATE —
            // `GET|PUT /api/v1/integrations/coreswift/mappings` (one `.route` with two methods).
            // Session-scoped like its sibling `sync` door: it reads and replaces only the caller's
            // own workspace routing document. 263 mounts, 263 unique, 231 on the API surface, 26
            // public, 3 internal, 202 private, 32 served.
            // 2026-12-05 (kanban t_c7844ec9, kinetic palette): +1 mounted API route, PRIVATE —
            // `POST /api/v1/kinetic/cards/:id/palette` (derive + save a readable palette from one
            // base colour, so the editor's scheme model is also an API and an MCP tool). It takes
            // the tenant from the credential and scopes the UPDATE by `tenant_id`, so `private`:
            // 264 mounts, 264 unique, 232 on the API surface, 26 public, 3 internal, 203 private,
            // 32 served.
            // 2026-12-07 (kanban t_5a156c82, F-B outbox + stale-sending reaper): +1 mounted API
            // route, PRIVATE — `GET /api/v1/integrations/coreswift/events` (the console's per-event
            // hand-off log: status, attempt N/5, the destination's own last_error and the optional
            // `limit`). Session-scoped like its siblings and reads only the caller's workspace, so
            // `private`: 265 mounts, 265 unique, 233 on the API surface, 26 public, 3 internal,
            // 204 private, 32 served.
            // 2026-12-07 (kanban t_93d4e854, F-C): +2 mounted API routes, both PRIVATE —
            // `GET /api/v1/integrations/coreswift/contact-fields` (the field mapper's live
            // right-hand column, read with the caller's own BYOK key) and
            // `GET /api/v1/integrations/workflowswift/events` (the WorkflowSwift outbox's
            // per-event state). Both take the tenant from the session and read only the caller's
            // workspace: 267 mounts, 267 unique, 235 on the API surface, 26 public, 3 internal,
            // 206 private, 32 served.
            // 2026-12-07 (kanban t_bf3ee1c2, Stripe Connect affiliate payouts): +6 mounted API
            // routes, all PRIVATE — `POST /api/v1/affiliate-payouts/run`,
            // `POST /api/v1/affiliate-payouts/pay/:affiliate_user_id`,
            // `POST /api/v1/affiliate-payouts/:id/reverse`, `GET|PUT /api/v1/payout-settings`,
            // `GET|POST /api/v1/affiliate/connect`, `POST /api/v1/affiliate/connect/refresh`.
            // The operator four are `is_admin`-gated and the affiliate two take their identity from
            // the session (never a body id), so every one belongs in `private`: 273 mounts, 273
            // unique, 241 on the API surface, 26 public, 3 internal, 212 private, 32 served.
            // 2026-12-08 (kanban t_8d827f42, playbooks): +8 mounted API routes — seven PRIVATE
            // (`/api/v1/playbooks`, `/api/v1/playbooks/ingest-url`, `/api/v1/playbooks/seed`,
            // `/api/v1/playbooks/:id`, `/api/v1/playbooks/:id/enabled`, `/api/v1/playbooks/:id/runs`,
            // `/api/v1/playbook-events`) and one PUBLIC (`/api/public/playbook-events/:token`, the
            // page/checkout owner's ingest door: the signed token in the path names exactly one
            // workspace, and the handler writes one inbox row and answers 202). The private seven all
            // take the tenant from the credential. 281 mounts, 281 unique, 249 on the API surface,
            // 27 public, 3 internal, 219 private, 32 served.
            // 2026-12-09 (kanban t_25c4a0d0, the account address): +4 mounted API routes — three
            // PRIVATE (`GET /api/v1/kinetic/address`, `GET /api/v1/kinetic/subdomain/availability`,
            // `POST /api/v1/kinetic/custom-domain/verify`: every one takes the workspace from the
            // credential) and one PUBLIC (`GET /api/v1/public/address-token`, the custom-domain
            // verifier's own token, which answers only on a hostname that already claims a
            // workspace). 285 mounts, 285 unique, 253 on the API surface, 28 public, 3 internal,
            // 222 private, 32 served.
            // 2026-12-11 (kanban t_78c342b5, mini-page gates): +1 mounted API route — PUBLIC
            // (`POST /api/v1/funnels/:id/gate`, the anonymous viewer's consent/age decision on a
            // mini page; the row's current configuration is the only thing that can be confirmed
            // and the decision is recorded as evidence). The password half is a SERVED surface
            // (`POST /funnel/:slug/unlock`), so it moves no API count. RE-MEASURED from the router
            // on the same run (the retired /f/ and /h/ prefixes in 229ecae had left this tuple
            // stale and `cargo test` red on HEAD): 280 mounts, 280 unique, 255 on the API surface,
            // 29 public, 3 internal, 223 private, 25 served.
            // 2026-12-11 (kanban t_e669b079, destination picker): +1 mounted API route, PRIVATE —
            // `GET /api/v1/kinetic/destinations` (the pages a CTA button can point at, each URL on
            // the caller's OWN address). It takes the workspace from the credential and reads only
            // that workspace's cards and mini pages, so `private`: 281 mounts, 281 unique, 256 on
            // the API surface, 29 public, 3 internal, 224 private, 25 served.
            // 2026-12-12 (kanban t_ef7052c9, the two-book affiliate ledger): +2 mounted API routes,
            // both PRIVATE — `GET /api/v1/affiliate/ledger` (the signed-in affiliate's own two
            // books) and `GET /api/v1/admin/affiliate-ledger` (the operator's, admin-gated). Each
            // takes its identity from the session or the admin flag, never from a body argument.
            // 2026-12-12 (kanban t_b89dfb6b, the kinetic builder): +3 mounted API routes — two
            // PRIVATE (`GET /api/v1/kinetic/block-palette` and `POST /api/v1/kinetic/block-images`:
            // the palette read and the ONE upload route, whose `&of=` arm stores a smaller width of
            // an image the caller already owns; both scoped by the caller's own workspace) and one
            // PUBLIC (`GET /api/v1/public/block-image/:id`, the `<img src>` on a public card page:
            // an unguessable uuid and a picture its owner published).
            // 2026-12-12 (kanban t_15c98d09, the affiliate STATUS receiver): +1 mounted API route,
            // PUBLIC — `POST /api/internal/events/user-upgraded`, the signed upgrade event
            // MissedCall Respondr and ADASwift already send. Its credential is the HMAC over the raw
            // body (not a session, not `x-internal-key`), so it belongs in `public` and nowhere near
            // `INTERNAL_ROUTES`: 287 mounts, 287 unique, 262 on the API surface, 31 public,
            // 3 internal, 228 private, 25 served.
            // 2026-12-12 (affiliate application desk): +5 mounted API routes, all PRIVATE —
            // `GET /api/v1/admin/affiliates` (the programme-wide roster + applications, admin-gated),
            // `POST /api/v1/admin/affiliates/:id/approve`, `POST /api/v1/admin/affiliates/:id/reject`,
            // `POST /api/v1/admin/affiliates/:id/retry-sync`, and
            // `GET|PUT /api/v1/admin/affiliate-sync-settings`. Every verb is a console action behind
            // `auth.is_admin` (and the `/api/v1/admin/affiliate` prefix is already closed to keys by
            // the money boundary), so all five belong in `private`: 292 mounts, 292 unique, 267 on
            // the API surface, 31 public, 3 internal, 233 private, 25 served.
            // 2026-12-12 (kanban t_7addc695, built-in GDPR): +1 mounted API route, PUBLIC —
            // `GET|POST /api/public/consent/withdraw/:token` (the one-click marketing-consent
            // withdrawal; the HMAC token is the credential). The four private consent-ledger /
            // per-person / retention routes are mounted with `.merge()` in gdpr::router(), so they
            // move no census count. 293 mounts, 293 unique, 268 on the API surface, 32 public,
            // 3 internal, 233 private, 25 served.
            // 2026-12-12 (kanban t_e76597e1, affiliate attribution window): +1 mounted API route,
            // PRIVATE — `GET|PUT /api/v1/admin/affiliate-attribution-settings` (the operator edits
            // the programme-wide attribution window; both verbs are admin-gated like the sibling
            // sync-settings door): 294 mounts, 294 unique, 269 on the API surface, 32 public,
            // 3 internal, 234 private, 25 served.
            // 2026-12-12 (kanban t_c2b6713d, per-page SEO): +1 mounted API route, PRIVATE —
            // `GET /api/v1/kinetic/cards/availability` (the page editor's live address check; the
            // tenant is the caller's and the check normalises the SAME way the card save does).
            // Note: the affiliate-report routes (kanban t_84ee1817) landed without a census bump,
            // so this tuple absorbs their +3 private mounts too — the number below is RE-MEASURED
            // from the router, not derived.
            // 298 mounts, 298 unique, 273 on the API surface, 32 public, 3 internal, 238 private,
            // 25 served.
            // 2026-12-14 (kanban t_3b0c3ad3, affiliate product request/approval): +4 mounted API
            // routes, all PRIVATE — `GET|PUT /api/v1/admin/affiliate-product-approval-settings`
            // (the operator flips auto-approve vs manual), `GET /api/v1/admin/affiliate-product-requests`
            // (the request desk), `POST .../:id/approve` and `POST .../:id/reject`. Every verb is a
            // console action behind `auth.is_admin` on the `/api/v1/admin/affiliate` prefix, so all
            // four belong in `private`: 302 mounts, 302 unique, 277 on the API surface, 32 public,
            // 3 internal, 242 private, 25 served.
            // 2026-12-15 (kanban t_f593586c, the account-level Legal Library): +2 mounted routes —
            // one SERVED (`GET /legal/:slug`, the one shared legal page per doc kind, outside the
            // `/api/` boundary like the card/funnel pages) and one PRIVATE
            // (`GET|PUT /api/v1/legal-library`, the store-once library the tenant's session reads and
            // writes). The public/internal buckets did NOT move. 304 mounts, 304 unique, 278 on the
            // API surface, 32 public, 3 internal, 243 private, 26 served.
            // 2026-12-16 (kanban t_08f6049c, the account MEDIA library → Cloudflare R2): +2 mounted
            // routes, both PRIVATE — `GET|POST /api/v1/media` and `GET|DELETE /api/v1/media/:id`.
            // Each takes its tenant from the session (no id in the body/path to spoof), so both
            // belong in `private`. 306 mounts, 306 unique, 280 on the API surface, 32 public,
            // 3 internal, 245 private, 26 served.
            // 2026-12-30 (view-switch toggle, commit 863e458): +3 mounted routes — one PRIVATE API
            // route (`GET|POST /api/view-switch/state|mode|nav`, the My Workspace / Admin toggle's
            // endpoints, auth-gated like the rest of the private API surface) and two SERVED asset
            // routes (`/api/view-switch/assets/view-switch.js` + `.css`, the sidebar widget).
            // 309 mounts, 309 unique, 281 on the API surface, 32 public, 3 internal, 246 private,
            // 28 served.
            // 2026-12-30 (username model, David): +3 mounted routes — one PUBLIC API route
            // (`GET /api/v1/public/username-availability`, the signup form's live username check;
            // no tenant data, same validator as the save), one PRIVATE API route
            // (`GET|PUT /api/v1/kinetic/home-card`, the home-card setting — session/API-key scoped)
            // and one SERVED route (`/u/:username/:slug`, the canonical nested card address the
            // kntcrd.com vhost rewrites to). 312 mounts, 312 unique, 283 on the API surface,
            // 33 public, 3 internal, 247 private, 29 served.
            // 2026-12-30 (kanban t_94bee226, the auto-generated link-preview picture): +1 mounted
            // route, PUBLIC — `GET /api/v1/public/card-preview/:slug`, the 1200x630 og:image a
            // card with no picture of its own gets. Public for the same reason block-image is (a
            // social crawler carries no credential); the workspace is named by `?t=` because a slug
            // is unique per workspace only. 313 mounts, 313 unique, 284 on the API surface,
            // 34 public, 3 internal, 247 private, 29 served.
            // 2026-12-30 (kanban t_daeba2df, the Colours panel + nested card sub-paths): +6 mounts.
            // Two PRIVATE API routes — `GET|PUT /api/v1/kinetic/brand-palette` (the workspace's
            // brand colours, session/API-key scoped) and `POST /api/v1/kinetic/palette-fill`
            // ("Fill every part", scoped) — and four SERVED routes on the nested card address:
            // `/u/:username/:slug/vcard`, `/u/:username/:slug/reward` (GET|POST) and
            // `/u/:username/:slug/lead`, `/u/:username/:slug/unlock` (the card's own sub-paths
            // from kntcrd.com/<username>/<slug>/<subpath>). 319 mounts, 319 unique, 286 on the API
            // surface, 34 public, 3 internal, 249 private, 33 served.
            // 2026-12-31 (landing pages, templates and prospect demos): +15 mounted routes. 14 are
            // PRIVATE API routes (5 `/landing-pages`, 2 `/page-templates`, 7 `/admin/...`), and one is
            // SERVED: `GET /funnel/_demo/:token`, whose unguessable token is the credential.
            // 2027-01-01 (kanban t_d6c7cf6b, ConsentLayer sender checks): +1 mounted API route,
            // PRIVATE — `GET /api/v1/settings/consent-checks` (the workspace's own shadow check
            // log, read on the Do not mail screen). Session-scoped like the do-not-mail list.
            // 2027-01-01 (kanban t_c491ba07, Kinetic 2 template editor): +1 mounted API route,
            // PRIVATE — `POST /api/kinetic/cards` (create a Kinetic 2 card from a catalogue
            // template; the console's template picker on /app#kinetic2 calls it). Session/API-key
            // scoped: the handler reads the same editor the crate's own /api/kinetic routes do.
            // 2027-01-02 (kanban t_379d76d6 leftover, found while running the gate for t_69fa658b):
            // −1 mounted API route, PRIVATE — `GET|PUT /api/v1/admin/site` (the inert stub) was
            // deleted. That commit did not move this pin, so the suite was red at HEAD:
            // 335 mounts, 335 unique, 301 on the API surface, 34 public, 3 internal, 264 private,
            // 34 served.
            (335, 335, 301, 34, 3, 264, 34),
            "the census in the module docs no longer matches the router"
        );
    }

    /// Neither list has duplicates — a copy-paste mistake here is invisible in production but makes
    /// the parity tests above meaningless.
    #[test]
    fn allowlists_are_unique() {
        for (name, list) in [
            ("PUBLIC_ROUTES", PUBLIC_ROUTES),
            ("INTERNAL_ROUTES", INTERNAL_ROUTES),
        ] {
            let mut sorted: Vec<&str> = list.to_vec();
            sorted.sort_unstable();
            let before = sorted.len();
            sorted.dedup();
            assert_eq!(before, sorted.len(), "duplicate entry in {name}");
        }
    }

    /// Every /api route is classified exactly once: public XOR internal XOR private. A route that
    /// is both would be a contradiction the middleware order silently resolves; a route in neither
    /// list is kept so only if its author intended it — this test just proves the two lists never
    /// overlap and that every entry lives on the API surface.
    #[test]
    fn the_two_lists_are_disjoint_and_api_only() {
        for p in PUBLIC_ROUTES {
            assert!(
                is_api_path(p),
                "{p} is on the public list but off the API surface"
            );
            assert!(
                !is_internal_route(p),
                "{p} is on BOTH lists — the internal key would be demanded of a public caller"
            );
        }
        for p in INTERNAL_ROUTES {
            assert!(
                is_api_path(p),
                "{p} is on the internal list but off the API surface"
            );
            assert!(!is_public_route(p), "{p} is on both lists");
        }
    }

    /// Tenant data surfaces and the operator prefix must stay private. These are the routes whose
    /// exposure to an anonymous caller is the whole reason a credential boundary exists, so they
    /// get an explicit negative control rather than relying on the absence of an allowlist entry.
    #[test]
    fn tenant_and_operator_surfaces_are_not_public() {
        for p in [
            "/api/v1/tenants",
            "/api/v1/campaigns",
            "/api/v1/campaigns/0a1b2c3d",
            "/api/v1/leads",
            "/api/v1/bulk/leads",
            "/api/v1/tags",
            "/api/v1/tag-groups",
            "/api/v1/affiliates",
            "/api/v1/affiliate/dashboard",
            "/api/v1/affiliate-payouts",
            "/api/v1/affiliate-payouts/run",
            "/api/v1/payout-settings",
            "/api/v1/affiliate/connect",
            "/api/v1/settings",
            "/api/v1/settings/branding/logo",
            "/api/v1/dashboard",
            "/api/v1/analytics/overview",
            "/api/v1/auth/me",
            "/api/v1/auth/profile",
            "/api/v1/ocr/scans",
            "/api/v1/portfolio-companies",
            "/api/v1/provider-keys",
            // Payment credentials are an administrator surface, and its write door is private: the
            // three processor slots and their test/save arms all take the tenant from the session.
            "/api/v1/payment-processors",
            "/api/v1/web-to-lead/configs",
            // the embed-code generator and checkout/create are the caller's OWN tenant actions
            // (kanban t_34987283): both handlers take a hard `AuthUser`, both answered 401 to an
            // anonymous probe, so neither may sit on the public list. These two pins are the
            // negative control for that removal — re-adding either entry turns this test red.
            "/api/v1/web-to-lead/configs/0a1b2c3d/embed",
            "/api/v1/checkout/create",
            "/api/v1/checkout/sessions",
            "/api/v1/available-providers",
            // operator surface
            "/api/v1/admin",
            "/api/v1/admin/plans",
            "/api/v1/admin/tenants",
            "/api/v1/admin/email-config",
            // internal, but reached with the shared key and not anonymously
            "/api/v1/internal/portfolio-sync",
            "/api/v1/internal/affiliate/upgrade-event",
            "/api/v1/internal/affiliate/apply-rate-bands",
            // a NEW route under the old blanket prefix must be private, not a bypass
            "/api/v1/internal/something-new",
        ] {
            assert!(!is_public_route(p), "{p} must be private by default");
        }
    }

    /// The other side: the surfaces the app's own signup flow, the anonymous visitor and the
    /// webhook senders need must stay reachable with no credential. A blanket gate is the failure
    /// mode this list exists to stop — it would take down signup and every public card page.
    #[test]
    fn public_surfaces_stay_public() {
        for p in [
            "/api/health",
            "/api/v1/health",
            "/api/v1/auth/register",
            "/api/v1/auth/signup",
            "/api/v1/auth/login",
            "/api/v1/auth/forgot-password",
            "/api/v1/auth/reset-password",
            // the customer opens this from the NEW mailbox with no session at all
            "/api/v1/auth/email-change/confirm",
            "/api/v1/seo/sitemap.xml",
            "/api/v1/seo/inject",
            // the public pricing page is read by a visitor with no session
            "/api/v1/public/plans",
            "/api/v1/web-to-lead",
            "/api/v1/checkout/session/abc123",
            "/api/v1/kinetic/cards/0a1b2c3d/gate",
            "/api/v1/webhooks/conversion",
            "/api/v1/webhooks/stripe",
            // A payment processor cannot present a session token; its receiver is authenticated by
            // the signature over the raw body (kanban t_a1329c01).
            "/api/v1/payment-webhooks/stripe",
            "/api/v1/payment-webhooks/nmi",
            "/api/v1/payment-webhooks/epi",
            // a profile picture has to render in an `<img>`, which cannot carry a bearer token
            "/api/v1/auth/avatar/abc123",
            // ...and a mail client has no session at all, so a TENANT LOGO cannot be gated either
            "/api/v1/branding/logo/0a1b2c3d",
        ] {
            assert!(is_public_route(p), "{p} must stay reachable anonymously");
        }
        // ...but the UPLOAD twin is an authenticated write and must NOT be public, and the read
        // template must not swallow a sibling path under the same prefix.
        assert!(!is_public_route("/api/v1/auth/avatar"));
        assert!(!is_public_route("/api/v1/auth/avatar/abc/extra"));
        // A QR image is an `<img src>` like the avatar: the two READs are public, every write and
        // every other spelling is not (cron 2026-10-21).
        assert!(is_public_route("/api/v1/kinetic/qr/abc/png"));
        assert!(is_public_route("/api/v1/kinetic/qr/abc/svg"));
        assert!(!is_public_route("/api/v1/kinetic/qr"));
        assert!(!is_public_route("/api/v1/kinetic/qr/abc/extra"));
        assert!(!is_public_route("/api/v1/kinetic/qr/abc/png/x"));
        assert!(!is_public_route("/api/v1/auth/avatars/x"));
        // the REQUEST half of the address change writes the caller's own row and takes a session;
        // only the mailed-token confirmation may be anonymous
        assert!(!is_public_route("/api/v1/auth/email-change"));
        assert!(!is_public_route("/api/v1/auth/email-change/confirm/extra"));
        // the branding upload/remove twin, the collection path, and every longer shape stay private
        assert!(!is_public_route("/api/v1/settings/branding/logo"));
        assert!(!is_public_route("/api/v1/branding/logo"));
        assert!(!is_public_route("/api/v1/branding/logo/abc/extra"));
        assert!(!is_public_route("/api/v1/branding/logos/x"));
    }

    /// The internal surface is reachable ONLY with the shared key, so it must never be on the
    /// public list, and its templates must be matched exactly.
    #[test]
    fn internal_routes_are_named_and_not_public() {
        for p in [
            "/api/v1/internal/portfolio-sync",
            "/api/v1/internal/affiliate/upgrade-event",
            "/api/v1/internal/affiliate/apply-rate-bands",
        ] {
            assert!(is_internal_route(p), "{p} must be an internal route");
            assert!(!is_public_route(p), "{p} must not be anonymous");
        }
        // ...but a sibling under the prefix that nobody named is an ordinary private route.
        assert!(!is_internal_route("/api/v1/internal/affiliate/nope"));
        assert!(!is_internal_route(
            "/api/v1/internal/affiliate/apply-rate-bands/extra"
        ));
    }

    /// Segment matching, not string prefixing — the exact defect this module fixes: a
    /// `starts_with` arm let ANY sibling under the checkout-session prefix answer anonymously.
    #[test]
    fn matching_is_segment_exact() {
        assert!(matches_template(
            "/api/v1/checkout/session/:id",
            "/api/v1/checkout/session/abc"
        ));
        assert!(!matches_template(
            "/api/v1/checkout/session/:id",
            "/api/v1/checkout/session/abc/refund"
        ));
        assert!(!matches_template(
            "/api/v1/checkout/session/:id",
            "/api/v1/checkout/session"
        ));
        assert!(matches_template(
            "/api/v1/web-to-lead",
            "/api/v1/web-to-lead"
        ));
        assert!(!matches_template(
            "/api/v1/web-to-lead",
            "/api/v1/web-to-lead/configs"
        ));
        assert!(!matches_template(
            "/api/v1/web-to-lead",
            "/api/v1/web-to-leadX"
        ));
        // Matcher coverage only — the 4-segment embed template is deliberately NOT on
        // PUBLIC_ROUTES any more (kanban t_34987283; pinned private by
        // `tenant_and_operator_surfaces_are_not_public`). It stays here because a `:param`
        // template must still refuse a longer sibling whatever list it lives in.
        assert!(matches_template(
            "/api/v1/web-to-lead/configs/:id/embed",
            "/api/v1/web-to-lead/configs/7/embed"
        ));
        assert!(!matches_template(
            "/api/v1/web-to-lead/configs/:id/embed",
            "/api/v1/web-to-lead/configs/7/embed/x"
        ));
        assert!(matches_template("/api/v1/plans", "/api/v1/plans"));
        assert!(!matches_template("/api/v1/plans", "/api/v1/plans/extra"));
        assert!(!matches_template("/api/v1/plans", "/api/v1/plays"));
        // a `:param` never matches an empty segment
        assert!(!matches_template("/api/v1/play/:id", "/api/v1/play/"));
    }

    /// The served surfaces are outside the API boundary by construction. This pins the boundary
    /// itself so a change to `is_api_path` cannot silently pull the SSR pages into (or drop the
    /// API out of) the credential gate.
    #[test]
    fn served_surfaces_are_outside_the_api_boundary() {
        for p in [
            "/",
            "/robots.txt",
            "/admin/plans",
            "/k/some-slug",
            "/b/some-slug",
            "/funnel/some-slug",
            "/legal/privacy",
            "/k/some-slug/lead",
            "/k/some-slug/unlock",
            "/card/0a1b2c3d/track",
        ] {
            assert!(!is_api_path(p), "{p} is a served surface, not an API path");
            assert!(!is_public_route(p));
        }
        assert!(is_api_path("/api/v1/health"));
    }
}
