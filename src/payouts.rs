//! Affiliate payouts on the Stripe Connect rail (kanban t_bf3ee1c2, David 2026-12-07).
//!
//! The account that COLLECTS plan payments and the account that PAYS affiliates are two different
//! credentials and can never be confused:
//!
//! * collection — `provider_keys.provider` = `stripe` | `nmi` | `epi`, `kind` = `collection`;
//! * payout     — `provider_keys.provider` = `stripe_connect`, `kind` = `payout`.
//!
//! [`load_payout_credential`] is the ONLY reader of a payout credential and it filters on BOTH
//! (`provider = 'stripe_connect'` AND `kind = 'payout'`), so a collection processor key can never be
//! spent here even if a caller renamed something. Migration 165 adds the CHECKs that make the reverse
//! impossible too: a payout row can never be a collection processor, and `stripe_connect` can only be
//! a payout row.
//!
//! WHAT THIS MODULE OWNS
//!   * [`balances`] — what each affiliate is owed: `earned` commissions MINUS every payout ever
//!     recorded for them (manual rows included, because a manual payout is money already out and must
//!     never be paid again by the rail).
//!   * [`run`] — one transfer per eligible affiliate, one ledger row per transfer, idempotent per
//!     `(affiliate, period)` so a retry cannot double-pay.
//!   * [`reverse`] — a Stripe transfer reversal, recorded as a new state on the SAME row.
//!
//! The ledger (`affiliate_payouts`) stays the source of truth. A row is appended and advanced —
//! `queued` → `paid` | `failed`, `paid` → `reversed` — never rewritten, never deleted.
//!
//! NO CREDENTIAL = NO RUN. Every money-moving call refuses with a sentence a human can act on rather
//! than creating a row that pretends something happened.

use crate::error::{AppError, AppResult};
use chrono::Utc;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

/// The ONE provider name a payout credential may carry.
pub const PROVIDER: &str = "stripe_connect";
/// `system_settings` key for the operator's payout switches.
pub const SETTINGS_KEY: &str = "funnelswift_payout_settings";
/// Where Stripe sends the affiliate back after onboarding (the console's own host).
const RETURN_URL: &str = "https://app.funnelswift.net/?affiliate_connect=return";
const REFRESH_URL: &str = "https://app.funnelswift.net/?affiliate_connect=refresh";

/// A decrypted payout credential. Never logged, never serialised.
pub struct Credential {
    api_key: String,
    base_url: String,
    pub masked: String,
}

impl Credential {
    fn base(&self) -> &str {
        let b = self.base_url.trim().trim_end_matches('/');
        if b.is_empty() {
            "https://api.stripe.com"
        } else {
            b
        }
    }
}

/// Read the payout credential for one workspace.
///
/// A row with `is_active = false` is treated as absent: disconnecting the account stops payouts
/// instead of leaving a stale key in service.
pub async fn load_payout_credential(
    pool: &PgPool,
    tenant_id: Uuid,
) -> AppResult<Option<Credential>> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT COALESCE(api_key, ''), base_url FROM provider_keys \
         WHERE tenant_id = $1 AND provider = $2 AND kind = 'payout' AND COALESCE(is_active, true) \
         LIMIT 1",
    )
    .bind(tenant_id)
    .bind(PROVIDER)
    .fetch_optional(pool)
    .await?;
    let Some((cipher, base_url)) = row else {
        return Ok(None);
    };
    decrypt(pool, cipher, base_url.unwrap_or_default()).await
}

/// The INSTALLATION's payout credential — there is exactly one payout account for the platform.
///
/// TWO connected accounts is ambiguous money routing, so it refuses rather than guessing which
/// account pays. This is the separation rule holding under operator error: only one rail may ever
/// be live at a time.
pub async fn load_platform_credential(pool: &PgPool) -> AppResult<Option<Credential>> {
    let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT tenant_id, COALESCE(api_key, ''), base_url FROM provider_keys \
         WHERE provider = $1 AND kind = 'payout' AND COALESCE(is_active, true) \
         ORDER BY created_at",
    )
    .bind(PROVIDER)
    .fetch_all(pool)
    .await?;
    let mut live = Vec::new();
    for (tenant, cipher, base_url) in rows {
        if let Some(c) = decrypt(pool, cipher, base_url.unwrap_or_default()).await? {
            live.push((tenant, c));
        }
    }
    match live.len() {
        0 => Ok(None),
        1 => Ok(live.pop().map(|(_, c)| c)),
        n => Err(AppError::Validation(format!(
            "{n} payout accounts are connected. A payout must come from exactly ONE account — \
             switch off every Stripe Connect key except the one that pays, then run payouts again."
        ))),
    }
}

async fn decrypt(pool: &PgPool, cipher: String, base_url: String) -> AppResult<Option<Credential>> {
    if cipher.trim().is_empty() {
        return Ok(None);
    }
    let plain =
        crate::security::provider_key_crypto::decrypt_from_storage(pool, cipher.trim()).await?;
    if plain.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(Credential {
        masked: crate::security::provider_key_crypto::mask(&plain),
        api_key: plain,
        base_url,
    }))
}

/// The masked account the operator sees — never the key.
pub fn masked_account(cred: &Credential) -> Value {
    json!({ "connected": true, "provider": PROVIDER, "key_masked": cred.masked })
}

// ── operator settings ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct PayoutSettings {
    /// Automatic payouts ship OFF: nothing moves money until the operator turns this on.
    pub auto_payouts: bool,
    /// The lowest balance an automatic payout will pay, in DOLLARS, held as an exact decimal
    /// (kanban t_e2a6f982). It is written into `system_settings` as a jsonb NUMBER built from the
    /// exact digits the operator typed (`($4::text)::jsonb` — jsonb keeps it as `numeric`), and it
    /// is read back as text, so `12.3456` never passes through an f64 on either side.
    /// `min_payout_cents` is the pre-decimal key: still READ for an older row, never written.
    pub min_payout: Decimal,
    pub currency: String,
}

impl Default for PayoutSettings {
    fn default() -> Self {
        Self {
            auto_payouts: false,
            // 25.00 — the same default the cents field carried (2500 cents).
            min_payout: Decimal::new(2500, 2),
            currency: "usd".to_string(),
        }
    }
}

pub async fn load_settings(pool: &PgPool) -> PayoutSettings {
    // Read the minimum as TEXT, never through `Value::as_f64`: the jsonb number is exact and the
    // text form of it is the digits that were stored.
    let row: Result<
        Option<(Option<String>, Option<String>, Option<bool>, Option<String>)>,
        sqlx::Error,
    > = sqlx::query_as(
        "SELECT value->>'min_payout', value->>'min_payout_cents', \
                    (value->>'auto_payouts')::boolean, value->>'currency' \
             FROM system_settings WHERE key = $1",
    )
    .bind(SETTINGS_KEY)
    .fetch_optional(pool)
    .await;
    match row {
        Ok(Some((min_payout, min_payout_cents, auto_payouts, currency))) => PayoutSettings {
            auto_payouts: auto_payouts.unwrap_or(false),
            min_payout: min_payout
                .as_deref()
                .and_then(|t| Decimal::from_str(t.trim()).ok())
                .or_else(|| {
                    min_payout_cents
                        .as_deref()
                        .and_then(|t| t.trim().parse::<i64>().ok())
                        .filter(|c| *c >= 0)
                        .map(|c| Decimal::new(c, 2))
                })
                .unwrap_or(Decimal::new(2500, 2)),
            currency: currency
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| s.len() == 3)
                .unwrap_or_else(|| "usd".to_string()),
        },
        // A missing row is a fresh install, not an error; an unreadable one must not silently
        // ENABLE payouts, so both answer the shipped default (off).
        _ => PayoutSettings::default(),
    }
}

pub async fn save_settings(pool: &PgPool, s: &PayoutSettings) -> AppResult<()> {
    // The digits are written as a jsonb NUMBER (jsonb stores numbers as `numeric`, so it is
    // exact): `('12.3456'::text)::jsonb` is the JSON number 12.3456, not a float and not a string.
    sqlx::query(
        "INSERT INTO system_settings (id, key, value) VALUES ($1, $2, \
             jsonb_build_object('auto_payouts', $3::boolean, \
                                'min_payout', ($4::text)::jsonb, \
                                'currency', $5::text)) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(SETTINGS_KEY)
    .bind(s.auto_payouts)
    .bind(s.min_payout.normalize().to_string())
    .bind(&s.currency)
    .execute(pool)
    .await?;
    Ok(())
}

// ── Stripe Connect client (form-encoded, exactly what the API documents) ───────────────────────

fn client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(AppError::Reqwest)
}

/// One request to Stripe. Answers `Ok(body)` for 2xx and `Err("Stripe's own sentence")` otherwise —
/// the caller stores that sentence in `last_error`, so a failure is visible on the row rather than
/// swallowed.
async fn call(
    cred: &Credential,
    method: reqwest::Method,
    path: &str,
    form: Vec<(String, String)>,
    idempotency_key: Option<&str>,
) -> Result<Value, String> {
    let url = format!("{}{}", cred.base(), path);
    let mut req = client()
        .map_err(|e| e.to_string())?
        .request(method, &url)
        .bearer_auth(&cred.api_key)
        .header("Stripe-Version", "2024-06-20");
    if let Some(k) = idempotency_key {
        // Stripe's own replay guard: the SAME key can never create a second transfer, even if two
        // processes race between our INSERT and our HTTP call.
        req = req.header("Idempotency-Key", k);
    }
    if !form.is_empty() {
        req = req.form(&form);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if status.is_success() {
        return Ok(body);
    }
    let msg = body
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("Stripe answered HTTP {status}"));
    Err(msg)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AccountState {
    pub id: String,
    pub status: &'static str,
    pub payouts_enabled: bool,
    pub details_submitted: bool,
    pub requirements_due: Vec<String>,
    pub disabled_reason: Option<String>,
}

/// Read the state Stripe reports out of an account object. This is the ONE place the three-state
/// vocabulary (pending / active / restricted) is decided.
fn account_state(v: &Value) -> AccountState {
    let payouts_enabled = v
        .get("payouts_enabled")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let details_submitted = v
        .get("details_submitted")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let due: Vec<String> = v
        .get("requirements")
        .and_then(|r| r.get("currently_due"))
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let disabled_reason = v
        .get("requirements")
        .and_then(|r| r.get("disabled_reason"))
        .and_then(|d| d.as_str())
        .map(|s| s.to_string());
    let status = if payouts_enabled {
        "active"
    } else if disabled_reason.is_some() {
        "restricted"
    } else {
        "pending"
    };
    AccountState {
        id: v
            .get("id")
            .and_then(|s| s.as_str())
            .unwrap_or_default()
            .to_string(),
        status,
        payouts_enabled,
        details_submitted,
        requirements_due: due,
        disabled_reason,
    }
}

/// Create an Express account for one affiliate. Requesting the `transfers` capability is what makes
/// the account able to RECEIVE a payout; it is never given a card_payments capability, because this
/// platform does not charge on the affiliate's behalf.
pub async fn create_account(
    cred: &Credential,
    email: &str,
    user_id: Uuid,
) -> Result<AccountState, String> {
    let body = call(
        cred,
        reqwest::Method::POST,
        "/v1/accounts",
        vec![
            ("type".into(), "express".into()),
            ("country".into(), "US".into()),
            ("email".into(), email.to_string()),
            ("capabilities[transfers][requested]".into(), "true".into()),
            ("metadata[affiliate_user_id]".into(), user_id.to_string()),
            ("metadata[app]".into(), "funnelswift".into()),
            ("metadata[purpose]".into(), "affiliate_payout".into()),
        ],
        Some(&format!("fsw-connect-account-{user_id}")),
    )
    .await?;
    let state = account_state(&body);
    if state.id.is_empty() {
        return Err("Stripe created no account id for this affiliate.".into());
    }
    Ok(state)
}

/// A one-time onboarding link. The affiliate finishes identity + tax on Stripe's page.
pub async fn account_link(cred: &Credential, account_id: &str) -> Result<String, String> {
    let body = call(
        cred,
        reqwest::Method::POST,
        "/v1/account_links",
        vec![
            ("account".into(), account_id.to_string()),
            ("type".into(), "account_onboarding".into()),
            ("refresh_url".into(), REFRESH_URL.to_string()),
            ("return_url".into(), RETURN_URL.to_string()),
        ],
        None,
    )
    .await?;
    body.get("url")
        .and_then(|u| u.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Stripe answered no onboarding URL.".to_string())
}

pub async fn fetch_account(cred: &Credential, account_id: &str) -> Result<AccountState, String> {
    let body = call(
        cred,
        reqwest::Method::GET,
        &format!("/v1/accounts/{account_id}"),
        Vec::new(),
        None,
    )
    .await?;
    Ok(account_state(&body))
}

/// Send one transfer and return its id (`tr_...`).
pub async fn create_transfer(
    cred: &Credential,
    cents: i64,
    currency: &str,
    destination: &str,
    period: &str,
    user_id: Uuid,
) -> Result<String, String> {
    let body = call(
        cred,
        reqwest::Method::POST,
        "/v1/transfers",
        vec![
            ("amount".into(), cents.to_string()),
            ("currency".into(), currency.to_string()),
            ("destination".into(), destination.to_string()),
            (
                "transfer_group".into(),
                format!("funnelswift-payout-{period}"),
            ),
            ("metadata[affiliate_user_id]".into(), user_id.to_string()),
            ("metadata[period]".into(), period.to_string()),
            ("metadata[app]".into(), "funnelswift".into()),
        ],
        // ONE key per (affiliate, period): Stripe itself refuses a second transfer for the key.
        Some(&format!("fsw-payout-{user_id}-{period}")),
    )
    .await?;
    body.get("id")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Stripe answered no transfer id.".into())
}

pub async fn reverse_transfer(cred: &Credential, transfer_id: &str) -> Result<String, String> {
    let body = call(
        cred,
        reqwest::Method::POST,
        &format!("/v1/transfers/{transfer_id}/reversals"),
        Vec::new(),
        Some(&format!("fsw-reverse-{transfer_id}")),
    )
    .await?;
    body.get("id")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Stripe answered no reversal id.".to_string())
}

// ── balances ───────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct AffiliateBalance {
    pub affiliate_user_id: Uuid,
    pub affiliate_record_id: String,
    pub name: String,
    pub email: String,
    pub earned_cents: i64,
    pub paid_cents: i64,
    pub balance_cents: i64,
    pub connect_account_id: Option<String>,
    pub connect_status: Option<String>,
    pub payouts_enabled: bool,
    pub requirements_due: Value,
    pub disabled_reason: Option<String>,
}

/// What each affiliate is owed, and whether they can be paid.
///
/// earned = commissions on a VERIFIED purchase (`status = 'earned'`), the same money event the
/// affiliate dashboard calls "Earned". paid = every payout row ever recorded for them, manual ones
/// included: a manual payout is money already out of the door.
pub async fn balances(pool: &PgPool) -> AppResult<Vec<AffiliateBalance>> {
    let rows: Vec<(
        Uuid,
        String,
        String,
        String,
        i64,
        i64,
        Option<String>,
        Option<String>,
        bool,
        Value,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT u.id, a.id, COALESCE(NULLIF(TRIM(a.name), ''), u.email), u.email, \
                (COALESCE((SELECT SUM(c.amount) FROM affiliate_commissions c \
                            WHERE c.affiliate_id = a.id AND c.status = 'earned'), 0) * 100)::bigint, \
                (COALESCE((SELECT SUM(p.amount) FROM affiliate_payouts p \
                            WHERE p.affiliate_user_id = u.id \
                              AND p.status IN ('pending', 'paid')), 0) * 100)::bigint, \
                ca.connected_account_id, ca.onboarding_status, \
                COALESCE(ca.payouts_enabled, false), \
                COALESCE(ca.requirements_due, '[]'::jsonb), ca.requirements_disabled_reason \
           FROM affiliates a \
           JOIN users u ON u.id = a.user_id \
           LEFT JOIN affiliate_connect_accounts ca \
                  ON ca.affiliate_user_id = u.id AND ca.provider = 'stripe_connect' \
          WHERE a.is_active \
          ORDER BY u.email",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let earned = r.4;
            let paid = r.5;
            AffiliateBalance {
                affiliate_user_id: r.0,
                affiliate_record_id: r.1,
                name: r.2,
                email: r.3,
                earned_cents: earned,
                paid_cents: paid,
                balance_cents: (earned - paid).max(0),
                connect_account_id: r.6,
                connect_status: r.7,
                payouts_enabled: r.8,
                requirements_due: r.9,
                disabled_reason: r.10,
            }
        })
        .collect())
}

/// numeric(summary) * 100 arrives as bigint (cast in SQL); kept as a named type for the struct.

// ── the payout run ────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct RunOutcome {
    pub affiliate_user_id: Option<Uuid>,
    pub name: String,
    pub amount_cents: i64,
    /// paid | queued | skipped | failed
    pub status: &'static str,
    pub transfer_id: Option<String>,
    pub message: String,
}

pub fn current_period() -> String {
    Utc::now().format("%Y-%m").to_string()
}

/// Pay every eligible affiliate (or exactly one when `only` is set).
///
/// Eligibility: an ACTIVE connected account, a balance at or above the operator's minimum, and no
/// row already occupying this period. A refusal for one affiliate never stops the others; every
/// outcome is reported so the operator sees exactly who was paid and who was not, and why.
pub async fn run(pool: &PgPool, only: Option<Uuid>) -> AppResult<(String, Vec<RunOutcome>)> {
    let settings = load_settings(pool).await;
    let cred = load_platform_credential(pool).await?.ok_or_else(|| {
        AppError::Validation(
            "No payout account is connected. Add your Stripe Connect secret key in Integrations → \
             Stripe Connect (affiliate payouts), then run payouts again."
                .into(),
        )
    })?;
    let period = current_period();
    let mut out = Vec::new();
    for b in balances(pool).await? {
        if let Some(want) = only {
            if b.affiliate_user_id != want {
                continue;
            }
        }
        if b.balance_cents <= 0 {
            if only.is_some() {
                out.push(RunOutcome {
                    affiliate_user_id: Some(b.affiliate_user_id),
                    name: b.name,
                    amount_cents: 0,
                    status: "skipped",
                    transfer_id: None,
                    message: "Nothing owed: every earned commission has already been paid.".into(),
                });
            }
            continue;
        }
        if !b.payouts_enabled {
            out.push(RunOutcome {
                affiliate_user_id: Some(b.affiliate_user_id),
                name: b.name,
                amount_cents: b.balance_cents,
                status: "skipped",
                transfer_id: None,
                message: match b.connect_status.as_deref() {
                    None => "No payout account yet — the affiliate has not connected one.".into(),
                    Some("restricted") => format!(
                        "Stripe is holding this account: {}",
                        b.disabled_reason
                            .clone()
                            .unwrap_or_else(|| "more information is required".into())
                    ),
                    Some(_) => "The affiliate has not finished onboarding with Stripe yet.".into(),
                },
            });
            continue;
        }
        // The balance and the threshold are compared as exact dollars: a four-place minimum is
        // honoured exactly, never rounded to cents first (kanban t_e2a6f982).
        if Decimal::new(b.balance_cents, 2) < settings.min_payout {
            if only.is_some() {
                out.push(RunOutcome {
                    affiliate_user_id: Some(b.affiliate_user_id),
                    name: b.name,
                    amount_cents: b.balance_cents,
                    status: "skipped",
                    transfer_id: None,
                    message: format!(
                        "Balance is below the {} minimum.",
                        settings.min_payout.normalize()
                    ),
                });
            }
            continue;
        }
        let account = b.connect_account_id.clone().unwrap_or_default();

        // APPEND FIRST, PAY SECOND. The unique index on (affiliate, period) is what makes a retry a
        // no-op: if a row already occupies this period the INSERT writes nothing and we never call
        // Stripe.
        let row_id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO affiliate_payouts \
               (id, affiliate_user_id, amount, method, status, provider, period, currency, \
                connected_account_id, created_at, tenant_id) \
             VALUES ($1, $2, $3, $4, 'queued', $5, $6, $7, $8, NOW(), \
                     (SELECT tenant_id FROM users WHERE id = $2)) \
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(b.affiliate_user_id)
        .bind(Decimal::new(b.balance_cents, 2))
        .bind(format!("{PROVIDER}:transfer"))
        .bind(PROVIDER)
        .bind(&period)
        .bind(&settings.currency)
        .bind(&account)
        .fetch_optional(pool)
        .await?;
        let Some(row_id) = row_id else {
            out.push(RunOutcome {
                affiliate_user_id: Some(b.affiliate_user_id),
                name: b.name,
                amount_cents: b.balance_cents,
                status: "skipped",
                transfer_id: None,
                message: format!("Already paid or queued for {period} — nothing was sent."),
            });
            continue;
        };

        match create_transfer(
            &cred,
            b.balance_cents,
            &settings.currency,
            &account,
            &period,
            b.affiliate_user_id,
        )
        .await
        {
            Ok(transfer_id) => {
                sqlx::query(
                    "UPDATE affiliate_payouts SET status = 'paid', paid_at = NOW(), \
                     transfer_id = $2, external_ref = $2, last_error = NULL, updated_at = NOW() \
                     WHERE id = $1",
                )
                .bind(row_id)
                .bind(&transfer_id)
                .execute(pool)
                .await?;
                out.push(RunOutcome {
                    affiliate_user_id: Some(b.affiliate_user_id),
                    name: b.name,
                    amount_cents: b.balance_cents,
                    status: "paid",
                    transfer_id: Some(transfer_id),
                    message: "Transfer sent.".into(),
                });
            }
            Err(e) => {
                sqlx::query(
                    "UPDATE affiliate_payouts SET status = 'failed', last_error = $2, \
                     updated_at = NOW() WHERE id = $1",
                )
                .bind(row_id)
                .bind(&e)
                .execute(pool)
                .await?;
                out.push(RunOutcome {
                    affiliate_user_id: Some(b.affiliate_user_id),
                    name: b.name,
                    amount_cents: b.balance_cents,
                    status: "failed",
                    transfer_id: None,
                    message: e,
                });
            }
        }
    }
    Ok((period, out))
}

/// Reverse ONE paid transfer. The row keeps its amount and transfer id and gains the reversal ref:
/// history is never rewritten.
pub async fn reverse(pool: &PgPool, payout_id: Uuid) -> AppResult<Value> {
    let cred = load_platform_credential(pool).await?.ok_or_else(|| {
        AppError::Validation(
            "No payout account is connected, so a transfer cannot be reversed.".into(),
        )
    })?;
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT status, transfer_id FROM affiliate_payouts WHERE id = $1 AND provider = $2",
    )
    .bind(payout_id)
    .bind(PROVIDER)
    .fetch_optional(pool)
    .await?;
    let Some((status, transfer_id)) = row else {
        return Err(AppError::NotFound(
            "That payout is not a Stripe Connect payout.".into(),
        ));
    };
    if status == "reversed" {
        return Ok(json!({ "already_reversed": true }));
    }
    let transfer_id = transfer_id.ok_or_else(|| {
        AppError::UnprocessableEntity(
            "That payout carries no transfer id, so there is nothing at Stripe to reverse.".into(),
        )
    })?;
    let reversal_id = reverse_transfer(&cred, &transfer_id)
        .await
        .map_err(AppError::UnprocessableEntity)?;
    sqlx::query(
        "UPDATE affiliate_payouts SET status = 'reversed', reversal_ref = $2, updated_at = NOW() \
         WHERE id = $1",
    )
    .bind(payout_id)
    .bind(&reversal_id)
    .execute(pool)
    .await?;
    Ok(json!({ "status": "reversed", "reversal_id": reversal_id }))
}

// ── connected-account bookkeeping ─────────────────────────────────────────────────────────────

/// Upsert the state Stripe reports for one affiliate.
pub async fn store_account_state(
    pool: &PgPool,
    tenant_id: Option<Uuid>,
    user_id: Uuid,
    st: &AccountState,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO affiliate_connect_accounts \
           (tenant_id, affiliate_user_id, provider, connected_account_id, onboarding_status, \
            payouts_enabled, details_submitted, requirements_due, requirements_disabled_reason, \
            last_synced_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW(), NOW()) \
         ON CONFLICT (provider, affiliate_user_id) DO UPDATE SET \
           connected_account_id = EXCLUDED.connected_account_id, \
           onboarding_status = EXCLUDED.onboarding_status, \
           payouts_enabled = EXCLUDED.payouts_enabled, \
           details_submitted = EXCLUDED.details_submitted, \
           requirements_due = EXCLUDED.requirements_due, \
           requirements_disabled_reason = EXCLUDED.requirements_disabled_reason, \
           last_synced_at = NOW(), updated_at = NOW()",
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(PROVIDER)
    .bind(&st.id)
    .bind(st.status)
    .bind(st.payouts_enabled)
    .bind(st.details_submitted)
    .bind(json!(st.requirements_due))
    .bind(&st.disabled_reason)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn connected_account(
    pool: &PgPool,
    user_id: Uuid,
) -> AppResult<Option<(String, String)>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT connected_account_id, onboarding_status FROM affiliate_connect_accounts \
         WHERE provider = $1 AND affiliate_user_id = $2",
    )
    .bind(PROVIDER)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}
