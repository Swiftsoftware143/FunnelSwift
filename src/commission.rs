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
//! # Why every rate is read as `numeric`, never `::float8`
//!
//! The rate columns are `numeric(14,4)` (migration 164) and `affiliate_commissions.amount` is
//! `numeric(14,4)` as well. A rate is decoded straight into [`Decimal`] — the exact decimal Postgres
//! stores — and [`commission_for`] multiplies in `Decimal` too, so the figure written into the exact
//! column is the exact product. It is rounded to cents only because a cent is the smallest unit this
//! programme pays, and that rounding rule predates the exact columns.
//!
//! Display-only `::float8` casts elsewhere in the app (plan movement, checkout, invoice and product
//! screens) are not this path: they render a figure, they never decide money.

use rust_decimal::{Decimal, RoundingStrategy};
use sqlx::PgPool;
use uuid::Uuid;

/// The same human text the f64 implementation printed: `12.50` shows as `12.5` and `20.00` as `20`,
/// so an explanation sentence an operator already knows does not change.
fn pct(rate: Decimal) -> String {
    rate.normalize().to_string()
}

/// Used only when nothing in the chain supplies a rate. Matches the value the pre-existing code
/// hardcoded, so an empty database behaves exactly as it did before this module existed.
pub const FALLBACK_RATE: Decimal = Decimal::from_parts(20, 0, 0, false, 0);

/// The rate that applies to one (product, affiliate) pair, plus where it came from.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ResolvedRate {
    /// The percentage. `12.5` means 12.5%. Kept a JSON **number** (the console contract) by
    /// serialising the decimal at the float edge; the value itself never passes through f64.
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
    /// Serialised as a JSON number, like every rate this module has ever returned.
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
                    format!("this affiliate's personal override ({}%)", pct(r)),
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
                        format!("the rate set for its product group ({}%)", pct(r)),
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
                format!("this product's own rate ({}%)", pct(r)),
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
                format!("this product's older rate field ({}%)", pct(r)),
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
            format!("this affiliate's standing rate ({}%)", pct(r)),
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
                    format!("the {pname} plan's rate ({}%)", pct(r)),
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
        format!(
            "no rate was set anywhere, so the default applies ({}%)",
            pct(FALLBACK_RATE)
        ),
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

/// The commission owed on a sale: `base_amount * rate%`, rounded to cents.
///
/// Both inputs are exact decimals — a `numeric(14,4)` sale amount and a `numeric(14,4)` rate — and
/// the multiplication happens in `Decimal`, so no binary-float error can appear before the figure is
/// stored in `affiliate_commissions.amount` (`numeric(14,4)`). The result is rounded to cents with
/// half-away-from-zero, the same rule the f64 implementation used, because a cent is the smallest
/// unit this programme pays and changing the granularity would change what the console shows for
/// every existing row. Overflow (a nonsensically large product) earns zero rather than trapping.
pub fn commission_for(base_amount: Decimal, rate_percent: Decimal) -> Decimal {
    const ONE_HUNDRED: Decimal = Decimal::from_parts(100, 0, 0, false, 0);
    base_amount
        .checked_mul(rate_percent)
        .and_then(|product| product.checked_div(ONE_HUNDRED))
        .map(|raw| raw.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero))
        .unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decimal from an exact string — the test input never passes through f64.
    fn d(s: &str) -> Decimal {
        Decimal::from_str_exact(s).unwrap()
    }

    fn resolved(rate: Decimal) -> ResolvedRate {
        ResolvedRate {
            rate,
            source: "default",
            explanation: String::new(),
            product_id: None,
            affiliate_id: None,
            group_id: None,
            group_name: None,
            considered: Vec::new(),
        }
    }

    #[test]
    fn commission_is_rounded_to_cents() {
        // 33.33 * 7.5% = 2.49975 -> 2.50, not 2.49975
        assert_eq!(
            commission_for(d("33.33"), d("7.5")),
            d("2.50"),
            "33.33 at 7.5% must round to 2.50"
        );
        // 123.45 * 17.5% = 21.60375 -> 21.60
        assert_eq!(commission_for(d("123.45"), d("17.5")), d("21.60"));
        // a rate of 0 earns nothing — it must not be mistaken for "unset"
        assert_eq!(commission_for(d("500.00"), d("0")), d("0"));
        // 20% of 100 is exactly 20, not 19.999999
        assert_eq!(commission_for(d("100.00"), d("20")), d("20"));
        // half a cent rounds away from zero, the rule the f64 `round()` used
        assert_eq!(commission_for(d("1.00"), d("0.5")), d("0.01"));
    }

    #[test]
    fn a_three_decimal_rate_is_exact() {
        // The card's proof: 12.345% of 10000.00 is 1234.5 to every digit — no 1234.4999999999998.
        assert_eq!(
            commission_for(d("10000.00"), d("12.345")),
            d("1234.5000"),
            "12.345% of 10000.00 must be exactly 1234.5000"
        );
        // The unrounded product is exact too, so a caller that needs sub-cent detail can have it.
        let raw = d("10000.0000") * d("12.3450") / d("100");
        assert_eq!(raw, d("1234.50000000"));
        // A four-decimal rate (the width migration 164 allows) is exact as well.
        assert_eq!(commission_for(d("10000.00"), d("12.3456")), d("1234.56"));
    }

    #[test]
    fn a_thousand_row_sum_equals_the_sum_of_the_exact_per_row_amounts() {
        // The reference is computed in integers, independent of Decimal and of the function under
        // test. Base is whole cents B; rate is thousandths of a percent R. The exact commission in
        // dollars is B*R / 10_000_000, so in cents it is B*R / 100_000, rounded half away from zero
        // for a positive value: (B*R + 50_000) / 100_000 with integer division.
        let mut exact_cents: i128 = 0;
        let mut decimal_total = Decimal::ZERO;
        // What the old f64 path would have accumulated: per-row floats summed, the drift the exact
        // column used to inherit.
        let mut float_total = 0.0f64;

        for i in 0..1000i64 {
            let base_cents = 1_000 + (i * 7_919) % 989_000; // 10.00 .. 9 899.99 (varies in the cents)
            let rate_milli = 250 + (i * 613) % 3_000; // 0.250% .. 3.249%, varied to the thousandth
            let base = Decimal::from(base_cents) / Decimal::from(100);
            let rate = Decimal::from(rate_milli) / Decimal::from(1_000);

            let amount = commission_for(base, rate);
            decimal_total += amount;
            float_total += ((base_cents as f64 / 100.0) * (rate_milli as f64 / 1_000.0) / 100.0
                * 100.0)
                .round()
                / 100.0;

            let n = base_cents as i128 * rate_milli as i128;
            exact_cents += (n + 50_000) / 100_000;
        }

        let exact_total = Decimal::from(exact_cents) / Decimal::from(100);
        assert_eq!(
            decimal_total, exact_total,
            "the Decimal sum of 1000 rows must equal the exact per-row total"
        );

        // Demonstrate what this replaces: the float accumulation drifts off the exact total.
        let float_as_decimal = Decimal::from_str_exact(&format!("{float_total:.10}")).unwrap();
        assert_ne!(
            float_as_decimal, exact_total,
            "the old f64 accumulation is expected to drift from the exact total"
        );
    }

    #[test]
    fn the_rate_still_serialises_as_a_json_number() {
        // The console contract. A Decimal serialises as a JSON *string* by default; the float serde
        // edge keeps `rate` a number so nothing on screen changes.
        let value = serde_json::to_value(resolved(d("12.50"))).unwrap();
        assert!(
            value["rate"].is_number(),
            "rate must serialise as a JSON number, got {value}"
        );
        assert_eq!(value["rate"].as_f64().unwrap(), 12.5);
    }

    #[test]
    fn a_missing_rate_in_the_considered_list_stays_null() {
        let mut r = resolved(d("10"));
        r.considered.push(Considered {
            source: "product_legacy",
            rate: None,
            detail: None,
            won: false,
        });
        let value = serde_json::to_value(&r).unwrap();
        assert!(value["considered"][0]["rate"].is_null());
    }

    #[test]
    fn the_fallback_matches_the_value_the_old_code_hardcoded() {
        // Guards against someone "tidying" this constant and silently changing what every unrated
        // product pays.
        assert_eq!(FALLBACK_RATE, d("20"));
        assert_eq!(pct(FALLBACK_RATE), "20");
        assert_eq!(pct(d("12.50")), "12.5");
    }
}
