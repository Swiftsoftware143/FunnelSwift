//! The ONE place a commission rate is decided.
//!
//! Until 2026-09-29 there was no such place. A rate could sit on a plan, on a product (twice), on an
//! affiliate, on a tier, on a link and inside a `plan_tag_mappings` jsonb blob, and **nothing decided
//! which one applied**. The only lookup that existed anywhere read the *plan* rate with a hardcoded
//! `unwrap_or(20.0)` (`handlers/affiliate_portal_handler.rs`), and the commission rows themselves were
//! written with `amount` hardcoded to `0` (`tag_logic.rs`). So a sale could not produce a correct
//! number even when every rate was filled in properly.
//!
//! # The rule
//!
//! Highest wins, first match returns:
//!
//! 1. `affiliates.override_commission_rate` — a deliberate, per-person override. David's words:
//!    *"override a particular affiliate a higher commission on top of whatever they're getting."*
//!    This is why it sits above everything: it is the one rate a human set on purpose for this person.
//! 2. `affiliate_product_groups.commission_rate` — one rate covering the products that were grouped as
//!    "the same" (*"do an overall by selecting which products are the same"*). It can never speak for a
//!    PLAN-DERIVED product: such a product has no rate of its own — the plan's is its rate (rule 6, read
//!    through the mirror column in rule 3) — so no group may contain one, enforced by migration 089 and
//!    by both writers of `affiliate_products.group_id` (kanban t_db5d07aa). This is why rule 2 can never
//!    win for a row whose `plan_id` is set, and it is what keeps 083's rule from being routed around.
//! 3. `affiliate_products.default_commission_rate` — the product's own rate, the field both admin
//!    consoles edit.
//! 4. `affiliate_products.commission_rate` — the product's legacy rate column. Only reached when the
//!    field the UI writes is NULL, so a legacy row still pays something sensible instead of falling
//!    through to the global default.
//! 5. `affiliates.commission_rate` — the affiliate's own standing rate (what self-signup
//!    writes from their plan).
//! 6. `plans.commission_rate` — the plan's rate, when a product is tied to a plan.
//! 7. [`FALLBACK_RATE`] — the same 20% the old code hardcoded, so behaviour with an empty database is
//!    unchanged from before this module existed.
//!
//! Every outcome carries **which rule produced it** ([`ResolvedRate::source`]) and a sentence a human
//! can read ([`ResolvedRate::explanation`]). That is deliberate: a number nobody can explain is a
//! number nobody can trust, and "why is this affiliate on 25%?" has to be answerable after the fact.
//!
//! # Why every rate is read as `Decimal`
//!
//! The columns are `numeric(14,4)` (migration 164). Rates are decoded straight into
//! `rust_decimal::Decimal` — no `::float8` cast, no `f64` on the money path — so a 3- or 4-decimal
//! rate survives exactly and `commission_for` never sees a float.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

/// Used only when nothing in the chain supplies a rate. Matches the value the pre-existing code
/// hardcoded, so an empty database behaves exactly as it did before this module existed.
pub const FALLBACK_RATE: Decimal = Decimal::from_parts(20, 0, 0, false, 0);

/// The rate that applies to one (product, affiliate) pair, plus where it came from.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ResolvedRate {
    /// The percentage. `12.5` means 12.5%.
    #[serde(with = "rust_decimal::serde::float")]
    pub rate: Decimal,
    /// Machine-readable rule name — stable, for code and tests.
    pub source: &'static str,
    /// One sentence a human can read, e.g. "the affiliate's own override (25%)".
    pub explanation: String,
    pub product_id: Option<Uuid>,
    pub affiliate_id: Option<String>,
    /// Set when the winning rule was a product group, so the UI can link to it.
    pub group_id: Option<Uuid>,
    pub group_name: Option<String>,
    /// Every rule that was considered, in order, with the rate each would have given. This is what
    /// makes "which rule won and what did it beat?" answerable in the admin panel.
    pub considered: Vec<Considered>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Considered {
    pub source: &'static str,
    #[serde(with = "rust_decimal::serde::float_option")]
    pub rate: Option<Decimal>,
    pub detail: Option<String>,
    pub won: bool,
}

/// Resolve the commission rate for a product / affiliate pair.
///
/// Both arguments are optional so a caller can resolve a product alone (to show a product's effective
/// rate in the admin list) or an affiliate alone. Passing neither is legal and returns
/// [`FALLBACK_RATE`].
pub async fn resolve(
    pool: &PgPool,
    product_id: Option<Uuid>,
    affiliate_id: Option<&str>,
) -> ResolvedRate {
    let mut considered: Vec<Considered> = Vec::new();
    let mut group_id: Option<Uuid> = None;
    let mut group_name: Option<String> = None;
    // The affiliate's standing rate, used lower down the chain. Collected in step 1 so the affiliate
    // row is read once, not twice.
    let mut affiliate_standing: Option<Decimal> = None;

    // ── 1. the affiliate's deliberate override ───────────────────────────────────────────────────
    if let Some(aid) = affiliate_id {
        let row: Option<(Option<Decimal>, Option<String>, Option<Decimal>)> = sqlx::query_as(
            "SELECT override_commission_rate, override_note, commission_rate \
             FROM affiliates WHERE id = $1",
        )
        .bind(aid)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);

        if let Some((rate, note, standing)) = row {
            affiliate_standing = standing;
            let won = rate.is_some();
            considered.push(Considered {
                source: "affiliate_override",
                rate,
                detail: note,
                won,
            });
            if let Some(r) = rate {
                return finish(
                    r,
                    "affiliate_override",
                    format!("this affiliate's personal override ({r}%)"),
                    product_id,
                    affiliate_id,
                    group_id,
                    group_name,
                    considered,
                );
            }
        }
    }

    // ── 2–4. the product's own rate, and the group that may override it ──────────────────────────
    // The group arm below can only ever fire for a product whose `plan_id` is NULL: a plan-derived
    // product may not be a member of a group at all (kanban t_db5d07aa, migration 089), so for one of
    // those the group is None and the plan's rate — mirrored into rule 3's column — is what pays.
    let mut product_default: Option<Decimal> = None;
    let mut product_legacy: Option<Decimal> = None;
    let mut plan_id: Option<Uuid> = None;

    if let Some(pid) = product_id {
        let row: Option<(Option<Uuid>, Option<Decimal>, Option<Decimal>, Option<Uuid>)> =
            sqlx::query_as(
                "SELECT group_id, default_commission_rate, commission_rate, plan_id \
                 FROM affiliate_products WHERE id = $1",
            )
            .bind(pid)
            .fetch_optional(pool)
            .await
            .unwrap_or(None);

        if let Some((gid, def, legacy, plan)) = row {
            group_id = gid;
            product_default = def;
            product_legacy = legacy;
            plan_id = plan;
        }

        if let Some(gid) = group_id {
            let grow: Option<(String, Option<Decimal>)> = sqlx::query_as(
                "SELECT name, commission_rate FROM affiliate_product_groups WHERE id = $1",
            )
            .bind(gid)
            .fetch_optional(pool)
            .await
            .unwrap_or(None);

            if let Some((gname, grate)) = grow {
                group_name = Some(gname.clone());
                let won = grate.is_some();
                considered.push(Considered {
                    source: "product_group",
                    rate: grate,
                    detail: Some(gname),
                    won,
                });
                if let Some(r) = grate {
                    return finish(
                        r,
                        "product_group",
                        format!("the rate set for its product group ({r}%)"),
                        product_id,
                        affiliate_id,
                        group_id,
                        group_name,
                        considered,
                    );
                }
            }
        }

        considered.push(Considered {
            source: "product",
            rate: product_default,
            detail: None,
            won: product_default.is_some(),
        });
        if let Some(r) = product_default {
            return finish(
                r,
                "product",
                format!("this product's own rate ({r}%)"),
                product_id,
                affiliate_id,
                group_id,
                group_name,
                considered,
            );
        }

        considered.push(Considered {
            source: "product_legacy",
            rate: product_legacy,
            detail: None,
            won: product_legacy.is_some(),
        });
        if let Some(r) = product_legacy {
            return finish(
                r,
                "product_legacy",
                format!("this product's older rate field ({r}%)"),
                product_id,
                affiliate_id,
                group_id,
                group_name,
                considered,
            );
        }
    }

    // ── 5. the affiliate's own standing rate ─────────────────────────────────────────────────────
    // `affiliates.commission_rate` is what the self-signup writes from the user's plan. It sits BELOW
    // the product and group rates on purpose: a rate set on a specific product is a more precise
    // statement of intent than a general per-person rate, and before this step the column was read by
    // nothing at all — an affiliate's contractual rate had no effect on any payout.
    if let Some(r) = affiliate_standing {
        considered.push(Considered {
            source: "affiliate_rate",
            rate: Some(r),
            detail: None,
            won: true,
        });
        return finish(
            r,
            "affiliate_rate",
            format!("this affiliate's standing rate ({r}%)"),
            product_id,
            affiliate_id,
            group_id,
            group_name,
            considered,
        );
    }

    // ── 6. the plan the product is tied to ───────────────────────────────────────────────────────
    if let Some(plan) = plan_id {
        let prow: Option<(String, Option<Decimal>)> =
            sqlx::query_as("SELECT name, commission_rate FROM plans WHERE id = $1")
                .bind(plan)
                .fetch_optional(pool)
                .await
                .unwrap_or(None);

        if let Some((pname, prate)) = prow {
            considered.push(Considered {
                source: "plan",
                rate: prate,
                detail: Some(pname.clone()),
                won: prate.is_some(),
            });
            if let Some(r) = prate {
                return finish(
                    r,
                    "plan",
                    format!("the {pname} plan's rate ({r}%)"),
                    product_id,
                    affiliate_id,
                    group_id,
                    group_name,
                    considered,
                );
            }
        }
    }

    // ── 7. nothing anywhere ──────────────────────────────────────────────────────────────────────
    considered.push(Considered {
        source: "default",
        rate: Some(FALLBACK_RATE),
        detail: None,
        won: true,
    });
    finish(
        FALLBACK_RATE,
        "default",
        format!("no rate was set anywhere, so the default applies ({FALLBACK_RATE}%)"),
        product_id,
        affiliate_id,
        group_id,
        group_name,
        considered,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish(
    rate: Decimal,
    source: &'static str,
    explanation: String,
    product_id: Option<Uuid>,
    affiliate_id: Option<&str>,
    group_id: Option<Uuid>,
    group_name: Option<String>,
    considered: Vec<Considered>,
) -> ResolvedRate {
    ResolvedRate {
        rate,
        source,
        explanation,
        product_id,
        affiliate_id: affiliate_id.map(str::to_string),
        group_id,
        group_name,
        considered,
    }
}

/// The commission owed on a sale: `base_amount * rate%`, rounded to 4 decimals.
///
/// Everything is `Decimal` end to end, so the result carries no float representation error. It is
/// rounded to 4 decimals to match `affiliate_commissions.amount` (`numeric(14,4)`) — the column's
/// own precision — instead of leaving a `12.344999999999999` that the old `f64` path could produce.
pub fn commission_for(base_amount: Decimal, rate_percent: Decimal) -> Decimal {
    (base_amount * rate_percent / Decimal::ONE_HUNDRED).round_dp(4)
}

/// THE OFFER'S OWN COMMISSION SHAPE (kanban t_ef7052c9).
///
/// `resolve` answers a RATE, and every commission door used to multiply the sale by it. A partner
/// offer can instead be sold on a FLAT amount, so the money a commission door writes is decided here,
/// once, for every door — a flat box in the panel that nothing honoured would be a control that moves
/// no money.
#[derive(Debug, Clone)]
pub struct OfferCommission {
    pub amount: Decimal,
    pub commission_type: String,
    pub currency: String,
    pub hold_days: i32,
    /// `in_house` or `third_party` — the book the commission is read in.
    pub origin: String,
    pub attribution_window_months: Option<i32>,
}

/// The pure decision, split out so it is testable without a database.
pub fn offer_amount(
    base_amount: Decimal,
    rate_percent: Decimal,
    commission_type: &str,
    flat_amount: Option<Decimal>,
) -> Decimal {
    if commission_type == "flat" {
        if let Some(flat) = flat_amount.filter(|a| *a > Decimal::ZERO) {
            return flat.round_dp(4);
        }
    }
    commission_for(base_amount, rate_percent)
}

/// Resolve what one sale on `product_id` actually pays, plus the terms that produced it.
///
/// The terms travel with the money into the commission row's metadata, so a payout can still be
/// explained after the offer has been re-rated, re-classified or retired. Failure to read the offer
/// falls back to the percentage behaviour every caller had before this existed (never a zero credit).
pub async fn offer_commission(
    pool: &PgPool,
    product_id: Option<Uuid>,
    base_amount: Decimal,
    rate: Decimal,
) -> OfferCommission {
    let mut out = OfferCommission {
        amount: commission_for(base_amount, rate),
        commission_type: "percentage".to_string(),
        currency: "USD".to_string(),
        hold_days: 30,
        origin: "in_house".to_string(),
        attribution_window_months: None,
    };
    let Some(pid) = product_id else {
        return out;
    };
    type OfferRow = (
        Option<String>,
        Option<Decimal>,
        Option<String>,
        Option<i32>,
        Option<String>,
        Option<i32>,
    );
    let row: Option<OfferRow> = sqlx::query_as(
        "SELECT commission_type, flat_commission_amount, currency, hold_days, \
                product_origin, attribution_window_months \
           FROM affiliate_products WHERE id = $1",
    )
    .bind(pid)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);
    if let Some((commission_type, flat, currency, hold_days, origin, window)) = row {
        out.commission_type = commission_type.unwrap_or_else(|| "percentage".to_string());
        out.currency = currency.unwrap_or_else(|| "USD".to_string());
        out.hold_days = hold_days.unwrap_or(30);
        out.origin = origin.unwrap_or_else(|| "in_house".to_string());
        out.attribution_window_months = window;
        out.amount = offer_amount(
            base_amount,
            rate,
            &out.commission_type,
            flat.map(|f| f.round_dp(4)),
        );
    }
    out
}

/// Has the per-offer attribution window closed for this referral?
///
/// `window_months` None = lifetime (every row that existed before migration 176), so nothing that
/// pays today stops paying. An unreadable lead is NOT an expiry — a failed read must never silently
/// withhold an affiliate's money.
pub async fn attribution_expired(
    pool: &PgPool,
    lead_id: Option<Uuid>,
    window_months: Option<i32>,
) -> bool {
    let (Some(lead_id), Some(months)) = (lead_id, window_months) else {
        return false;
    };
    if months <= 0 {
        return false;
    }
    let expired: Option<bool> = sqlx::query_scalar(
        "SELECT (created_at + make_interval(months => $2)) < now() FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .bind(months)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    expired.unwrap_or(false)
}

/// The `system_settings` key holding the operator's current attribution-window default
/// (platform-level: the affiliate programme has one operator roster, not one per workspace).
pub const AFFILIATE_ATTRIBUTION_SETTINGS_KEY: &str = "affiliate_attribution";

/// Read the operator's current attribution window. `None` = lifetime (the founders-launch value,
/// and the answer when the setting has never been saved). The value is read at APPROVAL time to
/// snapshot onto the affiliate, and re-read on every commission so a later change applies to
/// future credits without ever rewriting an affiliate's own snapshot.
pub async fn load_attribution_window_months(db: &PgPool) -> Option<i32> {
    let raw: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = $1")
            .bind(AFFILIATE_ATTRIBUTION_SETTINGS_KEY)
            .fetch_optional(db)
            .await
            .ok()
            .flatten();
    raw.and_then(|v| {
        v.get("window_months")
            .and_then(serde_json::Value::as_i64)
            .map(|n| n as i32)
    })
}

/// Persist the operator's attribution-window default. `None` (or 0) = lifetime.
pub async fn save_attribution_window_months(
    db: &PgPool,
    window_months: Option<i32>,
) -> Result<(), sqlx::Error> {
    let value = serde_json::json!({ "window_months": window_months });
    sqlx::query(
        "INSERT INTO system_settings (id, key, value) VALUES ($1, $2, $3)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(AFFILIATE_ATTRIBUTION_SETTINGS_KEY)
    .bind(&value)
    .execute(db)
    .await?;
    Ok(())
}

/// The `system_settings` key holding the affiliate product-request auto-approve toggle
/// (kanban t_3b0c3ad3): `{"auto_approve": bool}`. Platform-level, like the attribution window.
pub const AFFILIATE_PRODUCT_APPROVAL_SETTINGS_KEY: &str = "affiliate_product_approval";

/// Is product selection auto-approved, or held pending for an admin? Absent/never-saved = `true`
/// (auto-approve), so an existing affiliate who picks products keeps today's instant behaviour
/// until the admin flips the toggle to manual.
pub async fn load_product_auto_approve(db: &PgPool) -> bool {
    let raw: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = $1")
            .bind(AFFILIATE_PRODUCT_APPROVAL_SETTINGS_KEY)
            .fetch_optional(db)
            .await
            .ok()
            .flatten();
    raw.and_then(|v| v.get("auto_approve").and_then(serde_json::Value::as_bool))
        .unwrap_or(true)
}

/// Persist the operator's auto-approve toggle.
pub async fn save_product_auto_approve(db: &PgPool, auto_approve: bool) -> Result<(), sqlx::Error> {
    let value = serde_json::json!({ "auto_approve": auto_approve });
    sqlx::query(
        "INSERT INTO system_settings (id, key, value) VALUES ($1, $2, $3)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(AFFILIATE_PRODUCT_APPROVAL_SETTINGS_KEY)
    .bind(&value)
    .execute(db)
    .await?;
    Ok(())
}

/// The JSON shape of a rate/amount for the console. `Decimal` is exact on the money path; this is
/// only for payloads that must keep emitting a JSON *number* — rust_decimal's default serde emits a
/// string — so the console keeps reading the same shape the old `f64` code produced.
pub fn display_f64(d: Decimal) -> f64 {
    d.to_f64().unwrap_or(0.0)
}

/// THE IDENTITY OF THE PURCHASE A COMMISSION IS EARNED ON (2026-12-11).
///
/// Both commission doors must agree on one string for one purchase, or a unique key cannot stop a
/// double credit: the cross-app conversion webhook knows `event_id` and `provider_session_id`, the
/// upgrade-event door may only know `event_id`. Preferring the event id and falling back to the
/// checkout session id gives both doors the same answer for the same purchase.
pub fn purchase_key(payload: &serde_json::Value) -> Option<String> {
    payload
        .get("event_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            payload
                .get("provider_session_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .map(|s| s.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn a_flat_offer_pays_its_flat_amount_not_a_percentage() {
        // 20% of 1000 would be 200; a flat 75 pays 75 whatever the sale was.
        assert_eq!(
            offer_amount(d("1000"), d("20"), "flat", Some(d("75"))),
            d("75")
        );
        // The percentage type is unchanged by a stray flat value.
        assert_eq!(
            offer_amount(d("1000"), d("20"), "percentage", Some(d("75"))),
            d("200")
        );
        // A flat offer with no amount falls back to the percentage, so an unset box never pays 0.
        assert_eq!(offer_amount(d("1000"), d("20"), "flat", None), d("200"));
        assert_eq!(
            offer_amount(d("1000"), d("20"), "flat", Some(d("0"))),
            d("200")
        );
    }

    #[test]
    fn commission_is_exact_decimal_not_float() {
        // 33.33 * 7.5% = 2.49975 -> 2.4998, not a float's 2.49975
        assert_eq!(commission_for(d("33.33"), d("7.5")), d("2.4998"));
        // 123.45 * 17.5% = 21.60375 -> 21.6038
        assert_eq!(commission_for(d("123.45"), d("17.5")), d("21.6038"));
        // a rate of 0 earns nothing — it must not be mistaken for "unset"
        assert_eq!(commission_for(d("500.00"), Decimal::ZERO), Decimal::ZERO);
        // 20% of 100 is exactly 20, not 19.999999
        assert_eq!(commission_for(d("100.00"), d("20")), d("20.0000"));
    }

    #[test]
    fn twelve_point_three_four_five_percent_of_ten_thousand_is_exact() {
        // 12.345% of 10000.00 == 1234.5000 exactly — the 4-decimal rate must not round through f64.
        assert_eq!(commission_for(d("10000.00"), d("12.345")), d("1234.5000"));
    }

    #[test]
    fn a_thousand_row_total_equals_the_sum_of_the_exact_rows() {
        // Each row: 19.99 at 33.33% = 6.662667 -> 6.6627. Summing 1000 of them must not drift the
        // way f64 accumulation does: the total is exactly 1000x one row, to the last decimal.
        let per_row = commission_for(d("19.99"), d("33.33"));
        assert_eq!(per_row, d("6.6627"));
        let summed: Decimal = (0..1000).map(|_| per_row).sum();
        let product = per_row * Decimal::from(1000);
        assert_eq!(summed, product);
        assert_eq!(summed, d("6662.7000"));
    }

    #[test]
    fn the_fallback_matches_the_value_the_old_code_hardcoded() {
        // Guards against someone "tidying" this constant and silently changing what every unrated
        // product pays.
        assert_eq!(FALLBACK_RATE, Decimal::from(20));
    }
}
