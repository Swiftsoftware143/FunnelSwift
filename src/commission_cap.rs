//! The monthly commission cap: a FLOW limit enforced at the two payout doors, never a stock.
//!
//! David, 2026-12-01: *"A monthly commission cap gets a real column, is enforced at payout time, and
//! states in words what happens when the cap is hit (the excess carries or is forfeited — pick the
//! behaviour that cannot silently lose the affiliate's money and document it)."* This is **CARRY**.
//!
//! The cap lives on `affiliate_rate_bands.monthly_commission_cap` (NULL = uncapped) and limits how
//! much commission can be **paid** in one UTC calendar month. Commission above the cap is never
//! deleted, zeroed or moved — it stays owed on the affiliate's commission ledger and becomes payable
//! from the 1st of the next month, when the cap resets. No row is written for a carry: it is a flow
//! limit, not a stock. Because nothing is ever silently clamped here, the two payout doors refuse
//! with a 422 whose sentence names the real numbers.

use crate::error::{AppError, AppResult};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// A cap that is actually in force for one affiliate in the CURRENT UTC calendar month.
#[derive(Debug, Clone)]
pub struct CapStatus {
    /// The band's cap, in integer cents. `0` means "nothing can be paid this month".
    pub cap_cents: i64,
    /// Commission already PAID to this affiliate this month, in integer cents.
    pub paid_cents: i64,
    /// `cap_cents - paid_cents`, floored at 0.
    pub remaining_cents: i64,
    /// First instant of the current UTC month (used for the month name in refusals).
    pub period_start: DateTime<Utc>,
    /// First instant of the NEXT UTC month — the reset moment.
    pub period_end: DateTime<Utc>,
    /// The band's label, for refusal sentences.
    pub band_label: String,
}

/// Everything the payout surfaces need to know about one affiliate's monthly cap.
#[derive(Debug, Clone)]
pub struct CapInfo {
    /// True when `affiliates.rate_band_id` points at a live band.
    pub in_band: bool,
    /// The band's label (Some when `in_band`).
    pub band_label: Option<String>,
    /// The band's cap in dollars (Some when in a band AND capped).
    pub cap: Option<f64>,
    /// `cap` in integer cents.
    pub cap_cents: Option<i64>,
    /// Already paid this month, in integer cents.
    pub paid_cents: i64,
    /// `cap_cents - paid_cents`, floored at 0 (Some when capped).
    pub remaining_cents: Option<i64>,
    /// First instant of the current UTC month.
    pub period_start: DateTime<Utc>,
    /// First instant of the next UTC month (exclusive; the reset moment).
    pub period_end: DateTime<Utc>,
}

fn month_bounds(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = Utc
        .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .expect("month start is always a valid instant");
    let (ny, nm) = if now.month() == 12 {
        (now.year() + 1, 1)
    } else {
        (now.year(), now.month() + 1)
    };
    let end = Utc
        .with_ymd_and_hms(ny, nm, 1, 0, 0, 0)
        .single()
        .expect("next month start is always a valid instant");
    (start, end)
}

/// Money is never compared as floats: a dollar amount becomes integer cents exactly once, here.
fn to_cents(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// Read one affiliate's cap picture for the current UTC month.
///
/// Band source is `affiliates.rate_band_id` — the band the daily recompute placed the affiliate in —
/// not a fresh measurement, so the cap and the rate the affiliate is paid can never come from
/// different decisions. Consistency beats cleverness. If the affiliate has a `user_id` row but no band
/// yet (`rate_band_id IS NULL`), `in_band` is false and there is no cap: an uncapped payout is
/// visible, never assumed.
pub async fn cap_info(pool: &PgPool, affiliate_user_id: Uuid) -> AppResult<CapInfo> {
    let now = Utc::now();
    let (period_start, period_end) = month_bounds(now);

    // `b.label` is NOT NULL (migration 094), so a row with `label` set means the affiliate is in a
    // band. Two affiliate rows for one user id is possible (a re-signup): pick deterministically.
    // The paid window is passed as parameters so the SUM and the period we report can never disagree.
    let row: Option<(Option<f64>, Option<String>, f64)> = sqlx::query_as(
        "SELECT b.monthly_commission_cap::float8,
                b.label,
                COALESCE((SELECT SUM(p.amount)::float8
                            FROM affiliate_payouts p
                           WHERE p.affiliate_user_id = $1
                             AND p.status = 'paid'
                             AND p.paid_at >= $2
                             AND p.paid_at <  $3), 0)
           FROM affiliates a
           LEFT JOIN affiliate_rate_bands b ON b.id = a.rate_band_id
          WHERE a.user_id = $1
          ORDER BY a.rate_updated_at DESC NULLS LAST, a.created_at DESC
          LIMIT 1",
    )
    .bind(affiliate_user_id)
    .bind(period_start)
    .bind(period_end)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("read monthly cap: {e}")))?;

    let (cap, band_label, paid) = match row {
        Some(r) => r,
        None => (None, None, 0.0),
    };

    let paid_cents = to_cents(paid);
    let cap_cents = cap.map(to_cents);
    let remaining_cents = cap_cents.map(|c| (c - paid_cents).max(0));

    Ok(CapInfo {
        in_band: band_label.is_some(),
        band_label,
        cap,
        cap_cents,
        paid_cents,
        remaining_cents,
        period_start,
        period_end,
    })
}

/// The cap in force, if any — used by the two payout doors. `None` means "no cap in force".
pub async fn resolve_cap(pool: &PgPool, affiliate_user_id: Uuid) -> AppResult<Option<CapStatus>> {
    let info = cap_info(pool, affiliate_user_id).await?;
    let cap_cents = match info.cap_cents {
        Some(c) => c,
        None => return Ok(None),
    };
    Ok(Some(CapStatus {
        cap_cents,
        paid_cents: info.paid_cents,
        remaining_cents: info.remaining_cents.unwrap_or(0),
        period_start: info.period_start,
        period_end: info.period_end,
        band_label: info.band_label.unwrap_or_else(|| "Band".into()),
    }))
}

/// Dollars from non-negative integer cents, always two decimal places and thousands separators
/// ("$2,000.00"), so the refusal sentence reads exactly like the spec's example.
fn money(cents: i64) -> String {
    let whole = (cents / 100).to_string();
    let bytes = whole.as_bytes();
    let mut grouped = String::new();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(*b as char);
    }
    format!("${}.{:02}", grouped, cents % 100)
}

/// The full-sentence refusal for a payout that would exceed the cap, built from the real numbers.
pub fn refusal_sentence(cap: &CapStatus, amount_cents: i64) -> String {
    let over_cents = (amount_cents - cap.remaining_cents).max(0);
    let month = cap.period_start.format("%B %Y");
    let next_month = format!(
        "1 {} {}",
        cap.period_end.format("%B"),
        cap.period_end.format("%Y")
    );

    if cap.cap_cents == 0 {
        return format!(
            "This affiliate's monthly cap is $0.00, so nothing can be paid in {month}. \
             Nothing is forfeited: the commission stays owed on the affiliate's commission ledger \
             and can be paid from {next_month}."
        );
    }

    format!(
        "{label} monthly cap is {cap}. {paid} has already been paid in {month}, leaving {remaining}. \
         This payout is {amount} — {over} over the cap. Nothing is forfeited: the unpaid {over} \
         stays owed on the affiliate's commission ledger and can be paid from {next_month}. \
         Record {remaining} or less now.",
        label = cap.band_label,
        cap = money(cap.cap_cents),
        paid = money(cap.paid_cents),
        remaining = money(cap.remaining_cents),
        amount = money(amount_cents),
        over = money(over_cents),
        next_month = next_month,
    )
}
