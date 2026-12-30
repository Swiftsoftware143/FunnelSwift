// `adaswift_provision` (stub handlers for the ADASwift push family) was DELETED here on
// 2026-09-25 — kanban t_0a6a93f1. Every one of its four functions either fabricated a success
// reply while writing nothing, or only wrote a log line. See api_router.rs for the per-leg reason.
pub mod account_export;
pub mod admin_handler;
pub mod affiliate_application_handler;
pub mod affiliate_commission_handler;
pub mod affiliate_connect_handler;
pub mod affiliate_event_handler;
pub mod affiliate_handler;
pub mod affiliate_lead_handler;
pub mod affiliate_ledger_handler;
pub mod affiliate_onboarding_handler;
pub mod affiliate_payout_handler;
pub mod affiliate_portal_handler;
pub mod affiliate_product_handler;
pub mod affiliate_rate_band_handler;
pub mod affiliate_referral_handler;
pub mod affiliate_report_handler;
pub mod affiliate_tracking_handler;
pub mod api_keys;
pub mod block_image_handler;
// Per-tenant email branding: the logo upload/remove/serve arms (kanban t_c06a32eb).
pub mod branding_handler;
pub mod bulk_handler;
pub mod campaigns_handler;
pub mod card_analytics_handler;
// The auto-generated link-preview picture a card with no image of its own gets (t_94bee226).
pub mod card_preview_handler;
pub mod checkout_handler;
pub mod coreswift_integration_handler;
pub mod coreswift_push;
pub mod cross_app_webhook_handler;
pub mod dashboard_handler;
// What a CTA button can point at: the caller's own pages, on the caller's own address
// (kanban t_e669b079). One endpoint so the editor has one list and never invents a shared-host URL.
pub mod destinations_handler;
pub mod email_template_handler;
pub mod funnel_handler;
pub mod incentiveswift_handler;
pub mod insight_handler;
// RETIRED (kanban t_0aaf0bc5): `pub mod integration_target_handler;` — a second route family
// over the same `target_software` table as routing_handler, 0 rows, no dispatcher. See migration 088.
pub mod kinetic_handler;
pub mod lead_handler;
// The ONE legal resolver + the account-level Legal Library (fleet standard 2026-12-15): store
// once, inherit, per-item override, pop-up at point of use, one shared page per doc kind.
pub mod legal_library;
// The account MEDIA library → Cloudflare R2 (David 2026-12-16): upload/list/serve/delete, bytes in
// the bucket, metadata on the row.
pub mod linkedin;
pub mod media_library;
// RETIRED (2026-11-10): `pub mod linkedin_auth_handler;` — three routes that stored nothing while
// answering success (see the note at their old mount point in `api_router`). `linkedin_auths`
// (migration 009) is left in place: dropping an applied table is a migration decision, and it is
// empty, so it can be filled by a real OAuth integration later without a schema change.
// The mobile app's "notify me" capture (kanban: the /download-app page's dead iOS CTA). PUBLIC by
// design — see its module docs and `auth::route_policy::PUBLIC_ROUTES`.
pub mod mobile_notify_handler;
pub mod ocr;
// The operator's invoice ledger (migration 140, 2026-11-23). With no payment provider on this
// install, a plan request is the buying path; this is the RECORD of what a customer owes and has
// paid, so a workspace that asks to buy can be billed today with no card and no key.
pub mod invoice_handler;
pub mod plan_handler;
pub mod playbook_handler;
// A workspace ASKS to be moved onto a paid plan when the install has no payment provider
// (migration 112). The row is the record both sides read.
pub mod plan_request_handler;
pub mod platform_settings_handler;
// RETIRED (kanban t_dc418458): `pub mod plan_tag_handler;` — the only reader of
// `plan_tag_mappings` (0 rows, no consumer) was its own list/sync CRUD. Both routes, the handler
// and the table were retired together; see the RETIRED note in `src/api_router.rs`.
pub mod portfolio_handler;
pub mod portfolio_sync_handler;
pub mod product_category_handler;
pub mod provider_keys_handler;
pub mod public_signup_handler;
pub mod qr_handler;
pub mod respondr_handler;
pub mod reward_handler;
// RETIRED (kanban t_0aaf0bc5): `pub mod routing_handler;` — CRUD for the `target_software` table
// whose only live field (`api_key`) for the IncentiveSwift hand-off moved to `provider_keys`.
pub mod seo_handler;
pub mod settings_handler;
pub mod site_handler;
pub mod site_settings_handler;
pub mod support_request_handler;
pub mod tag_group_handler;
pub mod tag_handler;
pub mod tag_rule_handler;
pub mod team_handler;
pub mod template_gating_handler;
pub mod tenant_handler;
pub mod theme_endpoint;
pub mod web_to_lead_handler;
pub mod webhook_handler;
pub mod workflowswift_push;
