use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct AffiliateProduct {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub default_commission_rate: Option<Decimal>,
    pub is_active: bool,
    pub is_third_party: Option<bool>,
    pub url: Option<String>,
    pub category_id: Option<Uuid>,
    pub system_tag_id: Option<Uuid>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateAffiliateProductRequest {
    pub name: String,
    pub description: Option<String>,
    /// EXACT ENTRY (kanban t_72e1fae7): the typed digits, never an f64.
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
    pub default_commission_rate: Option<Decimal>,
    pub category_id: Option<Uuid>,
    pub url: Option<String>,
    pub is_third_party: Option<bool>,
    pub system_tag_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateAffiliateProductRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    /// EXACT ENTRY (kanban t_72e1fae7): the typed digits, never an f64.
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
    pub default_commission_rate: Option<Decimal>,
    pub is_active: Option<bool>,
    pub category_id: Option<Uuid>,
    pub url: Option<String>,
    pub is_third_party: Option<bool>,
    pub system_tag_id: Option<Uuid>,
}
