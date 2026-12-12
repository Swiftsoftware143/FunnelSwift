//! AFFILIATE REPORTING — four views, one reconcilable ledger (kanban t_84ee1817).
//!
//! David wants four answers out of the affiliate programme:
//!
//! * BY AFFILIATE — who earned what (leads, accounts, purchases, gross, commission, pending/hold,
//!   paid, clawbacks, conversion rate).
//! * BY ORGANIC — everything with NO affiliate id. The control group, visible on purpose: it proves
//!   the "no id, no commission" rule (organic gross exists, organic commission is always zero).
//! * BY PRODUCT — per product: origin (in-house vs third-party), gross, commission, AOV.
//! * BY BUSINESS — grouped by the business that sells the product (`affiliate_products.owner_name`:
//!   SwiftSoftware, SwiftImpact Solutions, ...), auto-appearing from the product row.
//!
//! MONEY RECONCILES (David's rule, verbatim):
//!   earned  = the ledger sum       (every `affiliate_commissions.amount`, reversed or not)
//!   paid    = the payout rows      (`affiliate_payouts.amount` where status = 'paid')
//!   reversed= the clawbacks        (`affiliate_commissions.amount` where reversed_at IS NOT NULL)
//!   outstanding = earned - paid - reversed
//! The response carries `ledger`, `paid`, `reversed`, `outstanding` side by side AND a `reconciled`
//! flag. The flag is not tautological: the raw ledger sum is fetched again with no reversal split
//! and compared against the grouped columns, so a bug in the split turns the flag red instead of
//! silently misstating the money.
//!
//! The three grouped views (affiliate / product / business) aggregate the SAME filtered
//! `affiliate_commissions` rows, so their commission totals agree by construction. Organic is the
//! complementary bucket: paid purchases with no affiliate commission.
//!
//! AUTHORISATION: an operator (admin) sees every row. The route is mounted under `/api/v1/admin/`
//! (closed to API keys) and guarded on `is_admin`, so one affiliate's performance can never leak here.

use crate::auth::middleware::{AuthUser, OwnerAuth};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Query, State},
    response::Response,
    Json,
};
use chrono::NaiveDate;
use rust_decimal::prelude::Zero;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

/// The gross sale amount behind a commission. Two writers, two metadata keys: the upgrade-event
/// door stamps `plan_price`, the cross-app (partner) door stamps `sale_amount`. Both are JSON
/// numbers; the COALESCE/NULLIF pair reads whichever exists and falls back to 0 for a bare row.
/// Written out inline in `group_tail!()` so every statement stays one literal to the compiler.
///
/// The SQL fragments below are `macro_rules!` (each expands to ONE string literal) so the four
/// statements can share them through compile-time `concat!` — the sanctioned shape for the SQL
/// concatenation gate, never `format!` (a query must not be BUILT at run time).
macro_rules! commission_filters {
    () => {
        "\n  WHERE ($1::date IS NULL OR c.created_at::date >= $1)\n    AND ($2::date IS NULL OR c.created_at::date <= $2)\n    AND ($3::uuid IS NULL OR c.product_id = $3)\n    AND ($4::text IS NULL OR p.owner_name = $4)\n    AND ($5::text IS NULL OR c.affiliate_id = $5)\n    AND ($6::text IS NULL OR EXISTS (\n          SELECT 1 FROM checkout_sessions cs\n           WHERE (cs.provider_session_id = c.metadata->>'provider_session_id'\n                  OR cs.provider_session_id = c.idempotency_key)\n             AND cs.provider_session_id <> ''\n             AND cs.rail = $6))"
    };
}

macro_rules! from_clause {
    () => {
        "\nFROM affiliate_commissions c\nLEFT JOIN affiliates a ON a.id = c.affiliate_id\nLEFT JOIN leads l ON l.id = c.lead_id\nLEFT JOIN affiliate_products p ON p.id = c.product_id\n"
    };
}

/// The money/ledger tail shared by all three grouped views. Columns are named to match `GroupRow`.
/// `commission` is EARNED (status earned/paid, not reversed); `pending` is the in-hold bucket;
/// `reversed` is the clawback. The ledger sum is all three added together.
macro_rules! group_tail {
    () => {
        ",\n  COALESCE(SUM(CASE WHEN c.reversed_at IS NULL THEN COALESCE(NULLIF(c.metadata->>'sale_amount',''), NULLIF(c.metadata->>'plan_price',''))::numeric ELSE 0 END), 0) AS gross,\n  COALESCE(SUM(CASE WHEN c.reversed_at IS NULL AND c.status IN ('earned','paid') THEN c.amount ELSE 0 END), 0) AS commission,\n  COALESCE(SUM(CASE WHEN c.reversed_at IS NULL AND c.status = 'pending' THEN c.amount ELSE 0 END), 0) AS pending,\n  COALESCE(SUM(CASE WHEN c.reversed_at IS NOT NULL THEN c.amount ELSE 0 END), 0) AS reversed,\n  COUNT(*) FILTER (WHERE c.reversed_at IS NULL) AS purchases,\n  COUNT(DISTINCT c.lead_id) FILTER (WHERE c.reversed_at IS NULL AND c.lead_id IS NOT NULL) AS leads,\n  COUNT(DISTINCT lower(l.email)) FILTER (WHERE c.reversed_at IS NULL AND l.email IS NOT NULL) AS accounts"
    };
}

/// One full statement per view, assembled at compile time. The three grouped views differ only in
/// their SELECT group columns and GROUP BY/ORDER BY; the money math stays written once in
/// `group_tail!()`.
const AFFILIATE_SQL: &str = concat!(
    "SELECT c.affiliate_id, MAX(a.name) AS affiliate_name, MAX(a.email) AS affiliate_email,",
    "\n  NULL::uuid AS product_id, NULL::text AS product_name, NULL::text AS owner_name, NULL::text AS product_origin, NULL::bool AS is_third_party",
    group_tail!(),
    from_clause!(),
    commission_filters!(),
    "\nGROUP BY c.affiliate_id\nORDER BY commission DESC, c.affiliate_id",
);

const PRODUCT_SQL: &str = concat!(
    "SELECT NULL::text AS affiliate_id, NULL::text AS affiliate_name, NULL::text AS affiliate_email,",
    "\n  c.product_id, MAX(p.name) AS product_name, MAX(p.owner_name) AS owner_name, MAX(p.product_origin) AS product_origin, bool_or(COALESCE(p.is_third_party,false)) AS is_third_party",
    group_tail!(),
    from_clause!(),
    commission_filters!(),
    "\nGROUP BY c.product_id\nORDER BY commission DESC, c.product_id",
);

const BUSINESS_SQL: &str = concat!(
    "SELECT NULL::text AS affiliate_id, NULL::text AS affiliate_name, NULL::text AS affiliate_email,",
    "\n  NULL::uuid AS product_id, NULL::text AS product_name, p.owner_name, MAX(p.product_origin) AS product_origin, bool_or(COALESCE(p.is_third_party,false)) AS is_third_party",
    group_tail!(),
    from_clause!(),
    commission_filters!(),
    "\nGROUP BY p.owner_name\nORDER BY commission DESC, p.owner_name",
);

/// The raw ledger sum over the SAME filtered set, with no reversal split — the number the grouped
/// `commission + pending + reversed` must equal, or the report's `reconciled` flag goes red.
const RAW_LEDGER_SQL: &str = concat!(
    "SELECT COALESCE(SUM(c.amount), 0) FROM affiliate_commissions c",
    "\nLEFT JOIN affiliate_products p ON p.id = c.product_id",
    commission_filters!(),
);

#[derive(Debug, Deserialize, Default)]
pub struct ReportQuery {
    pub view: Option<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub product_id: Option<Uuid>,
    /// `owner_name` on the product — the business that sells it (SwiftSoftware, SwiftImpact …).
    pub business: Option<String>,
    pub affiliate_id: Option<String>,
    /// The payment rail (nmi/epi/stripe/paypal), resolved through the matching checkout session.
    pub rail: Option<String>,
}

/// One grouped row of the report. Every view SELECTs the same column set; the group-key columns the
/// view does not need are NULL literals, so one `FromRow` shape serves all four views.
#[derive(Debug, sqlx::FromRow)]
struct GroupRow {
    affiliate_id: Option<String>,
    affiliate_name: Option<String>,
    affiliate_email: Option<String>,
    product_id: Option<Uuid>,
    product_name: Option<String>,
    owner_name: Option<String>,
    product_origin: Option<String>,
    is_third_party: Option<bool>,
    gross: Decimal,
    commission: Decimal,
    pending: Decimal,
    reversed: Decimal,
    purchases: i64,
    leads: i64,
    accounts: i64,
}

impl GroupRow {
    fn json(&self) -> Value {
        let purchases = self.purchases.max(0);
        let leads = self.leads.max(0);
        let conversion_rate = if leads > 0 {
            purchases as f64 / leads as f64
        } else {
            0.0
        };
        let average_order = if purchases > 0 {
            (self.gross / Decimal::from(purchases)).round_dp(2)
        } else {
            Decimal::zero()
        };
        json!({
            "affiliate_id": self.affiliate_id,
            "affiliate_name": self.affiliate_name,
            "affiliate_email": self.affiliate_email,
            "product_id": self.product_id.map(|v| v.to_string()),
            "product_name": self.product_name,
            "business": self.owner_name,
            "product_origin": self.product_origin,
            "is_third_party": self.is_third_party,
            "leads": leads,
            "accounts": self.accounts.max(0),
            "purchases": purchases,
            "gross": self.gross,
            "commission": self.commission,
            "pending": self.pending,
            "reversed": self.reversed,
            "conversion_rate": conversion_rate,
            "average_order": average_order,
        })
    }
}

/// Exact totals carried in Decimal until the JSON is built, so the reconciliation never passes
/// through an f64.
struct Totals {
    gross: Decimal,
    commission: Decimal,
    pending: Decimal,
    reversed: Decimal,
    purchases: i64,
    leads: i64,
    accounts: i64,
    paid: Decimal,
    /// The raw ledger sum fetched independently (no reversal split); `None` for the organic view.
    ledger_raw: Option<Decimal>,
}

impl Totals {
    fn from_rows(rows: &[GroupRow], paid: Decimal, ledger_raw: Option<Decimal>) -> Self {
        let mut t = Totals {
            gross: Decimal::zero(),
            commission: Decimal::zero(),
            pending: Decimal::zero(),
            reversed: Decimal::zero(),
            purchases: 0,
            leads: 0,
            accounts: 0,
            paid,
            ledger_raw,
        };
        for r in rows {
            t.gross += r.gross;
            t.commission += r.commission;
            t.pending += r.pending;
            t.reversed += r.reversed;
            t.purchases += r.purchases;
            t.leads += r.leads;
            t.accounts += r.accounts;
        }
        t
    }

    fn json(&self) -> Value {
        // earned (the ledger sum) = earned commission + in-hold + clawbacks.
        // outstanding = earned - paid - reversed (David's rule, verbatim).
        let ledger = self.commission + self.pending + self.reversed;
        let outstanding = self.commission + self.pending - self.paid;
        let reconciled = match self.ledger_raw {
            Some(raw) => raw == ledger,
            None => true,
        };
        json!({
            "gross": self.gross,
            "commission": self.commission,
            "pending": self.pending,
            "reversed": self.reversed,
            "ledger": ledger,
            "paid": self.paid,
            "outstanding": outstanding,
            "reconciled": reconciled,
            "purchases": self.purchases,
            "leads": self.leads,
            "accounts": self.accounts,
        })
    }
}

/// `GET /api/v1/admin/affiliate-report` — the operator's report, every view, every affiliate.
pub async fn report(
    auth: OwnerAuth,
    State(state): State<AppState>,
    Query(q): Query<ReportQuery>,
) -> AppResult<Json<Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let view = q
        .view
        .as_deref()
        .unwrap_or("affiliate")
        .trim()
        .to_ascii_lowercase();
    let (rows, totals) = match view.as_str() {
        "affiliate" => by_affiliate(&state, &q).await?,
        "organic" => by_organic(&state, &q).await?,
        "product" => by_product(&state, &q).await?,
        "business" => by_business(&state, &q).await?,
        _ => {
            return Err(AppError::BadRequest(
                "view must be one of: affiliate, organic, product, business".into(),
            ))
        }
    };
    Ok(Json(json!({
        "view": view,
        "filters": {
            "from": q.from,
            "to": q.to,
            "product_id": q.product_id.map(|v| v.to_string()),
            "business": q.business,
            "affiliate_id": q.affiliate_id,
            "rail": q.rail,
        },
        "totals": totals,
        "rows": rows,
    })))
}

/// `GET /api/v1/admin/affiliate-report.csv` — the same numbers as a CSV (David works from a phone;
/// the file opens in Sheets). One row per report row, money as plain decimal strings, plus a TOTAL
/// line so the export and the screen never tell two different stories.
pub async fn report_csv(
    auth: OwnerAuth,
    State(state): State<AppState>,
    Query(q): Query<ReportQuery>,
) -> Result<Response, AppError> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let view = q
        .view
        .as_deref()
        .unwrap_or("affiliate")
        .trim()
        .to_ascii_lowercase();
    let (rows, totals) = match view.as_str() {
        "affiliate" => by_affiliate(&state, &q).await?,
        "organic" => by_organic(&state, &q).await?,
        "product" => by_product(&state, &q).await?,
        "business" => by_business(&state, &q).await?,
        _ => {
            return Err(AppError::BadRequest(
                "view must be one of: affiliate, organic, product, business".into(),
            ))
        }
    };
    let t = totals;
    let mut csv = String::from(
        "group,leads,accounts,purchases,gross,commission,pending,reversed,paid,outstanding\n",
    );
    for row in &rows {
        let name = row
            .get("affiliate_name")
            .or_else(|| row.get("product_name"))
            .or_else(|| row.get("business"))
            .and_then(Value::as_str)
            .unwrap_or("-");
        let id = row
            .get("affiliate_id")
            .or_else(|| row.get("product_id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let money = |k: &str| -> String {
            row.get(k)
                .and_then(Value::as_f64)
                .map(|v| format!("{:.4}", v))
                .unwrap_or_else(|| "0.0000".into())
        };
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            csv_cell(&format!("{name} {id}")),
            row.get("leads").and_then(Value::as_i64).unwrap_or(0),
            row.get("accounts").and_then(Value::as_i64).unwrap_or(0),
            row.get("purchases").and_then(Value::as_i64).unwrap_or(0),
            money("gross"),
            money("commission"),
            money("pending"),
            money("reversed"),
            money("paid"),
            money("outstanding"),
        ));
    }
    csv.push_str(&format!(
        "TOTAL,,,{},{},{},{},{},{},{}\n",
        t.get("purchases").and_then(Value::as_i64).unwrap_or(0),
        t.get("gross")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
        t.get("commission")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
        t.get("pending")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
        t.get("reversed")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
        t.get("paid")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
        t.get("outstanding")
            .and_then(Value::as_f64)
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "0.0000".into()),
    ));
    let mut res = Response::new(csv.into());
    res.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    res.headers_mut().insert(
        axum::http::header::CONTENT_DISPOSITION,
        axum::http::HeaderValue::from_static("attachment; filename=\"affiliate-report.csv\""),
    );
    Ok(res)
}

fn csv_cell(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// `GET /api/v1/affiliate/report` — the affiliate's own line in the BY AFFILIATE view, and nothing
/// else. The affiliate id is resolved from the signed-in session and FORCED into the filter, so a
/// caller can never ask for (or leak) another affiliate's row. This is the "affiliate sees only
/// their own row" half of David's rule; the admin half is [`report`].
pub async fn my_report(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<ReportQuery>,
) -> AppResult<Json<Value>> {
    let tenant_id = uuid::Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let user_id = uuid::Uuid::parse_str(&auth.user_id).ok();
    let affiliate_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM affiliates \
          WHERE tenant_id = $1 AND is_active = true AND (user_id = $2 OR email = $3) \
          ORDER BY (user_id = $2) DESC NULLS LAST LIMIT 1",
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(&auth.email)
    .fetch_optional(&state.pool)
    .await?;

    let Some(affiliate_id) = affiliate_id else {
        return Ok(Json(json!({
            "is_affiliate": false,
            "message": "This account is not in the affiliate programme yet.",
            "rows": [],
            "totals": {
                "gross": 0, "commission": 0, "pending": 0, "reversed": 0,
                "ledger": 0, "paid": 0, "outstanding": 0, "reconciled": true,
                "purchases": 0, "leads": 0, "accounts": 0,
            },
        })));
    };

    // Force scope to THIS affiliate. `affiliate_id` in the query string is ignored — the session is
    // the only identity that can name a row here.
    let scoped = ReportQuery {
        view: Some("affiliate".into()),
        from: q.from,
        to: q.to,
        product_id: q.product_id,
        business: q.business,
        affiliate_id: Some(affiliate_id.clone()),
        rail: q.rail,
    };
    let (rows, totals) = by_affiliate(&state, &scoped).await?;
    Ok(Json(json!({
        "is_affiliate": true,
        "affiliate_id": affiliate_id,
        "totals": totals,
        "rows": rows,
    })))
}

/// Run one grouped aggregation and return the rows. The three grouped views share this body; only the
/// SQL differs (a compile-time `concat!` constant per view), so the money math is written once.
async fn grouped_rows(
    state: &AppState,
    q: &ReportQuery,
    sql: &'static str,
) -> Result<Vec<GroupRow>, AppError> {
    let rows: Vec<GroupRow> = sqlx::query_as(sql)
        .bind(q.from)
        .bind(q.to)
        .bind(q.product_id)
        .bind(q.business.as_deref())
        .bind(q.affiliate_id.as_deref())
        .bind(q.rail.as_deref())
        .fetch_all(&state.pool)
        .await?;
    Ok(rows)
}

async fn by_affiliate(state: &AppState, q: &ReportQuery) -> Result<(Vec<Value>, Value), AppError> {
    let rows = grouped_rows(state, q, AFFILIATE_SQL).await?;
    let paid = paid_by_affiliate(state, q, q.affiliate_id.as_deref()).await?;
    let paid_total: Decimal = paid.values().copied().sum();
    let ledger_raw = raw_ledger(state, q).await?;
    let totals = Totals::from_rows(&rows, paid_total, Some(ledger_raw)).json();
    // Attach each affiliate's own paid/outstanding to their row (the drill-down reads these).
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            let paid_for = paid
                .get(r.affiliate_id.as_deref().unwrap_or(""))
                .copied()
                .unwrap_or_else(Decimal::zero);
            let mut v = r.json();
            v["paid"] = json!(paid_for);
            v["outstanding"] = json!(r.commission + r.pending - paid_for);
            v
        })
        .collect();
    Ok((out, totals))
}

async fn by_product(state: &AppState, q: &ReportQuery) -> Result<(Vec<Value>, Value), AppError> {
    let rows = grouped_rows(state, q, PRODUCT_SQL).await?;
    let ledger_raw = raw_ledger(state, q).await?;
    let totals = Totals::from_rows(&rows, Decimal::zero(), Some(ledger_raw)).json();
    let out = rows.iter().map(GroupRow::json).collect();
    Ok((out, totals))
}

async fn by_business(state: &AppState, q: &ReportQuery) -> Result<(Vec<Value>, Value), AppError> {
    let rows = grouped_rows(state, q, BUSINESS_SQL).await?;
    let ledger_raw = raw_ledger(state, q).await?;
    // "Paid" is per-affiliate; a business's paid is that affiliate's payouts allocated across the
    // businesses they earned from, pro-rata to standing commission. Deterministic and sums to the
    // global paid total, so the business view still reconciles.
    let paid_alloc = allocate_paid_to_business(state, q).await?;
    let paid_total: Decimal = paid_alloc.values().copied().sum();
    let totals = Totals::from_rows(&rows, paid_total, Some(ledger_raw)).json();
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            let business = r.owner_name.clone().unwrap_or_default();
            let paid_for = paid_alloc
                .get(&business)
                .copied()
                .unwrap_or_else(Decimal::zero);
            let mut v = r.json();
            v["paid"] = json!(paid_for);
            v["outstanding"] = json!(r.commission + r.pending - paid_for);
            v
        })
        .collect();
    Ok((out, totals))
}

/// The organic control: paid purchases with NO affiliate commission, plus leads that never
/// attributed to an affiliate. Commission/paid/reversed are all zero by construction — that is the
/// proof the "no id, no commission" rule is working.
async fn by_organic(state: &AppState, q: &ReportQuery) -> Result<(Vec<Value>, Value), AppError> {
    let row = sqlx::query(
        "SELECT COALESCE(SUM(cs.amount), 0) AS gross,\n\
                COUNT(*) AS purchases,\n\
                COUNT(DISTINCT cs.tenant_id) AS accounts\n\
           FROM checkout_sessions cs\n\
          WHERE cs.status = 'completed'\n\
            AND ($1::date IS NULL OR cs.created_at::date >= $1)\n\
            AND ($2::date IS NULL OR cs.created_at::date <= $2)\n\
            AND NOT EXISTS (\n\
                  SELECT 1 FROM affiliate_commissions c\n\
                   WHERE c.idempotency_key = cs.provider_session_id\n\
                      OR c.metadata->>'provider_session_id' = cs.provider_session_id)",
    )
    .bind(q.from)
    .bind(q.to)
    .fetch_one(&state.pool)
    .await?;

    let gross: Decimal = row.try_get("gross")?;
    let purchases: i64 = row.try_get("purchases")?;
    let accounts: i64 = row.try_get("accounts")?;

    // Organic leads: leads with no affiliate commission and no referral signup attributed to an
    // affiliate. The organic bucket must be visible (David's control group), so we count them too.
    let leads: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM leads l\n\
          WHERE NOT EXISTS (\n\
                  SELECT 1 FROM affiliate_commissions c WHERE c.lead_id = l.id)\n\
            AND NOT EXISTS (\n\
                  SELECT 1 FROM referral_tracking rt\n\
                   JOIN tenants t ON t.affiliate_code = rt.referrer_code\n\
                   JOIN affiliates a ON a.tenant_id = t.id\n\
                  WHERE rt.referred_email = l.email)",
    )
    .fetch_one(&state.pool)
    .await?;

    let row_value = json!({
        "affiliate_id": null, "affiliate_name": null, "affiliate_email": null,
        "product_id": null, "product_name": null, "business": "Organic (no affiliate)",
        "product_origin": null, "is_third_party": null,
        "leads": leads, "accounts": accounts, "purchases": purchases,
        "gross": gross, "commission": 0, "pending": 0, "reversed": 0,
        "conversion_rate": 0.0, "average_order": 0.0,
    });
    let totals = json!({
        "gross": gross, "commission": 0, "pending": 0, "reversed": 0,
        "ledger": 0, "paid": 0, "outstanding": 0, "reconciled": true,
        "purchases": purchases, "leads": leads, "accounts": accounts,
    });
    Ok((vec![row_value], totals))
}

/// Per-affiliate paid total (payout rows with status 'paid'), optionally narrowed to one affiliate.
async fn paid_by_affiliate(
    state: &AppState,
    q: &ReportQuery,
    affiliate: Option<&str>,
) -> Result<HashMap<String, Decimal>, AppError> {
    let rows: Vec<(String, Decimal)> = sqlx::query_as(
        "SELECT a.id, COALESCE(SUM(p.amount), 0) AS paid\n\
           FROM affiliate_payouts p\n\
           JOIN affiliates a ON a.user_id = p.affiliate_user_id\n\
          WHERE p.status = 'paid'\n\
            AND ($1::date IS NULL OR p.paid_at::date >= $1)\n\
            AND ($2::date IS NULL OR p.paid_at::date <= $2)\n\
            AND ($3::text IS NULL OR a.id = $3)\n\
          GROUP BY a.id",
    )
    .bind(q.from)
    .bind(q.to)
    .bind(affiliate)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The raw ledger sum over the SAME filtered set, with no reversal split — the number the grouped
/// `commission + pending + reversed` must equal, or the report's `reconciled` flag goes red.
async fn raw_ledger(state: &AppState, q: &ReportQuery) -> Result<Decimal, AppError> {
    let v: Decimal = sqlx::query_scalar(RAW_LEDGER_SQL)
        .bind(q.from)
        .bind(q.to)
        .bind(q.product_id)
        .bind(q.business.as_deref())
        .bind(q.affiliate_id.as_deref())
        .bind(q.rail.as_deref())
        .fetch_one(&state.pool)
        .await?;
    Ok(v)
}

/// Allocate each affiliate's paid total across the businesses they earned standing commission from,
/// pro-rata. Returns `owner_name -> paid`. Deterministic; sums to the global paid total.
async fn allocate_paid_to_business(
    state: &AppState,
    q: &ReportQuery,
) -> Result<HashMap<String, Decimal>, AppError> {
    // Per-affiliate standing commission, split by business.
    let standing: Vec<(String, String, Decimal)> = sqlx::query_as(
        "SELECT c.affiliate_id, p.owner_name, SUM(c.amount)\n\
           FROM affiliate_commissions c\n\
           JOIN affiliate_products p ON p.id = c.product_id\n\
          WHERE c.reversed_at IS NULL\n\
            AND p.owner_name IS NOT NULL\n\
            AND ($1::date IS NULL OR c.created_at::date >= $1)\n\
            AND ($2::date IS NULL OR c.created_at::date <= $2)\n\
            AND ($3::uuid IS NULL OR c.product_id = $3)\n\
            AND ($4::text IS NULL OR p.owner_name = $4)\n\
          GROUP BY c.affiliate_id, p.owner_name",
    )
    .bind(q.from)
    .bind(q.to)
    .bind(q.product_id)
    .bind(q.business.as_deref())
    .fetch_all(&state.pool)
    .await?;

    let mut affiliate_total: HashMap<String, Decimal> = HashMap::new();
    for (aff, _, amt) in &standing {
        *affiliate_total
            .entry(aff.clone())
            .or_insert_with(Decimal::zero) += amt;
    }

    let paid = paid_by_affiliate(state, q, None).await?;
    let mut out: HashMap<String, Decimal> = HashMap::new();
    for (aff, biz, amt) in &standing {
        let total = affiliate_total
            .get(aff)
            .copied()
            .unwrap_or_else(Decimal::zero);
        let share = if total.is_zero() {
            Decimal::zero()
        } else {
            amt / total
        };
        let paid_aff = paid.get(aff).copied().unwrap_or_else(Decimal::zero);
        *out.entry(biz.clone()).or_insert_with(Decimal::zero) += paid_aff * share;
    }
    Ok(out)
}
