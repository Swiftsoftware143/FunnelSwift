use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct Plan {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    #[serde(with = "rust_decimal::serde::float")]
    pub price: Decimal,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub annual_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub commission_rate: Option<Decimal>,
    pub side: String,
    pub max_custom_domains: Option<i32>,
    pub max_cards: Option<i32>,
    pub max_qr_codes: Option<i32>,
    pub max_action_buttons: Option<i32>,
    pub max_forms: Option<i32>,
    pub max_leads: Option<i32>,
    pub max_tags: Option<i32>,
    pub max_team_members: Option<i32>,
    pub max_ocr_scans: Option<i32>,
    pub has_webhooks: bool,
    pub has_api: bool,
    pub has_dual_routing: bool,
    pub has_mini_funnels: bool,
    pub has_card_gating: bool,
    pub has_remove_branding: bool,
    pub has_white_label: bool,
    pub has_multi_tenant: bool,
    pub has_analytics: bool,
    pub has_import_export: bool,
    pub billing_cycle: String,
    pub purchase_url: Option<String>,
    pub payment_provider: Option<String>,
    /// Whether this plan is still ON SALE (2026-11-16). The operator retires a plan with
    /// `PUT /api/v1/admin/plans/:id/listing`, which hides it from the anonymous price list; the
    /// customer's Upgrade screen reads THIS list, so without the flag the retired plan kept being
    /// offered to customers and could still be requested (measured live before the fix).
    pub is_active: bool,
    pub features: Option<serde_json::Value>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreatePlanRequest {
    pub name: String,
    pub slug: String,
    /// EXACT ENTRY (kanban t_72e1fae7). A string is the console's box text and a number is read
    /// from its literal; either way `Decimal::from_str` is the only parser, so the plan's price is
    /// the digits the operator typed. More than four decimal places is refused, not rounded.
    #[serde(
        deserialize_with = "crate::exact_decimal::de_decimal",
        serialize_with = "crate::exact_decimal::ser_decimal"
    )]
    pub price: Decimal,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub annual_price: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub commission_rate: Option<Decimal>,
    pub side: Option<String>,
    pub max_custom_domains: Option<i32>,
    pub max_cards: Option<i32>,
    pub max_qr_codes: Option<i32>,
    pub max_action_buttons: Option<i32>,
    pub max_forms: Option<i32>,
    pub max_leads: Option<i32>,
    pub max_tags: Option<i32>,
    pub max_team_members: Option<i32>,
    pub max_ocr_scans: Option<i32>,
    pub has_webhooks: Option<bool>,
    pub has_api: Option<bool>,
    pub has_dual_routing: Option<bool>,
    pub has_mini_funnels: Option<bool>,
    pub has_card_gating: Option<bool>,
    pub has_remove_branding: Option<bool>,
    pub has_white_label: Option<bool>,
    pub has_multi_tenant: Option<bool>,
    pub has_analytics: Option<bool>,
    pub has_import_export: Option<bool>,
    pub billing_cycle: Option<String>,
    pub purchase_url: Option<String>,
    pub payment_provider: Option<String>,
    pub features: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdatePlanRequest {
    pub name: Option<String>,
    pub slug: Option<String>,
    /// EXACT ENTRY (kanban t_72e1fae7) — see `CreatePlanRequest::price`.
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub price: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub annual_price: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::exact_decimal::de_opt_decimal",
        serialize_with = "crate::exact_decimal::ser_opt_decimal"
    )]
    pub commission_rate: Option<Decimal>,
    pub side: Option<String>,
    pub max_custom_domains: Option<i32>,
    pub max_cards: Option<i32>,
    pub max_qr_codes: Option<i32>,
    pub max_action_buttons: Option<i32>,
    pub max_forms: Option<i32>,
    pub max_leads: Option<i32>,
    pub max_tags: Option<i32>,
    pub max_team_members: Option<i32>,
    pub max_ocr_scans: Option<i32>,
    pub has_webhooks: Option<bool>,
    pub has_api: Option<bool>,
    pub has_dual_routing: Option<bool>,
    pub has_mini_funnels: Option<bool>,
    pub has_card_gating: Option<bool>,
    pub has_remove_branding: Option<bool>,
    pub has_white_label: Option<bool>,
    pub has_multi_tenant: Option<bool>,
    pub has_analytics: Option<bool>,
    pub has_import_export: Option<bool>,
    pub billing_cycle: Option<String>,
    pub purchase_url: Option<String>,
    pub payment_provider: Option<String>,
    pub features: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct TenantPlanSubscription {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub plan_id: Uuid,
    pub start_date: NaiveDateTime,
    pub end_date: Option<NaiveDateTime>,
    pub status: String,
    pub created_at: NaiveDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// A 3-decimal rate is the whole point of the numeric(14,4) migration: the model must hold
    /// `12.345` exactly and emit it back as a JSON NUMBER (the console's contract), never truncate
    /// to `12.34` or round to `12.35`.
    #[test]
    fn three_decimal_money_survives_json_round_trip_unchanged() {
        let req = CreatePlanRequest {
            name: "probe".into(),
            slug: "probe".into(),
            price: Decimal::from_str("12.345").unwrap(),
            annual_price: Some(Decimal::from_str("299.9876").unwrap()),
            commission_rate: Some(Decimal::from_str("12.345").unwrap()),
            side: None,
            max_custom_domains: None,
            max_cards: None,
            max_qr_codes: None,
            max_action_buttons: None,
            max_forms: None,
            max_leads: None,
            max_tags: None,
            max_team_members: None,
            max_ocr_scans: None,
            has_webhooks: None,
            has_api: None,
            has_dual_routing: None,
            has_mini_funnels: None,
            has_card_gating: None,
            has_remove_branding: None,
            has_white_label: None,
            has_multi_tenant: None,
            has_analytics: None,
            has_import_export: None,
            billing_cycle: None,
            purchase_url: None,
            payment_provider: None,
            features: None,
        };

        let json = serde_json::to_string(&req).unwrap();

        // The wire shape is a NUMBER (not a string) and the 3-/4-decimal values are emitted
        // verbatim, not rounded to 2 places.
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["price"], serde_json::json!(12.345));
        assert_eq!(parsed["commission_rate"], serde_json::json!(12.345));
        assert_eq!(parsed["annual_price"], serde_json::json!(299.9876));

        let back: CreatePlanRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back.price, Decimal::from_str("12.345").unwrap());
        assert_eq!(back.price.scale(), 3);
        assert_eq!(
            back.commission_rate,
            Some(Decimal::from_str("12.345").unwrap())
        );
        assert_eq!(
            back.annual_price,
            Some(Decimal::from_str("299.9876").unwrap())
        );
    }

    /// kanban t_72e1fae7: the entry box's TEXT is parsed exactly — the price and rate reach the
    /// column as the digits that were typed, and a value the `numeric(14,4)` column cannot hold is
    /// refused with a sentence instead of being rounded on the operator's behalf.
    #[test]
    fn typed_money_text_is_exact_and_too_many_places_is_refused() {
        let body = r#"{"name":"probe","slug":"probe","price":"1234567890.1234",
                       "annual_price":"99.9999","commission_rate":"12.3456"}"#;
        let req: CreatePlanRequest = serde_json::from_str(body).unwrap();
        assert_eq!(req.price, Decimal::from_str("1234567890.1234").unwrap());
        assert_eq!(req.price.scale(), 4);
        assert_eq!(
            req.annual_price,
            Some(Decimal::from_str("99.9999").unwrap())
        );
        assert_eq!(
            req.commission_rate,
            Some(Decimal::from_str("12.3456").unwrap())
        );

        let bad = r#"{"name":"probe","slug":"probe","price":"1.00001"}"#;
        let err = serde_json::from_str::<CreatePlanRequest>(bad).unwrap_err();
        assert!(
            err.to_string().contains("more than 4 decimal places"),
            "{err}"
        );
    }
}
