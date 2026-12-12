//! TWO BOOKS, ONE LEDGER (kanban t_ef7052c9).
//!
//! David's rule: a third-party offer settles differently from the in-house software, so its
//! commissions are read in a SEPARATE ledger — an affiliate (and the operator) must be able to see
//! "what SwiftSoftware owes me for our products" apart from "what SwiftImpact owes me for ADASwift".
//!
//! THE DECISION, recorded: there is ONE `affiliate_commissions` table and the book is DERIVED from the
//! offer the commission pays on (`product_id` → `affiliate_products.product_origin`). Migration 176
//! ships two read models over the same rows (`affiliate_commissions_in_house`,
//! `affiliate_commissions_third_party`) rather than a second origin column that would drift, and these
//! handlers read THOSE — so "which ledger" has exactly one answer and the view can be checked from psql.
//!
//! A commission with no product (organic, no offer resolved) books as in-house: it is not a partner
//! sale, and silently hiding it from both books would lose money an affiliate is owed.

use crate::auth::middleware::{AuthUser, OwnerAuth};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

/// One commission as a book renders it. `clears_at` is computed by the database from the offer's own
/// hold, so a held row is dated and explainable rather than a number with no "when".
#[derive(Debug, sqlx::FromRow)]
struct BookRow {
    id: Uuid,
    affiliate_id: String,
    product_id: Option<Uuid>,
    product_name: Option<String>,
    product_origin: String,
    amount: String,
    currency: String,
    status: String,
    hold_days: i32,
    clears_at: Option<chrono::DateTime<chrono::Utc>>,
    earned_at: Option<chrono::DateTime<chrono::Utc>>,
    recorded_at: Option<chrono::NaiveDateTime>,
    reversed_at: Option<chrono::DateTime<chrono::Utc>>,
    paid_at: Option<chrono::NaiveDateTime>,
    event: Option<String>,
    sale_amount: Option<String>,
}

impl BookRow {
    fn to_json(&self, book: &str) -> Value {
        json!({
            "id": self.id.to_string(),
            "affiliate_id": self.affiliate_id,
            "product_id": self.product_id.map(|v| v.to_string()),
            "product_name": self.product_name,
            "product_origin": self.product_origin,
            "book": book,
            "amount": self.amount,
            "currency": self.currency,
            "status": self.status,
            "hold_days": self.hold_days,
            "clears_at": self.clears_at,
            "earned_at": self.earned_at,
            "recorded_at": self.recorded_at,
            "reversed_at": self.reversed_at,
            "paid_at": self.paid_at,
            "event": self.event,
            "sale_amount": self.sale_amount,
        })
    }
}

/// The two books, named once. The name is the value bound as `$3` with the statement below — never
/// caller text, never interpolated into SQL.
const BOOKS: [(&str, &str); 2] = [
    ("in_house", "affiliate_commissions_in_house"),
    ("third_party", "affiliate_commissions_third_party"),
];

/// The book a commission belongs to is DERIVED from the offer it pays on (`product_id` →
/// `product_origin`); it is never stored a second time. Both readers below are therefore ONE static
/// statement with the book bound as `$3`, so a catalogue row moving shelves moves its commission with
/// it and the two statements can never disagree.
///
/// Read ONE book for one affiliate, plus its money grouped by currency and status.
async fn read_book(
    state: &AppState,
    book: &str,
    affiliate_id: &str,
    limit: i64,
) -> AppResult<(Vec<Value>, Vec<Value>)> {
    let rows_sql = "SELECT c.id, c.affiliate_id, c.product_id, p.name AS product_name,
                COALESCE(p.product_origin, 'in_house') AS product_origin,
                c.amount::text AS amount,
                COALESCE(c.metadata->>'currency', 'USD') AS currency,
                c.status,
                COALESCE((c.metadata->>'hold_days')::int, p.hold_days, 30) AS hold_days,
                (COALESCE(c.earned_at, c.created_at::timestamptz)
                 + make_interval(days => COALESCE((c.metadata->>'hold_days')::int, p.hold_days, 30))) AS clears_at,
                c.earned_at,
                c.created_at AS recorded_at,
                c.reversed_at,
                c.paid_at,
                COALESCE(c.metadata->>'event', c.metadata->>'plan_name') AS event,
                c.metadata->>'sale_amount' AS sale_amount
           FROM affiliate_commissions c
           LEFT JOIN affiliate_products p ON p.id = c.product_id
          WHERE c.affiliate_id = $1
            AND COALESCE(p.product_origin, 'in_house') = $3
          ORDER BY COALESCE(c.earned_at, c.created_at) DESC
          LIMIT $2";
    let rows: Vec<BookRow> = sqlx::query_as(rows_sql)
        .bind(affiliate_id)
        .bind(limit)
        .bind(book)
        .fetch_all(&state.pool)
        .await?;
    let items: Vec<Value> = rows.iter().map(|r| r.to_json(book)).collect();

    let totals_sql = "SELECT COALESCE(c.metadata->>'currency', 'USD') AS currency, c.status, SUM(c.amount)::text AS total
           FROM affiliate_commissions c
           LEFT JOIN affiliate_products p ON p.id = c.product_id
          WHERE c.affiliate_id = $1
            AND COALESCE(p.product_origin, 'in_house') = $2
          GROUP BY 1, 2
          ORDER BY 1, 2";
    let totals: Vec<(String, String, String)> = sqlx::query_as(totals_sql)
        .bind(affiliate_id)
        .bind(book)
        .fetch_all(&state.pool)
        .await?;
    let totals: Vec<Value> = totals
        .iter()
        .map(|t| json!({ "currency": t.0, "status": t.1, "total": t.2 }))
        .collect();
    Ok((items, totals))
}

/// `GET /api/v1/affiliate/ledger` — the signed-in affiliate's own two books.
///
/// The affiliate is resolved from the session's email, exactly like `create_affiliate_link`; a session
/// with no affiliate row is told so in a sentence rather than handed an empty ledger that reads as
/// "you have earned nothing".
pub async fn my_ledger(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let affiliate: Option<String> =
        sqlx::query_scalar("SELECT id FROM affiliates WHERE email = $1 AND tenant_id = $2")
            .bind(&auth.email)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(affiliate_id) = affiliate else {
        return Ok(Json(json!({
            "is_affiliate": false,
            "message": "This account is not in the affiliate programme yet — join first, and your commissions will appear here.",
        })));
    };
    let (in_house, in_house_totals) = read_book(&state, BOOKS[0].0, &affiliate_id, 200).await?;
    let (third_party, third_party_totals) =
        read_book(&state, BOOKS[1].0, &affiliate_id, 200).await?;
    Ok(Json(json!({
        "is_affiliate": true,
        "affiliate_id": affiliate_id,
        "in_house": { "label": "Official in-house software", "rows": in_house, "totals": in_house_totals },
        "third_party": { "label": "Verified partner offers", "rows": third_party, "totals": third_party_totals },
    })))
}

#[derive(Debug, Deserialize)]
pub struct AdminLedgerQuery {
    pub affiliate_id: Option<String>,
    /// `in_house` or `third_party`; absent = both books.
    pub book: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, sqlx::FromRow)]
struct AdminBookRow {
    id: Uuid,
    affiliate_id: String,
    affiliate_name: Option<String>,
    affiliate_email: Option<String>,
    product_id: Option<Uuid>,
    product_name: Option<String>,
    product_origin: String,
    amount: String,
    currency: String,
    status: String,
    earned_at: Option<chrono::DateTime<chrono::Utc>>,
    recorded_at: Option<chrono::NaiveDateTime>,
    reversed_at: Option<chrono::DateTime<chrono::Utc>>,
    paid_at: Option<chrono::NaiveDateTime>,
}

/// `GET /api/v1/admin/affiliate-ledger` — the operator's two books across every affiliate.
///
/// This is what a payout run is checked against, and the reason the books are separate: a partner
/// offer's money is funded by the partner, so it is reviewed (and reconciled) on its own.
pub async fn admin_ledger(
    auth: OwnerAuth,
    State(state): State<AppState>,
    Query(q): Query<AdminLedgerQuery>,
) -> AppResult<Json<Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let limit = q.limit.unwrap_or(200).clamp(1, 500);
    let book = q.book.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    if !book.is_empty() && book != "in_house" && book != "third_party" {
        return Err(AppError::Validation(format!(
            "Unknown book '{book}': choose in_house or third_party."
        )));
    }
    let affiliate_filter = q.affiliate_id.clone().unwrap_or_default();

    let mut out = serde_json::Map::new();
    for (name, _view) in BOOKS {
        if !book.is_empty() && book != name {
            continue;
        }
        let rows_sql =
            "SELECT c.id, c.affiliate_id, a.name AS affiliate_name, a.email AS affiliate_email,
                    c.product_id, p.name AS product_name,
                    COALESCE(p.product_origin, 'in_house') AS product_origin,
                    c.amount::text AS amount,
                    COALESCE(c.metadata->>'currency', 'USD') AS currency,
                    c.status, c.earned_at, c.created_at AS recorded_at, c.reversed_at, c.paid_at
               FROM affiliate_commissions c
               LEFT JOIN affiliate_products p ON p.id = c.product_id
               LEFT JOIN affiliates a ON a.id = c.affiliate_id
              WHERE ($1 = '' OR c.affiliate_id = $1)
                AND COALESCE(p.product_origin, 'in_house') = $3
              ORDER BY COALESCE(c.earned_at, c.created_at) DESC
              LIMIT $2";
        let rows: Vec<AdminBookRow> = sqlx::query_as(rows_sql)
            .bind(&affiliate_filter)
            .bind(limit)
            .bind(name)
            .fetch_all(&state.pool)
            .await?;
        let items: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "id": r.id.to_string(),
                    "affiliate_id": r.affiliate_id,
                    "affiliate_name": r.affiliate_name,
                    "affiliate_email": r.affiliate_email,
                    "product_id": r.product_id.map(|v| v.to_string()),
                    "product_name": r.product_name,
                    "product_origin": r.product_origin,
                    "book": name,
                    "amount": r.amount,
                    "currency": r.currency,
                    "status": r.status,
                    "earned_at": r.earned_at,
                    "recorded_at": r.recorded_at,
                    "reversed_at": r.reversed_at,
                    "paid_at": r.paid_at,
                })
            })
            .collect();

        let totals_sql =
            "SELECT COALESCE(c.metadata->>'currency', 'USD'), c.status, SUM(c.amount)::text
               FROM affiliate_commissions c
               LEFT JOIN affiliate_products p ON p.id = c.product_id
              WHERE ($1 = '' OR c.affiliate_id = $1)
                AND COALESCE(p.product_origin, 'in_house') = $2
              GROUP BY 1, 2 ORDER BY 1, 2";
        let totals: Vec<(String, String, String)> = sqlx::query_as(totals_sql)
            .bind(&affiliate_filter)
            .bind(name)
            .fetch_all(&state.pool)
            .await?;
        let totals: Vec<Value> = totals
            .iter()
            .map(|t| json!({ "currency": t.0, "status": t.1, "total": t.2 }))
            .collect();
        let label = if name == "third_party" {
            "Verified partner offers"
        } else {
            "Official in-house software"
        };
        out.insert(
            name.to_string(),
            json!({ "label": label, "rows": items, "totals": totals }),
        );
    }
    Ok(Json(Value::Object(out)))
}
