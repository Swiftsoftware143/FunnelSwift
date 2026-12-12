use chrono::{DateTime, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct Affiliate {
    pub id: String,
    pub tenant_id: Uuid,
    pub name: String,
    pub email: String,
    pub industry: Option<String>,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub commission_rate: Option<Decimal>,
    /// A deliberate per-person override. Distinct from `commission_rate` on purpose: "their standing
    /// rate is 10%" and "they were given 25% as an override" must both stay recoverable. Wins over
    /// every product, group and plan rate.
    #[serde(with = "rust_decimal::serde::float_option")]
    pub override_commission_rate: Option<Decimal>,
    /// Why the override exists, in the admin's own words.
    pub override_note: Option<String>,
    /// Why this affiliate's standing `commission_rate` is what it is, in the operator's own words.
    /// Written by the performance-band recompute (migration 094); NULL until that has run.
    pub rate_reason: Option<String>,
    /// The band that last set the standing rate. NULL when a person set the rate, or before any run.
    pub rate_band_id: Option<Uuid>,
    /// When the recompute last touched the standing rate.
    pub rate_updated_at: Option<DateTime<Utc>>,
    /// The platform user account this affiliate is, when one is linked.
    ///
    /// `affiliate_payouts.affiliate_user_id` is a uuid keyed to THIS column, so without it the
    /// console cannot name the person a payout belongs to. It was selected nowhere — the admin
    /// screen listed affiliates with no way to address them (kanban cron-2026-10-31).
    pub user_id: Option<Uuid>,
    pub tax_docs: Option<serde_json::Value>,
    pub is_active: bool,
    pub is_visible: Option<bool>,
    pub tags: Option<serde_json::Value>,
    /// The front-door state (migration 173): `pending_approval` on application, `active` on
    /// approval, `rejected` with a reason. Existing affiliates read `active`.
    pub approval_status: Option<String>,
    /// The operator's words when they rejected the application.
    pub application_notes: Option<String>,
    /// The user account that approved (or rejected) the application.
    pub reviewed_by: Option<Uuid>,
    /// When the application was approved.
    pub approved_at: Option<DateTime<Utc>>,
    /// The attribution window in force when this affiliate was APPROVED (kanban t_e76597e1).
    /// NULL = lifetime. Snapshot at approval so a later change to the programme never rewrites
    /// this affiliate's history. Applied server-side when a commission is computed.
    pub attribution_window_months: Option<i32>,
    /// How the applicant found FunnelSwift (their account's source of entry).
    pub traffic_source: Option<String>,
    /// Stamps the ONE operator alert per application, so a re-save never re-mails the operator.
    pub application_alert_sent_at: Option<DateTime<Utc>>,
    /// Delivery state of the affiliate's push to the CoreSwift 'Affiliates' list: `synced`,
    /// `not_synced` (with `coreswift_sync_error` holding the reason), or NULL before any sync.
    pub coreswift_sync_status: Option<String>,
    pub coreswift_sync_error: Option<String>,
    pub coreswift_synced_at: Option<DateTime<Utc>>,
    pub coreswift_list_id: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateAffiliateRequest {
    pub name: String,
    pub email: String,
    pub industry: Option<String>,
    /// EXACT ENTRY (kanban t_72e1fae7): the typed text, parsed by `Decimal::from_str`.
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub commission_rate: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub override_commission_rate: Option<Decimal>,
    pub override_note: Option<String>,
    pub tax_docs: Option<serde_json::Value>,
    pub tags: Option<serde_json::Value>,
    pub is_visible: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateAffiliateRequest {
    pub name: Option<String>,
    pub email: Option<String>,
    pub industry: Option<String>,
    /// EXACT ENTRY (kanban t_72e1fae7): the typed text, parsed by `Decimal::from_str`.
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub commission_rate: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub override_commission_rate: Option<Decimal>,
    pub override_note: Option<String>,
    /// Explicitly remove the override. Needed because "send null" and "leave it alone" are the same
    /// JSON (`None`) — without this a raised rate could be set and never taken away.
    pub clear_override: Option<bool>,
    pub tax_docs: Option<serde_json::Value>,
    pub is_active: Option<bool>,
    pub tags: Option<serde_json::Value>,
    pub is_visible: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct AffiliateCommission {
    pub id: Uuid,
    pub affiliate_id: String,
    pub lead_id: Option<Uuid>,
    #[serde(with = "rust_decimal::serde::float")]
    pub amount: Decimal,
    pub status: String,
    pub paid_at: Option<NaiveDateTime>,
    pub created_at: NaiveDateTime,
}
