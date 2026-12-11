use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::plan_handler::set_active_plan;
use crate::state::AppState;
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

pub async fn list_payment_providers(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // created_at is TIMESTAMPTZ in this table: decoding it as NaiveDateTime failed the query, and
    // `unwrap_or_default()` turned that decode error into a silent EMPTY list — every configured
    // payment provider was invisible. It now decodes as DateTime<Utc>, and a real DB error is a 500
    // instead of a lie.
    let rows: Vec<(
        Uuid,
        Option<Uuid>,
        String,
        String,
        bool,
        chrono::DateTime<chrono::Utc>,
        bool,
        String,
    )> = sqlx::query_as(
        "SELECT id, tenant_id, provider_type, COALESCE(api_key,''), is_active, created_at,
                (webhook_secret IS NOT NULL AND webhook_secret <> '') AS has_webhook_secret,
                COALESCE(webhook_secret,'')
           FROM payment_providers WHERE tenant_id = $1 ORDER BY created_at",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    // payment_providers.api_key is CIPHERTEXT at rest (src/security/provider_key_crypto.rs), so
    // the read-back is decrypted HERE and only a mask of the DECRYPTED value is returned. Before
    // kanban t_63840ff2 this endpoint put the raw secret key in the response body.
    let mut out: Vec<Value> = Vec::with_capacity(rows.len());
    for (
        id,
        tenant_id,
        provider_type,
        stored,
        is_active,
        created_at,
        has_webhook_secret,
        stored_secret,
    ) in rows
    {
        let plain =
            crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, stored.trim())
                .await?;
        out.push(json!({
            "id": id,
            "tenant_id": tenant_id,
            "provider_type": provider_type,
            "api_key_masked": crate::security::provider_key_crypto::mask(&plain),
            // At-rest posture of the SAVED credential (kanban t_d1fcda7e family). The mask above is
            // computed from the DECRYPTED value, so it cannot tell a sealed row from a legacy
            // plaintext one; this is measured off the ciphertext COLUMN through the SAME
            // `is_encrypted` predicate the write path seals with. Every sibling app's Payment
            // providers panel already reports it and this one did not.
            "api_key_set": !stored.trim().is_empty(),
            "api_key_sealed": crate::security::provider_key_crypto::is_encrypted(stored.trim()),
            // Whether a webhook signing secret is stored — never the secret itself. The receiver
            // cannot verify a single delivery without one, so a provider row missing it must SAY so
            // here rather than look complete.
            "webhook_secret_set": has_webhook_secret,
            "webhook_secret_sealed": crate::security::provider_key_crypto::is_encrypted(
                stored_secret.trim(),
            ),
            "is_active": is_active,
            "created_at": created_at,
        }));
    }
    Ok(Json(json!(out)))
}
pub async fn upsert_payment_provider(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let provider = payload["provider_type"]
        .as_str()
        .ok_or_else(|| AppError::Validation("provider_type required".into()))?;
    // ONLY the arm this app can actually CHARGE with (2026-11-23). `create_checkout_session` /
    // `resolve_plan_provider` accept the `stripe` arm alone (see the check further down: any other
    // type is refused with `payment_provider_not_configured`), yet this route stored whatever string
    // the operator typed — the Provider Keys screen offers a free-text box with Stripe merely
    // suggested. A typed "square" or "paypal" therefore SAVED, painted a key badge, and could be
    // marked active above a till that would refuse every buyer. The panel's own hint already says
    // only Stripe can take a payment; this makes the server say it too, at the door, by name.
    let provider_norm = provider.trim().to_ascii_lowercase();
    if provider_norm != "stripe" {
        return Err(AppError::Validation(format!(
            "{provider} cannot take a payment on this installation: Stripe is the only provider the \
             checkout can charge through, so a {provider} key saved here would look connected and \
             still be refused at the till. Add a Stripe key."
        )));
    }
    let provider = "stripe";
    let api_key_raw = payload["api_key"].as_str().unwrap_or("").trim().to_string();
    // Stripe signs each delivery with a webhook signing secret that is DIFFERENT from the API key.
    // Without it the receiver can verify nothing, so it is collected here and encrypted exactly like
    // the API key: the column only ever holds 'enc:v1:' ciphertext and a write fails closed (500)
    // without the master key rather than storing a secret in the clear.
    let webhook_secret_raw = payload["webhook_secret"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    // `is_active` is the column every READ of this table filters on (`resolve_plan_provider`,
    // the webhook secret lookup and the subscription upsert all require `is_active = true`), and
    // the write path used to hardcode `true` on both the INSERT and the ON CONFLICT arm. The
    // console renders an Active/Inactive badge for a state nothing could ever reach, and the only
    // way an operator could STOP payments was to DELETE the row — which also destroys the encrypted
    // key and the webhook signing secret, so pausing cost a full re-entry of both secrets.
    // Sent by the caller when given (so a pause is a real pause); absent means "active", which is
    // what every other caller of this route expects today.
    let is_active = payload["is_active"].as_bool().unwrap_or(true);
    // `payment_providers.tenant_id` REFERENCES `tenants(id)`. This upsert is the only writer the
    // operator's Provider Keys screen drives, and that screen runs on the PLATFORM ADMIN role, which
    // is exempt from `global_auth`'s workspace-existence gate — so the workspace has to be checked
    // HERE, before the INSERT can reach the constraint (`tenant_handler::require_existing_workspace`
    // carries the measurement and the wording).
    let tenant_id =
        crate::handlers::tenant_handler::require_existing_workspace(&state.pool, &auth.tenant_id)
            .await?;
    // THE MASKED ROUND-TRIP (measured live 2026-11-07; see `provider_key_crypto::is_mask_like`).
    // This route used to store whatever non-empty string it was handed, so re-saving the value the
    // Provider Keys screen displays replaced a working key with the 15-character preview: the
    // ciphertext column went 143 -> 115 bytes and the provider was then handed the display string
    // (`Invalid API Key provided: sk_test_***0000`). An operator sees an unchanged screen, so the
    // only clue is a provider refusal at checkout. A submitted mask now means the SAME thing a
    // blank field means — keep the stored credential — and a mask with nothing stored is a 400 that
    // names the mistake instead of saving a dead integration.
    let existing: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT COALESCE(api_key,''), webhook_secret FROM payment_providers \
          WHERE tenant_id = $1 AND provider_type = $2",
    )
    .bind(tenant_id)
    .bind(provider)
    .fetch_optional(&state.pool)
    .await?;
    let has_stored_key = existing
        .as_ref()
        .map(|(k, _)| !k.trim().is_empty())
        .unwrap_or(false);
    let has_stored_secret = existing
        .as_ref()
        .and_then(|(_, s)| s.as_deref())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let (api_key, key_kept) =
        match (crate::security::provider_key_crypto::is_mask_like(&api_key_raw), has_stored_key) {
            (true, true) => (String::new(), true),
            (true, false) => {
                return Err(AppError::Validation(
                    "That is the masked preview of a saved key, not the key itself — paste the full credential."
                        .into(),
                ))
            }
            (false, _) => (api_key_raw, false),
        };
    let webhook_secret = match (
        crate::security::provider_key_crypto::is_mask_like(&webhook_secret_raw),
        has_stored_secret,
    ) {
        (true, true) => String::new(),
        (true, false) => {
            return Err(AppError::Validation(
                "That is the masked preview of a saved signing secret, not the secret itself — paste the full webhook signing secret."
                    .into(),
            ))
        }
        (false, _) => webhook_secret_raw,
    };
    let stored_api_key = if api_key.is_empty() {
        String::new()
    } else {
        crate::security::provider_key_crypto::encrypt_for_storage(&state.pool, &api_key).await?
    };
    let stored_secret = if webhook_secret.is_empty() {
        String::new()
    } else {
        crate::security::provider_key_crypto::encrypt_for_storage(&state.pool, &webhook_secret)
            .await?
    };
    // Upsert: re-saving with a blank field KEEPS the stored value, so an admin can correct one key
    // without having to re-paste the other. Before this a second save collided on the unique index
    // (tenant_id, provider_type) and returned a 500.
    sqlx::query(
        "INSERT INTO payment_providers (id, tenant_id, provider_type, api_key, webhook_secret, is_active)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (tenant_id, provider_type) DO UPDATE SET
             api_key = COALESCE(NULLIF(EXCLUDED.api_key, ''), payment_providers.api_key),
             webhook_secret = COALESCE(NULLIF(EXCLUDED.webhook_secret, ''), payment_providers.webhook_secret),
             is_active = EXCLUDED.is_active",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(provider)
    .bind(&stored_api_key)
    .bind(&stored_secret)
    .bind(is_active)
    .execute(&state.pool)
    .await?;
    Ok((
        StatusCode::OK,
        Json(json!({
            "message": if key_kept { "Key unchanged" } else { "Provider saved" },
            "provider_type": provider,
            // A kept key has no mask available here: the column holds ciphertext and this route
            // deliberately never opens it just to build a reply. `key_unchanged` is the honest
            // signal, and the panel re-reads the list (which masks from the decrypted value).
            "api_key_masked": if key_kept { Value::Null } else { json!(crate::security::provider_key_crypto::mask(&api_key)) },
            "key_unchanged": key_kept,
            "webhook_secret_set": !webhook_secret.is_empty(),
        })),
    ))
}
pub async fn delete_payment_provider(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider_type): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let result =
        sqlx::query("DELETE FROM payment_providers WHERE provider_type = $1 AND tenant_id = $2")
            .bind(&provider_type)
            .bind(tenant_id)
            .execute(&state.pool)
            .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Payment provider not found".into()));
    }
    Ok(Json(json!({"message": "Provider deleted"})))
}
/// `PATCH /api/v1/payment-providers/:provider_type` — pause or resume a saved provider WITHOUT
/// destroying its credentials.
///
/// Every read of `payment_providers` requires `is_active = true`, so this one boolean is the whole
/// on/off switch for taking money. It had no writer at all: `upsert_payment_provider` hardcoded
/// `true`, and the console showed an Active/Inactive badge next to a Delete button and nothing else.
/// An operator who wanted to stop charging (provider outage, rotating to a new account, a key that
/// must not be live yet) had to delete the row and re-paste both secrets afterwards.
///
/// Body: `{"is_active": true|false}`. 404 when the caller's workspace has no such row.
pub async fn set_payment_provider_active(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider_type): Path<String>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let active = payload["is_active"]
        .as_bool()
        .ok_or_else(|| AppError::Validation("is_active (true or false) is required".into()))?;
    let result = sqlx::query(
        "UPDATE payment_providers SET is_active = $1 \
         WHERE provider_type = $2 AND tenant_id = $3",
    )
    .bind(active)
    .bind(&provider_type)
    .bind(tenant_id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Payment provider not found".into()));
    }
    Ok(Json(json!({
        "message": if active { "Provider activated" } else { "Provider paused" },
        "provider_type": provider_type,
        "is_active": active,
    })))
}
/// WHICH payment provider funds a PLAN purchase (kanban t_ff1f0d6b, measured 2026-10-15).
///
/// A plan is sold BY the platform TO a workspace, so the merchant account is the platform's. This
/// used to read the CALLER's own row only, while the only shipped writer of the table is the
/// operator's own admin-panel entry (`www-admin` → Provider Keys / Payment providers, which binds
/// the signed-in account's tenant id). The consequence was measured live on the whole install:
/// `payment_providers` held **0 rows**, `POST /api/v1/checkout/create` answered 503
/// `payment_provider_not_configured` for the ladder on a real workspace token, and putting the
/// operator's Stripe key in the admin panel could NOT have changed that — every plan purchase would
/// still have looked for a row owned by the BUYING workspace. A ladder that cannot be bought is the
/// defect this function closes.
///
/// Resolution order, lowest-surprise first:
///   1. the buying workspace's OWN active row — unchanged behaviour, so a workspace that brings its
///      own merchant account (BYOK) keeps paying through it, and nothing existing moves;
///   2. otherwise the OLDEST active row owned by a tenant that has an `admin`-role user — the app's
///      own definition of the platform operator (`auth/middleware.rs`, `is_admin = role == "admin"`),
///      i.e. the key the operator entered in the admin panel;
///   3. otherwise `None` -> the caller answers 503 naming exactly where the key belongs.
///
/// The admin-role guard on arm 2 is load-bearing: without it ANY workspace could register, save its
/// own Stripe key and have every customer's plan purchase on the install charged to that workspace's
/// account. Registration mints `role = 'user'`, so an ordinary tenant cannot reach arm 2 by itself.
/// The money always lands on the resolved owner; the PLAN always changes on the BUYER, because the
/// webhook grants to `metadata[tenant_id]` (written by `create_stripe_session` from the caller, never
/// from the provider) — see `stripe_webhook`.
async fn resolve_plan_provider(
    state: &AppState,
    tenant_id: Uuid,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    let own: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT tenant_id, provider_type FROM payment_providers \
         WHERE tenant_id = $1 AND is_active = true ORDER BY created_at LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    if own.is_some() {
        return Ok(own);
    }
    sqlx::query_as(
        "SELECT pp.tenant_id, pp.provider_type FROM payment_providers pp \
         WHERE pp.is_active = true \
           AND EXISTS (SELECT 1 FROM users u WHERE u.tenant_id = pp.tenant_id AND u.role = 'admin') \
         ORDER BY pp.created_at LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
}

/// GET /api/v1/checkout/status — can this installation take payment for a plan, right now?
///
/// The dashboard's plan card asks this BEFORE it invites a customer to press Upgrade. Until it
/// existed the panel promised an upgrade the installation could not sell: `payment_providers` can
/// legitimately hold zero rows (measured 2026-10-25: it holds 0 rows, and so did the same table on
/// four sibling apps), every press answered 503 `payment_provider_not_configured`, and the customer
/// only found out after the click.
///
/// It resolves through the SAME ladder the sale uses ([`resolve_plan_provider`]) and then applies
/// the SAME two further gates `create_checkout_session` applies before it creates a session — a
/// provider this install has no integration for (it answers 501) and a Stripe row whose key cannot
/// be read (it answers 503 `configured:false`). Skipping either gate would let this endpoint say
/// "configured" for a press that would be refused, which is the drift the whole endpoint exists to
/// prevent. `configured: true` therefore means exactly: a press reaches the provider.
/// Whether this purchase is refused because a provider EXISTS but the operator PAUSED it, rather
/// than because none is configured at all.
///
/// Pausing only became possible when `set_payment_provider_active` landed; before that every saved
/// row was `is_active = true`, so "no active provider" always meant "none configured" and the
/// operator instruction ("add a provider key") was always the right one. It is now one of TWO
/// causes, and telling an operator to add a key when he has one and deliberately paused it sends
/// him to re-enter a secret he already saved. Mirrors `resolve_plan_provider`'s two arms.
async fn plan_provider_is_paused(state: &AppState, tenant_id: Uuid) -> bool {
    let q = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS( \
             SELECT 1 FROM payment_providers pp \
              WHERE pp.is_active = false \
                AND (pp.tenant_id = $1 \
                     OR pp.tenant_id IN (SELECT u.tenant_id FROM users u WHERE u.role = 'admin')))",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await;
    q.unwrap_or(false)
}
pub async fn checkout_status(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let resolved = resolve_plan_provider(&state, tenant_id).await?;
    let (configured, provider, reason) = match resolved {
        None => (false, None, Some("payment_provider_not_configured")),
        Some((provider_tenant, provider_type)) => {
            if !provider_type.eq_ignore_ascii_case("stripe") {
                (false, Some(provider_type), Some("checkout_not_implemented"))
            } else {
                let key: Option<String> = sqlx::query_scalar(
                    "SELECT api_key FROM payment_providers WHERE tenant_id = $1 \
                     AND provider_type = 'stripe' AND is_active = true LIMIT 1",
                )
                .bind(provider_tenant)
                .fetch_optional(&state.pool)
                .await?
                .flatten();
                let usable = crate::security::provider_key_crypto::decrypt_optional(
                    &state.pool,
                    key.as_deref(),
                )
                .await
                .ok()
                .flatten()
                .filter(|k| !k.trim().is_empty())
                .is_some();
                if usable {
                    (true, Some(provider_type), None)
                } else {
                    (
                        false,
                        Some(provider_type),
                        Some("payment_provider_not_configured"),
                    )
                }
            }
        }
    };
    // ── What a press ACTUALLY reaches (2026-11-16) ───────────────────────────────────────────────
    // `configured` answers ONE arm of the sale ladder: a provider row whose key is readable. It is
    // not the whole answer. Since 2026-10-24 a plan can carry its own hosted payment page
    // (`plans.purchase_url`) and the till below hands the buyer to it with NO provider at all — so
    // an install answering `configured:false` can still SELL. The panel had only `configured` to go
    // on and told the customer "upgrades are not switched on … no charge is made" while a working
    // payment page sat on the plan, i.e. it talked a buyer out of a purchase it could complete.
    // Every sibling app answers an `upgrade_path` for exactly this; this is the same field against
    // THIS app's ladder (`resolve_plan_provider` above + the hosted-link arm of `create_checkout_session`),
    // so the sentence the panel prints and the action a press performs cannot disagree.
    //   * `checkout`     — provider configured with a readable key: a press reaches the provider.
    //   * `payment_link` — no provider, but an active plan carries a hosted page: a press hands the
    //                      buyer to it (and still files the ask; a hosted page tells us nothing).
    //   * `request`      — nothing can take money: the honest action is to request the plan.
    // Counted, never assumed: `is_hosted_payment_url` is the till's own predicate, so this cannot
    // promise a hand-off the sale would then reject.
    let purchase_urls: Vec<String> =
        sqlx::query_scalar("SELECT COALESCE(purchase_url, '') FROM plans WHERE is_active = true")
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();
    let sellable_plans = purchase_urls
        .iter()
        .filter(|u| is_hosted_payment_url(u))
        .count();
    let upgrade_path = if configured {
        "checkout"
    } else if sellable_plans > 0 {
        "payment_link"
    } else {
        "request"
    };

    Ok(Json(json!({
        "configured": configured,
        "provider": provider,
        "reason": match reason { Some(r) => json!(r), None => Value::Null },
        "upgrade_path": upgrade_path,
        "sellable_plans": sellable_plans,
        // WHERE TO SEND THE MONEY (2026-11-16). `payment_instructions` is the operator's own words,
        // written once on the Payment Providers screen, and until now only the plan-request answer
        // and its receipt email carried them - so a buyer read "upgrades are not switched on" and
        // nothing else until AFTER filing an ask. The other four apps publish this on their till
        // status and paint it on the Upgrade screen; this is the same field, from the same settings
        // row, so the sentence the screen shows and the words the receipt carries cannot disagree.
        // Empty/absent = the feature is off and the screen is exactly what it was.
        "payment_instructions": crate::platform_settings::load(&state.pool)
            .await
            .payment_instructions
            .filter(|v| !v.trim().is_empty()),
        "message": match upgrade_path {
            "checkout" => "Upgrades are open: pressing Upgrade takes you to a secure payment page.",
            "payment_link" => "Pressing Upgrade opens the plan's own payment page; the workspace is switched on once the team confirms it.",
            _ => "Upgrades are not open on this installation yet, and nothing will be charged. Pressing next records your request for the plan so the team can switch your workspace onto it.",
        },
    })))
}

/// POST /api/v1/checkout/create
///
/// A REAL Stripe checkout, or an explicit refusal. This doc comment used to say "there is no payment
/// provider integration in FunnelSwift yet (which provider is canonical — Stripe / Mintbird /
/// Groovesell — is a product decision)"; that stopped being true when [`create_stripe_session`] was
/// written, and a comment that contradicts the code is how the next reader mis-plans. The arms now:
///
/// * no active `payment_providers` row for the CALLER and none owned by a platform-operator account
///   -> 424 `payment_provider_not_configured`, naming where the key belongs
///   ([`resolve_plan_provider`] documents the two-arm resolution: the buyer's own merchant account
///   first, then the operator's — a plan is sold by the platform TO a workspace)
/// * a provider row that is not Stripe -> 501 `checkout_not_implemented`, naming the provider
/// * a Stripe row whose key cannot be read -> 424 `payment_provider_not_configured`
///   (2026-11-07: both arms above were 503. Nothing is unavailable — the app is answering
///   correctly and a CONFIGURATION is missing, which is the same class as the Stripe refusal
///   below. A 5xx here is also counted as an outage by every uptime check and by this app's own
///   tower log, so the operator's own monitoring was being trained to ignore the one signal that
///   says "you have not connected payments". The buyer-facing sentence, `configured:false` and
///   the `payment_provider_not_configured` code are unchanged — clients key on the code, and
///   `upgrade.js` paints `message`.)
/// * Stripe ACCEPTED the session -> 201 `{url, session_id, plan}` + a `checkout_sessions` row
/// * Stripe REFUSED / unreachable -> **424** `checkout_session_failed` carrying Stripe's own message
///   (never 502 — the CDN replaces such a body; see the arm's comment below)
///
/// It still never fabricates a URL and never charges: the only session row written is one Stripe
/// itself returned.
pub async fn create_checkout_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    // WHO IS ASKING (kanban t_a14ad547). The refusal arm below files a `plan_requests` row and mails
    // both the customer and the operator — that is exactly what a hand-minted session made happen on
    // 2026-11-26. A session this app never issued stops here, before any provider call, row or mail.
    crate::auth::session_provenance::ensure_issued_session(&state.pool, &auth).await?;
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();

    // YEARLY CHECKOUT (2026-10-24). The public pricing page sells every paid tier with an annual
    // price ("$9/month or $89 a year (two months free)") and `plans.annual_price` has carried those
    // numbers all along, but this handler only ever built a MONTHLY Stripe session — so the yearly
    // offer the site advertises could not be bought anywhere in the product. `billing_cycle` is
    // optional: absent means "month", which is byte-identical to the old behaviour, and a caller
    // who asks for a year on a plan that has no yearly price is refused BY NAME instead of being
    // quietly charged the monthly rate.
    let billing_cycle = payload["billing_cycle"]
        .as_str()
        .unwrap_or("month")
        .trim()
        .to_lowercase();
    let yearly = match billing_cycle.as_str() {
        "" | "month" | "monthly" => false,
        "year" | "yearly" | "annual" => true,
        other => {
            return Err(AppError::Validation(format!(
                "Unknown billing_cycle '{other}' — use 'month' or 'year'."
            )))
        }
    };

    // A FREE TIER IS NOT A PURCHASE (2026-11-01). Both products this app sells carry a $0 plan
    // (Capture Free, Kinetic Free) and the app tells a customer to move between them in its own
    // words: the plan gate refuses a Kinetic card on Capture Free with "Cards is not included in
    // Capture Free. The Kinetic Free plan includes it — open Upgrade to switch to it."
    // (`features::not_included`). The Upgrade screen rendered that non-current free tier as a chip
    // with NO control at all, so the instruction ended on a dead end nobody could complete — and on
    // this installation, where `payment_providers` is empty, the press filed an operator request
    // for a plan that costs nothing (measured live before this arm: POST /checkout/create
    // {plan_slug:"kinetic-free"} answered 503 payment_provider_not_configured + a plan_requests
    // row). Nothing can be charged for a $0 plan, so the absence of a payment provider must not be
    // what decides whether a workspace may move onto one.
    //
    // Scope is deliberately narrow, for two reasons that are both about money:
    //   * only a plan whose price AND annual price are both 0 — a real tier still goes to Stripe;
    //   * only when what the workspace is LEAVING is also a $0 plan. A paid workspace asking for a
    //     free tier is a downgrade with a paid term attached to it, so it keeps the existing path
    //     (refused here, recorded as a request, resolved by the operator) rather than silently
    //     cancelling what the customer paid for.
    {
        let mut wanted_slug = payload["plan_slug"]
            .as_str()
            .or_else(|| payload["plan"].as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if wanted_slug.is_empty() {
            if let Some(pid) = payload["purchasable_id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
            {
                if let Ok(Some(slug)) =
                    sqlx::query_scalar::<_, String>("SELECT slug FROM plans WHERE id = $1")
                        .bind(pid)
                        .fetch_optional(&state.pool)
                        .await
                {
                    wanted_slug = slug;
                }
            }
        }
        if !wanted_slug.is_empty() {
            let free_plan: Option<(Uuid, String, f64, f64)> = sqlx::query_as(
                "SELECT id, name, COALESCE(price, 0)::float8, COALESCE(annual_price, 0)::float8 \
                 FROM plans WHERE slug = $1",
            )
            .bind(&wanted_slug)
            .fetch_optional(&state.pool)
            .await?;
            if let Some((free_plan_id, free_name, free_price, free_annual)) = free_plan {
                if free_price <= 0.0 && free_annual <= 0.0 {
                    let current = crate::plan_movement::current_plan(&state.pool, tenant_id).await;
                    let leaving_paid = current
                        .as_ref()
                        .map(|(_, price)| *price > 0.0)
                        .unwrap_or(false);
                    if !leaving_paid {
                        if let Some((current_slug, _)) = current.as_ref() {
                            if *current_slug == wanted_slug {
                                return Ok((
                                    StatusCode::OK,
                                    Json(json!({
                                        "status": "already_on_plan",
                                        "configured": false,
                                        "message": format!(
                                            "This workspace is already on the {free_name} plan — nothing was changed and nothing was charged."
                                        ),
                                        "plan": { "name": free_name, "slug": wanted_slug, "price": 0.0 },
                                    })),
                                ));
                            }
                        }
                        let (_, new_slug) =
                            set_active_plan(&state.pool, tenant_id, free_plan_id, None).await?;
                        tracing::info!(
                            tenant = %tenant_id,
                            to = %new_slug,
                            from = current.as_ref().map(|(s, _)| s.as_str()).unwrap_or("(none)"),
                            "checkout/create: workspace switched itself onto a $0 plan (no payment provider involved)"
                        );
                        return Ok((
                            StatusCode::OK,
                            Json(json!({
                                "status": "switched",
                                "configured": false,
                                "message": format!(
                                    "You are now on the {free_name} plan. Nothing was charged — a plan that costs nothing needs no payment provider. Anything above the new plan's allowances stops working until you move back."
                                ),
                                "plan": { "name": free_name, "slug": new_slug, "price": 0.0 },
                                "from": current.as_ref().map(|(s, _)| json!({ "slug": s })),
                            })),
                        ));
                    }
                }
            }
        }
    }

    // NOTHING TO CHARGE WITH (kanban t_a1329c01). When no payment processor has been chosen and no
    // legacy Stripe row exists either, the buyer gets ONE sentence, before any provider call, any
    // session row and any mail — the card pins both the words and "creates no row". This arm runs
    // only when NOTHING is configured; a chosen-but-broken slot keeps the ladder below, which names
    // which processor is missing its keys.
    if crate::payment_processors::slots::active_for(&state.pool, tenant_id)
        .await
        .is_none()
        && resolve_plan_provider(&state, tenant_id).await?.is_none()
    {
        return Err(AppError::ServiceUnavailable(format!(
            "{}: no payment processor has been chosen for this workspace. Nothing was charged and \
             nothing was created.",
            crate::payment_processors::slots::NOT_SET_UP
        )));
    }

    let configured = resolve_plan_provider(&state, tenant_id).await?;

    match configured {
        None => {
            // A REFUSED upgrade is still demand (2026-10-19). Nobody was charged and no provider
            // session exists, but the workspace asked for a named plan — so record the attempt in
            // `checkout_sessions` with a status that says exactly why it stopped. The workspace's
            // own Checkout Sessions screen is the history of what was attempted, and support can
            // read which plan was wanted instead of guessing from a 503 in a log line.
            //
            // A CLIENT THAT NAMES ITS PLAN IN `plan` IS STILL NAMING A PLAN (2026-10-30). The web
            // upgrade screen sends `plan_slug`, but nothing documented that spelling, so an API
            // caller, a stored integration or a future mobile checkout sends the obvious name.
            // Before this the request carried an EMPTY slug and the buyer was then told "That plan
            // is not one this installation sells" about a plan this installation does sell, while
            // the operator's plan-request queue never saw the demand. `plan_slug` still wins when
            // both keys are present.
            let mut plan_slug = payload["plan_slug"]
                .as_str()
                .or_else(|| payload["plan"].as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            // A FLEET-SHAPED CALLER NAMES ITS PLAN BY ID (2026-10-31). Every other app in the
            // fleet takes `purchasable_type` + `purchasable_id` (a plan UUID); this arm read only
            // a slug, so such a caller carried an EMPTY slug, was told "this request did not name
            // a plan" about a plan it had named, and the demand never reached the operator's
            // queue. Resolve the id to its slug; a slug in the body still wins when both are sent,
            // and an id that names no plan falls through to the honest refusal below.
            if plan_slug.is_empty() {
                if let Some(pid) = payload["purchasable_id"]
                    .as_str()
                    .and_then(|s| Uuid::parse_str(s).ok())
                {
                    if let Ok(Some(slug)) =
                        sqlx::query_scalar::<_, String>("SELECT slug FROM plans WHERE id = $1")
                            .bind(pid)
                            .fetch_optional(&state.pool)
                            .await
                    {
                        plan_slug = slug;
                    }
                }
            }
            let plan: Option<(Uuid, String, f64, f64)> = sqlx::query_as(
                "SELECT id, name, COALESCE(price, 0)::float8, COALESCE(annual_price, 0)::float8 \
                 FROM plans WHERE slug = $1",
            )
            .bind(&plan_slug)
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);
            // A SLUG THAT IS NOT IN THE CATALOGUE IS NOT A REQUEST ANYONE CAN HONOUR (2026-10-24).
            // This arm used to record the attempt and answer 200 with "your request has been
            // recorded for the platform team, who can activate this plan by hand" — but with no
            // plan there is no `purchasable_id`, no `plan_requests` row, and no plan the operator
            // could grant, so the promise was unfulfillable and the buyer was left with nothing to
            // click. Refuse by name and hand back the plans this installation actually sells, so a
            // stale pricing link lands on something that can be bought.
            if plan.is_none() && !plan_slug.is_empty() {
                let available: Vec<String> =
                    sqlx::query_scalar("SELECT slug FROM plans ORDER BY price, slug")
                        .fetch_all(&state.pool)
                        .await
                        .unwrap_or_default();
                return Err(AppError::Validation(format!(
                    "Unknown plan '{plan_slug}' — it is not in this installation's catalogue. \
                     Available plans: {}.",
                    available.join(", ")
                )));
            }
            let user_id = Uuid::parse_str(&auth.user_id).ok();
            // `amount` is NUMERIC; bind the price as text and cast, so the type is never in doubt.
            // The figure recorded is the one the buyer ASKED for, so a refused yearly request reads
            // back as the yearly amount rather than as the monthly rate.
            let amount_text = plan
                .as_ref()
                .map(|p| format!("{:.2}", if yearly { p.3 } else { p.2 }));
            // ── A PLAN CAN BE SOLD WITHOUT AN API KEY (2026-10-24) ───────────────────────────
            // `plans.purchase_url` is a hosted payment page the OPERATOR pastes into the plan (a
            // Stripe Payment Link, a PayPal button, anything that takes the money). The column has
            // had a writer since the plans table shipped — `create_plan`/`update_plan` both bind it,
            // and the console form never offered it — but NOTHING read it at the till, so on an
            // install with no provider key (`payment_providers` is EMPTY in all five apps that hold
            // the table, card t_50052174) every upgrade died here even when the operator already had
            // a working way to be paid. A plan that carries a link is SELLABLE: hand the buyer to
            // it, and STILL file the ask, because a hosted link tells this installation nothing —
            // the workspace is seated when the operator resolves the request, never by the redirect.
            let payment_link = match plan.as_ref() {
                Some(_) => sqlx::query_scalar::<_, Option<String>>(
                    "SELECT NULLIF(BTRIM(purchase_url), '') FROM plans WHERE slug = $1",
                )
                .bind(&plan_slug)
                .fetch_optional(&state.pool)
                .await
                .unwrap_or(None)
                .flatten()
                .filter(|u| is_hosted_payment_url(u)),
                None => None,
            };
            if let Some(url) = payment_link {
                // The history row says what actually happened: the buyer was handed to the
                // operator's own payment page. `provider_missing` would read as "nothing happened".
                let handed_over = sqlx::query(
                    "INSERT INTO checkout_sessions \
                       (tenant_id, user_id, provider_type, purchasable_type, purchasable_id, amount, \
                        currency, status, metadata) \
                     VALUES ($1, $2, 'link', 'plan', $3, COALESCE($4::numeric, 0), 'USD', \
                        'payment_link', $5)",
                )
                .bind(tenant_id)
                .bind(user_id)
                .bind(plan.as_ref().map(|p| p.0))
                .bind(amount_text)
                .bind(json!({
                    "plan_slug": plan_slug,
                    "billing_cycle": if yearly { "year" } else { "month" },
                    "reason": "hosted_payment_link"
                }))
                .execute(&state.pool)
                .await;
                if let Err(e) = handed_over {
                    tracing::error!(
                        "checkout/create: could not record the payment-link hand-off: {e:?}"
                    );
                }
                let plan_request = match plan.as_ref() {
                    Some((_, name, price, annual_price)) => {
                        let asked_for = if yearly { *annual_price } else { *price };
                        record_upgrade_request(
                            &state.pool,
                            UpgradeAsk {
                                tenant_id,
                                user_id,
                                requested_by: &auth.email,
                                plan_slug: &plan_slug,
                                plan_name: name,
                                plan_price: asked_for,
                                billing_cycle: if yearly { "yearly" } else { "monthly" },
                                payment_link: Some(url.as_str()),
                                filed_because: "a hosted payment link was opened for the buyer",
                            },
                        )
                        .await
                    }
                    None => None,
                };
                return Ok((
                    StatusCode::OK,
                    Json(json!({
                        "status": "payment_link",
                        "url": url,
                        "checkout_url": url,
                        "plan": {
                            "id": plan.as_ref().map(|p| p.0.to_string()),
                            "slug": plan_slug,
                            "billing_cycle": if yearly { "year" } else { "month" },
                        },
                        "request_recorded": plan_request.is_some(),
                        "plan_request": plan_request,
                        "message": "Opening the plan's payment page now. Nothing has been charged \
                                    yet — once the payment lands, the platform team switches this \
                                    workspace onto the plan."
                    })),
                ));
            }
            let recorded = sqlx::query(
                "INSERT INTO checkout_sessions \
                   (tenant_id, user_id, provider_type, purchasable_type, purchasable_id, amount, \
                    currency, status, metadata) \
                 VALUES ($1, $2, 'none', 'plan', $3, COALESCE($4::numeric, 0), 'USD', \
                    'provider_missing', $5)",
            )
            .bind(tenant_id)
            .bind(user_id)
            .bind(plan.as_ref().map(|p| p.0))
            .bind(amount_text)
            .bind(json!({
                "plan_slug": plan_slug,
                "billing_cycle": if yearly { "year" } else { "month" },
                "reason": "payment_provider_not_configured"
            }))
            .execute(&state.pool)
            .await;
            if let Err(e) = recorded {
                tracing::error!("checkout/create: could not record the refused attempt: {e:?}");
            }
            // THE ASK, WHERE THE OPERATOR CAN ACT ON IT (2026-10-23; parity with ADASwift,
            // WorkflowSwift and IncentiveSwift). `checkout_sessions` is a HISTORY screen: it shows
            // that a workspace pressed Upgrade, but closing the request there means hand-assigning
            // a plan. The operator's Plan requests queue reads `plan_requests` and its Resolve arm
            // switches the workspace onto the tier, so the ask is filed THERE, server-side, deduped
            // on one open request per (tenant, plan_slug) -- the same key `plan_request_handler`'s
            // customer door uses. Before this the row only existed if the console's own follow-up
            // press ran, so a buyer who closed the tab had asked for nothing. Inserted directly
            // rather than through that handler; the receipt is sent below for a FRESH row only.
            let plan_request = match plan.as_ref() {
                Some((_, name, price, annual_price)) => {
                    let asked_for = if yearly { *annual_price } else { *price };
                    record_upgrade_request(
                        &state.pool,
                        UpgradeAsk {
                            tenant_id,
                            user_id,
                            requested_by: &auth.email,
                            plan_slug: &plan_slug,
                            plan_name: name,
                            plan_price: asked_for,
                            billing_cycle: if yearly { "yearly" } else { "monthly" },
                            payment_link: None,
                            filed_because: "no payment provider is configured",
                        },
                    )
                    .await
                }
                None => None,
            };
            // A buyer must never be told their ask was recorded unless it WAS (2026-10-24). The
            // sentence below promises the platform team will see the request, and the console reads
            // this flag to decide whether to offer its own fallback request button — so the flag is
            // the RECORD's outcome, never an assumption. Measured before this: an upgrade carrying a
            // plan slug that matches no row answered `request_recorded: true, plan_request: null`
            // while `plan_requests` gained nothing (count 1 -> 1) — a promise with no write behind
            // it. Same invariant ADASwift already holds: "promising a row that does not exist is the
            // same class of lie as a 200 with no write".
            let request_recorded = plan_request.is_some();
            // A RECEIPT FOR THE BUYER WHO PRESSED UPGRADE (2026-11-05; parity with ADASwift
            // 6539342). The customer's own "Request a plan" door mails this receipt, but this
            // path filed the SAME row and mailed nothing -- so a buyer told "your request has
            // been passed to the team" had no copy of it and no way to prove the ask. Sent only
            // when the row is FRESH: the open-row dedupe means a second press wrote nothing and
            // must never send a second mail.
            let mut receipt_emailed = false;
            let fresh = plan_request
                .as_ref()
                .and_then(|v| v.get("already_open"))
                .and_then(|v| v.as_bool())
                == Some(false);
            if fresh {
                let asked_name = plan
                    .as_ref()
                    .map(|(_, n, _, _)| n.clone())
                    .unwrap_or_else(|| plan_slug.clone());
                // The row's own id, so the receipt is stamped against exactly the ask it acknowledges.
                let request_id = plan_request
                    .as_ref()
                    .and_then(|v| v.get("id"))
                    .and_then(|v| v.as_str())
                    .and_then(|s| Uuid::parse_str(s).ok());
                if let (Some(uid), Some(request_id)) = (user_id, request_id) {
                    let filer: Option<(String, String)> = sqlx::query_as(
                        "SELECT email, COALESCE(NULLIF(name, ''), '') FROM users WHERE id = $1",
                    )
                    .bind(uid)
                    .fetch_optional(&state.pool)
                    .await
                    .unwrap_or(None);
                    if let Some((email, name)) = filer {
                        let greeting = if name.trim().is_empty() {
                            "there".to_string()
                        } else {
                            name.trim().to_string()
                        };
                        // Best effort by design, like every other mail here: the `plan_requests`
                        // row is the record the operator works from, so a mail failure is
                        // logged and reported, never fatal.
                        //
                        // HOW TO PAY (2026-11-16): the same operator-written details the customer's
                        // own request door uses, so the buyer who pressed Upgrade learns where to
                        // send the money from the receipt rather than waiting for a human.
                        let how_to_pay = crate::platform_settings::load(&state.pool)
                            .await
                            .payment_instructions
                            .unwrap_or_default();
                        match crate::email::send_plan_request_received_email(
                            &state.pool,
                            tenant_id,
                            request_id,
                            &email,
                            &greeting,
                            &asked_name,
                            "",
                            &how_to_pay,
                        )
                        .await
                        {
                            Ok(sent) => receipt_emailed = sent,
                            Err(e) => tracing::warn!(
                                to = %email,
                                "refused-upgrade receipt was not sent: {e}"
                            ),
                        }
                    }
                }
            }
            // A paused provider is a DIFFERENT cause from an absent one; see
            // `plan_provider_is_paused`.
            let paused = plan_provider_is_paused(&state, tenant_id).await;
            // The buyer's sentence follows the same fact: the recording clause is only spoken when a
            // row exists. What a buyer needs comes first (nothing was charged; whether their ask was
            // taken) and NOTHING ELSE (2026-10-25). The operator's setup detail used to ride along in
            // parentheses "for whoever reads it next" — but this body belongs to the BUYER:
            // `upgrade.js` paints `message` into the customer's panel whenever it does not recognise
            // the refusal, and every other client (a mobile app, a direct API caller, a buyer whose
            // plan list is stale) has no replacement at all, so an instruction addressed to the
            // operator was delivered to the person trying to give us money. It is logged below
            // instead, where the operator actually reads it.
            let message = if request_recorded {
                "No charge was made — nothing was sent to a payment provider, so you cannot be billed. \
                 Upgrades are not switched on for this installation yet: your request has been passed \
                 to the team that runs it, who can activate this plan for your workspace."
            } else if plan_slug.is_empty() {
                // AN EMPTY SLUG IS NOT A PLAN WE DO NOT SELL (2026-10-30). The sentence below is
                // about a NAMED plan this catalogue does not carry; with nothing named at all it
                // states something the request never said, and its advice ("pick a plan from the
                // list") sends a caller whose client always omits the slug round the same dead end
                // for ever. Say what actually happened.
                "No charge was made — nothing was sent to a payment provider, so you cannot be billed. \
                 This request did not name a plan, so there was nothing to buy and nothing was \
                 recorded. Pick a plan on the pricing page and press Upgrade again."
            } else if plan.is_none() {
                "No charge was made — nothing was sent to a payment provider, so you cannot be billed. \
                 That plan is not one this installation sells, so nothing was recorded. Reload the \
                 page, pick a plan from the list and try again."
            } else {
                "No charge was made — nothing was sent to a payment provider, so you cannot be billed. \
                 Upgrades are not switched on for this installation yet, and your request could not \
                 be recorded this time. Press Upgrade again in a moment; if it keeps failing, contact \
                 support and name the plan above."
            };
            if paused {
                tracing::error!(
                    "checkout/create REFUSED: a payment provider exists for tenant {tenant_id} but \
                     is PAUSED (is_active = false), so no session was created. OPERATOR: resume it \
                     in the admin panel under Provider Keys / Payment providers."
                );
            } else {
                tracing::error!(
                    "checkout/create REFUSED: no active payment provider for tenant {tenant_id}, and \
                     no active provider owned by a platform-operator account either. OPERATOR: add a \
                     provider key in the admin panel under Provider Keys / Payment providers on the \
                     operator's own account; that key then funds every workspace's plan purchase."
                );
            }
            Ok((
                // 424, not 503 (2026-11-07): a missing configuration is not a dead service — see
                // this module's arm list. Clients key on the `error` code and on `message`.
                StatusCode::FAILED_DEPENDENCY,
                Json(json!({
                    "error": if paused { "payment_provider_paused" } else { "payment_provider_not_configured" },
                    // BUYER-FIRST (2026-10-22). This sentence is read by the CUSTOMER on the upgrade
                    // screen (`upgrade.js` paints the server's own `message` into the error panel), and
                    // it used to open by telling that customer how the platform operator configures
                    // Stripe in his admin panel — an instruction addressed to somebody else, on the one
                    // screen where a buyer is trying to give us money. The two facts a buyer needs come
                    // first (nothing was charged; the attempt was recorded and can be acted on), the
                    // operator's setup detail stays, in parentheses, for whoever reads it next.
                    "message": message,
                    "configured": false,
                    "request_recorded": request_recorded,
                    "plan_request": plan_request,
                    "receipt_emailed": receipt_emailed
                })),
            ))
        }
        Some((provider_tenant, provider_type)) => {
            // David, 2026-10-01: *"i will use stripe for now"*. This used to answer 501
            // "checkout_not_implemented" — i.e. a customer who had been sold an upgrade could not buy
            // it, so nothing downstream (the affiliate credit, the dated movement) could ever fire.
            if provider_type != "stripe" {
                return Ok((
                    StatusCode::NOT_IMPLEMENTED,
                    Json(json!({
                        "error": "checkout_not_implemented",
                        "message": format!("A {provider_type} provider is configured, but only Stripe checkout is implemented. No session was created and no charge can occur."),
                        "configured": true,
                        "provider_type": provider_type
                    })),
                ));
            }
            let mut plan_slug = payload["plan_slug"]
                .as_str()
                // Same alias as the no-provider arm above: `plan` is the obvious name for the
                // field and `plan_slug` is the documented one. A provider IS configured here, so
                // this is the arm that can actually take money — a caller using the natural name
                // must not be turned away with "plan_slug is required".
                .or_else(|| payload["plan"].as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            // Same fleet shape as the no-provider arm above: a caller that names its plan by id
            // must not be refused with "plan_slug is required" about a plan it named.
            if plan_slug.is_empty() {
                if let Some(pid) = payload["purchasable_id"]
                    .as_str()
                    .and_then(|s| Uuid::parse_str(s).ok())
                {
                    if let Ok(Some(slug)) =
                        sqlx::query_scalar::<_, String>("SELECT slug FROM plans WHERE id = $1")
                            .bind(pid)
                            .fetch_optional(&state.pool)
                            .await
                    {
                        plan_slug = slug;
                    }
                }
            }
            if plan_slug.is_empty() {
                return Err(AppError::Validation(
                    "plan_slug (or plan) is required — the request named no plan to buy.".into(),
                ));
            }
            let plan: Option<(Uuid, String, f64, f64)> = sqlx::query_as(
                "SELECT id, name, COALESCE(price, 0)::float8, COALESCE(annual_price, 0)::float8 \
                 FROM plans WHERE slug = $1",
            )
            .bind(&plan_slug)
            .fetch_optional(&state.pool)
            .await?;
            let Some((plan_id, plan_name, price, annual_price)) = plan else {
                return Err(AppError::NotFound("Unknown plan".into()));
            };
            if price <= 0.0 {
                return Err(AppError::Validation(
                    "That plan costs nothing — there is nothing to check out.".into(),
                ));
            }
            // A yearly ask on a tier with no yearly price is refused by name: falling back to the
            // monthly amount would charge the buyer something they did not agree to.
            let amount = if yearly { annual_price } else { price };
            if amount <= 0.0 {
                return Err(AppError::Validation(
                    "This plan has no yearly price, so it can only be bought monthly.".into(),
                ));
            }
            let interval = if yearly { "year" } else { "month" };
            // The key comes from the RESOLVED owner's row (see `resolve_plan_provider`): a workspace
            // that brought its own merchant account pays through it, everyone else through the
            // platform operator's. Logged when the two differ, so "which account was charged" is
            // answerable from the log line rather than by re-deriving the resolution.
            if provider_tenant != tenant_id {
                tracing::info!(
                    buyer = %tenant_id, provider_owner = %provider_tenant,
                    "checkout/create: charging through the platform account (buyer has no provider of its own)"
                );
            }
            let key: Option<String> = sqlx::query_scalar(
                "SELECT api_key FROM payment_providers WHERE tenant_id = $1 AND provider_type = 'stripe' AND is_active = true LIMIT 1",
            )
            .bind(provider_tenant)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
            let key =
                crate::security::provider_key_crypto::decrypt_optional(&state.pool, key.as_deref())
                    .await
                    .unwrap_or(None)
                    .filter(|k| !k.trim().is_empty());
            let Some(secret_key) = key else {
                tracing::error!("checkout/create REFUSED: stripe provider row has no usable api_key for tenant {tenant_id}");
                return Ok((
                    // Same class as the arm above: a stored key that cannot be read is a
                    // CONFIGURATION fault, not an outage (2026-11-07).
                    StatusCode::FAILED_DEPENDENCY,
                    Json(json!({
                        "error": "payment_provider_not_configured",
                        "message": "A Stripe provider exists but its secret key is missing or unreadable, so no session was created and no charge can occur. An admin must re-enter the key in the admin panel.",
                        "configured": false
                    })),
                ));
            };
            match create_stripe_session(
                tenant_id,
                &auth.user_id,
                plan_id,
                &plan_name,
                amount,
                interval,
                &secret_key,
            )
            .await
            {
                Ok((url, provider_session_id)) => {
                    sqlx::query(
                        "INSERT INTO checkout_sessions (id, tenant_id, user_id, provider_type, provider_session_id, purchasable_type, purchasable_id, amount, status, metadata)
                         VALUES ($1, $2, $3, 'stripe', $4, 'plan', $5, $6, 'pending', $7)",
                    )
                    .bind(Uuid::new_v4())
                    .bind(tenant_id)
                    .bind(Uuid::parse_str(&auth.user_id).ok())
                    .bind(&provider_session_id)
                    .bind(plan_id)
                    .bind(amount)
                    .bind(json!({
                        "plan_slug": plan_slug,
                        "tenant_id": tenant_id.to_string(),
                        "billing_cycle": interval
                    }))
                    .execute(&state.pool)
                    .await?;
                    tracing::info!(tenant = %tenant_id, plan = %plan_slug, session = %provider_session_id, "stripe checkout session created");
                    Ok((
                        StatusCode::CREATED,
                        Json(json!({
                            "url": url,
                            "session_id": provider_session_id,
                            "plan": plan_slug,
                            "billing_cycle": interval,
                            "amount": amount
                        })),
                    ))
                }
                Err(e) => {
                    tracing::error!(tenant = %tenant_id, plan = %plan_slug, error = %e, "stripe checkout session FAILED — no charge can occur");
                    // A REFUSED SESSION MUST NOT LOSE THE SALE (2026-11-19). Measured live on this
                    // app: with a provider row whose key Stripe rejects, a buyer who pressed Upgrade
                    // got `424 {"message":"Stripe refused the session: Invalid API Key provided:
                    // sk_test_…"}` — the provider's own operator-facing text, shown to the person
                    // trying to give us money — while `plan_requests` gained NOTHING and the operator
                    // was never told, so the sale simply evaporated. The no-provider arm above has
                    // filed the ask, mailed the buyer a receipt and alerted the operator since
                    // 2026-10-23; this arm is the same failure from the buyer's side and now behaves
                    // the same way. The provider's raw sentence stays in the LOG (it is what an
                    // operator needs) and never in the response body.
                    let recorded = sqlx::query(
                        "INSERT INTO checkout_sessions \
                           (tenant_id, user_id, provider_type, purchasable_type, purchasable_id, amount, \
                            currency, status, metadata) \
                         VALUES ($1, $2, 'stripe', 'plan', $3, $4, 'USD', 'provider_error', $5)",
                    )
                    .bind(tenant_id)
                    .bind(Uuid::parse_str(&auth.user_id).ok())
                    .bind(plan_id)
                    .bind(amount)
                    .bind(json!({
                        "plan_slug": plan_slug,
                        "billing_cycle": interval,
                        "reason": "payment_provider_refused"
                    }))
                    .execute(&state.pool)
                    .await;
                    if let Err(e) = recorded {
                        tracing::error!(
                            "checkout/create: could not record the refused session: {e:?}"
                        );
                    }
                    let plan_request = record_upgrade_request(
                        &state.pool,
                        UpgradeAsk {
                            tenant_id,
                            user_id: Uuid::parse_str(&auth.user_id).ok(),
                            requested_by: &auth.email,
                            plan_slug: &plan_slug,
                            plan_name: &plan_name,
                            plan_price: amount,
                            billing_cycle: if yearly { "yearly" } else { "monthly" },
                            payment_link: None,
                            filed_because: "the payment provider refused the checkout session",
                        },
                    )
                    .await;
                    let request_recorded = plan_request.is_some();
                    let mut receipt_emailed = false;
                    let fresh = plan_request
                        .as_ref()
                        .and_then(|v| v.get("already_open"))
                        .and_then(|v| v.as_bool())
                        == Some(false);
                    if fresh {
                        // The row this receipt acknowledges; stamped before the mail leaves.
                        let request_id = plan_request
                            .as_ref()
                            .and_then(|v| v.get("id"))
                            .and_then(|v| v.as_str())
                            .and_then(|s| Uuid::parse_str(s).ok());
                        if let (Ok(uid), Some(request_id)) =
                            (Uuid::parse_str(&auth.user_id), request_id)
                        {
                            let filer: Option<(String, String)> = sqlx::query_as(
                                "SELECT email, COALESCE(NULLIF(name, ''), '') FROM users WHERE id = $1",
                            )
                            .bind(uid)
                            .fetch_optional(&state.pool)
                            .await
                            .unwrap_or(None);
                            if let Some((email, name)) = filer {
                                let greeting = if name.trim().is_empty() {
                                    "there".to_string()
                                } else {
                                    name.trim().to_string()
                                };
                                let how_to_pay = crate::platform_settings::load(&state.pool)
                                    .await
                                    .payment_instructions
                                    .unwrap_or_default();
                                match crate::email::send_plan_request_received_email(
                                    &state.pool,
                                    tenant_id,
                                    request_id,
                                    &email,
                                    &greeting,
                                    &plan_name,
                                    "",
                                    &how_to_pay,
                                )
                                .await
                                {
                                    Ok(sent) => receipt_emailed = sent,
                                    Err(e) => tracing::warn!(
                                        to = %email,
                                        "refused-session receipt was not sent: {e}"
                                    ),
                                }
                            }
                        }
                    }
                    // 424 FAILED DEPENDENCY, never 502 (kanban work 2026-10-15). Cloudflare —
                    // which fronts app.funnelswift.net — REPLACES the body of an origin 502 (and
                    // 504) with its own page: measured live, this arm answered the origin
                    // `502 application/json {"message":"Stripe refused the session: Invalid API
                    // Key provided: sk_test_…3219"}` while the EDGE answered the same POST
                    // `502 text/plain` with the body `error code: 502`. The Upgrade pane's fetch
                    // parses the reply as JSON, so it threw and the customer saw NOTHING at all
                    // when a payment attempt failed. 424 is the exact meaning here (the action
                    // depended on another action and that action failed) and, being a 4xx, the CDN
                    // passes the body through verbatim. Same decision MissedCall Respondr's SMS
                    // path and this app's CoreSwift integration already carry.
                    Ok((
                        StatusCode::FAILED_DEPENDENCY,
                        Json(json!({
                            "error": "checkout_session_failed",
                            // BUYER-FIRST: nothing was charged and whether the ask was taken —
                            // the provider's own error text is in the server log, where the
                            // operator reads it.
                            "message": if request_recorded {
                                "No charge was made \u{2014} the payment provider could not start a \
                                 checkout, so you cannot be billed. Your request has been passed to \
                                 the team that runs this installation, who can activate this plan for \
                                 your workspace."
                            } else {
                                "No charge was made \u{2014} the payment provider could not start a \
                                 checkout, so you cannot be billed. Press Upgrade again in a moment; \
                                 if it keeps failing, contact support and name the plan above."
                            },
                            "configured": true,
                            "request_recorded": request_recorded,
                            "plan_request": plan_request,
                            "receipt_emailed": receipt_emailed
                        })),
                    ))
                }
            }
        }
    }
}

/// GET /api/v1/checkout/session/:id
///
/// Public, id-scoped lookup used by the thank-you pages after the payment
/// provider redirects the buyer back. Exposes only presentation-safe fields —
/// never tenant_id, user_id, provider_session_id or metadata.
///
/// `:id` accepts BOTH references for the SAME checkout, because the two ends of this journey speak
/// different languages (kanban t_2d410c1f): our own `checkout_sessions.id` (a uuid — the form this
/// endpoint was written against) AND the payment provider's session id, which is what Stripe
/// substitutes into the `{CHECKOUT_SESSION_ID}` placeholder of the `success_url` THIS repo builds
/// (`create_stripe_session`) — so the buyer's real return URL carries `cs_live_…`, never a uuid.
/// Resolving only the uuid meant the thank-you page could only ever answer "we could not find that
/// checkout", even for a payment that had genuinely gone through. Both values are unguessable 20+
/// character tokens and the reply still carries no tenant/user/provider field, so the lookup stays
/// exactly as id-scoped as it was.
pub async fn get_checkout_session_public(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let as_uuid = Uuid::parse_str(&session_id).ok();

    let row = sqlx::query(
        r#"-- A non-uuid reference is bound as NULL on the first arm, which matches nothing, so the
           -- provider-session-id arm carries those lookups on its own.
           SELECT cs.id, cs.purchasable_type, cs.amount::text AS amount,
                  cs.currency, cs.status, cs.created_at,
                  p.name AS plan_name
           FROM checkout_sessions cs
           LEFT JOIN plans p
                  ON cs.purchasable_type = 'plan' AND p.id = cs.purchasable_id
           WHERE cs.id = $1
              OR (cs.provider_session_id <> '' AND cs.provider_session_id = $2)
           ORDER BY (cs.id = $1) DESC NULLS LAST, cs.created_at DESC
           LIMIT 1"#,
    )
    .bind(as_uuid)
    .bind(&session_id)
    .fetch_optional(&state.pool)
    .await?;

    let Some(row) = row else {
        tracing::warn!("checkout session lookup miss: {session_id}");
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({
                "found": false,
                "error": "checkout_session_not_found",
                "note": "No checkout session matches that reference — we look it up by our own checkout id and by the payment provider's session id. If you just paid, your provider receipt is authoritative; contact support if your plan is not active."
            })),
        ));
    };

    Ok((
        StatusCode::OK,
        Json(json!({
            "found": true,
            "id": row.try_get::<Uuid,_>("id").map(|u| u.to_string()).unwrap_or_default(),
            "status": row.try_get::<String,_>("status").unwrap_or_default(),
            "plan_name": row.try_get::<Option<String>,_>("plan_name").unwrap_or(None),
            "purchasable_type": row.try_get::<String,_>("purchasable_type").unwrap_or_default(),
            "amount": row.try_get::<String,_>("amount").unwrap_or_else(|_| "0".to_string()),
            "currency": row.try_get::<String,_>("currency").unwrap_or_else(|_| "USD".to_string()),
            "login_url": "/login.html",
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>,_>("created_at")
                .map(|t| t.to_rfc3339())
                .unwrap_or_default(),
        })),
    ))
}

pub async fn list_checkout_sessions(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // What the operator's screen has to answer is "which plan did this workspace try to buy, and
    // what happened to it" — not a list of uuids. `purchasable_id` alone cannot answer that, so the
    // plan's own name/slug are joined in here, and the refusal's cause is lifted out of `metadata`
    // (the `provider_missing` arm writes `reason = payment_provider_not_configured`). A session whose
    // purchasable row is gone keeps its row and reads as unnamed rather than disappearing.
    let rows = sqlx::query(
        r#"SELECT cs.id, cs.provider_type, cs.purchasable_type, cs.purchasable_id::text,
                  cs.amount::text, cs.currency, cs.status, cs.provider_session_id, cs.created_at,
                  cs.metadata,
                  -- WHAT WAS ASKED FOR, even after the catalogue moved on. A refused attempt records
                  -- its slug in `metadata` and resolves `purchasable_id` only while the plan still
                  -- exists, so a customer's own payment history named it only from the join and read
                  -- "unnamed" for every attempt whose catalogue row was gone (measured 2026-11-18:
                  -- 7 of 25 rows on the operator workspace, one still carrying plan_slug=pro from
                  -- 2026-10-21 — the screen then printed "Your plan | 0.00"). The operator list
                  -- (admin_handler::list_checkout_requests) has read metadata->>'plan_slug' since
                  -- 2026-10-24; this is the same rule on the customer's own door.
                  -- NULLIF(btrim(..),'') matters: 6 of those 7 rows carry an EMPTY slug, and an empty
                  -- string would read as blank instead of as unnamed.
                  COALESCE(p.name, NULLIF(btrim(cs.metadata->>'plan_slug'), '')) AS plan_name,
                  COALESCE(p.slug, NULLIF(btrim(cs.metadata->>'plan_slug'), '')) AS plan_slug
           FROM checkout_sessions cs
           LEFT JOIN plans p
                  ON cs.purchasable_type = 'plan' AND p.id = cs.purchasable_id
           WHERE cs.tenant_id = $1
           ORDER BY cs.created_at DESC
           LIMIT 50"#,
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    let sessions: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<Uuid,_>("id").map(|u| u.to_string()).unwrap_or_default(),
                "provider_type": r.try_get::<String,_>("provider_type").unwrap_or_default(),
                "purchasable_type": r.try_get::<String,_>("purchasable_type").unwrap_or_default(),
                "purchasable_id": r.try_get::<Option<String>,_>("purchasable_id").unwrap_or(None),
                "amount": r.try_get::<String,_>("amount").unwrap_or_else(|_| "0".to_string()),
                "currency": r.try_get::<String,_>("currency").unwrap_or_else(|_| "USD".to_string()),
                "status": r.try_get::<String,_>("status").unwrap_or_default(),
                // What was being bought, named. `None` for a non-plan purchase or a plan row that
                // has since been deleted — the screen renders that as a dash, never as a bare uuid.
                "plan_name": r.try_get::<Option<String>,_>("plan_name").unwrap_or(None),
                "plan_slug": r.try_get::<Option<String>,_>("plan_slug").unwrap_or(None),
                // The recorded cause, when the arm that wrote the row left one.
                "reason": r
                    .try_get::<Option<Value>,_>("metadata")
                    .unwrap_or(None)
                    .and_then(|m| m.get("reason").and_then(|v| v.as_str()).map(|s| s.to_string())),
                "created_at": r
                    .try_get::<chrono::DateTime<chrono::Utc>,_>("created_at")
                    .map(|t| t.to_rfc3339())
                    .unwrap_or_default(),
            })
        })
        .collect();

    Ok(Json(json!({ "sessions": sessions })))
}

// ═════════════════════ Stripe: creating a checkout session ═════════════════════
//
// Kept to one outbound call so the whole thing is provable without a live Stripe account: the base
// URL honours `STRIPE_API_BASE` (default = production, so unset behaviour is byte-identical), which
// lets the proof harness point it at a local stub and assert the real request the app builds.
async fn create_stripe_session(
    tenant_id: Uuid,
    user_id: &str,
    plan_id: Uuid,
    plan_name: &str,
    price: f64,
    interval: &str,
    secret_key: &str,
) -> Result<(String, String), String> {
    let api_base = std::env::var("STRIPE_API_BASE")
        .unwrap_or_else(|_| "https://api.stripe.com".to_string())
        .trim_end_matches('/')
        .to_string();
    let origin = std::env::var("STRIPE_CHECKOUT_ORIGIN")
        .unwrap_or_else(|_| "https://app.funnelswift.net".to_string())
        .trim_end_matches('/')
        .to_string();

    // A RECURRING plan, so the session is a subscription rather than a one-off charge. `interval`
    // is the term the buyer chose: "month" (the only term this app could sell before 2026-10-24) or
    // "year", which is the annual price the public pricing page advertises.
    let form: Vec<(String, String)> = vec![
        ("mode".into(), "subscription".into()),
        ("line_items[0][quantity]".into(), "1".into()),
        ("line_items[0][price_data][currency]".into(), "usd".into()),
        (
            "line_items[0][price_data][unit_amount]".into(),
            format!("{}", (price * 100.0).round() as i64),
        ),
        (
            "line_items[0][price_data][recurring][interval]".into(),
            interval.to_string(),
        ),
        (
            "line_items[0][price_data][product_data][name]".into(),
            plan_name.to_string(),
        ),
        (
            "success_url".into(),
            format!("{origin}/checkout/success?session_id={{CHECKOUT_SESSION_ID}}"),
        ),
        ("cancel_url".into(), format!("{origin}/checkout/cancelled")),
        ("client_reference_id".into(), tenant_id.to_string()),
        // These two are what the webhook needs to change the right plan for the right customer. They
        // are set HERE and re-read from the (signature-verified) event, never trusted from a caller.
        ("metadata[tenant_id]".into(), tenant_id.to_string()),
        ("metadata[plan_id]".into(), plan_id.to_string()),
        ("metadata[user_id]".into(), user_id.to_string()),
    ];

    let resp = reqwest::Client::new()
        .post(format!("{api_base}/v1/checkout/sessions"))
        .bearer_auth(secret_key)
        .form(&form)
        .timeout(std::time::Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| format!("could not reach Stripe: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        // Never echo the key. Stripe's own message is safe and is what an operator needs.
        let msg = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("Stripe returned {status}"));
        return Err(format!("Stripe refused the session: {msg}"));
    }
    let parsed: Value =
        serde_json::from_str(&text).map_err(|e| format!("unreadable Stripe response: {e}"))?;
    let session_id = parsed
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let url = parsed
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if session_id.is_empty() || url.is_empty() {
        return Err("Stripe accepted the request but returned no session id/url".into());
    }
    Ok((url, session_id))
}

// ═════════════════════ Stripe: verifying a delivery ═════════════════════
//
// The contract is already DECIDED in this fleet (ADASwift ce26bee, ported to WorkflowSwift 6f005e5 and
// missedcallrespondr e408856): CONFIG -> PRESENCE -> AUTHENTICITY -> FRESHNESS, with the freshness arm
// last so an ancient stamp on a FORGED signature still reads as a verification failure. Do not
// re-decide the order or the tolerance.

/// Tolerance for the `t=` stamp, in seconds.
pub const DEFAULT_STRIPE_SIGNATURE_TOLERANCE_SECS: i64 = 300;

/// The configured tolerance, clamped so a typo cannot disable the arm entirely.
fn stripe_tolerance_secs() -> i64 {
    std::env::var("STRIPE_WEBHOOK_TOLERANCE_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(DEFAULT_STRIPE_SIGNATURE_TOLERANCE_SECS)
        .clamp(30, 86_400)
}

struct StripeRejection {
    reason: &'static str,
    http: StatusCode,
    audit_status: &'static str,
    detail: String,
}

/// Reads `t=`/`v1=` from the `Stripe-Signature` header. BOTH the verifier and the freshness arm read
/// the header through this, so they can never disagree about which bytes were signed.
fn stripe_signature_parts(signature: &str) -> (Option<&str>, Option<&str>) {
    let mut t = None;
    let mut v1 = None;
    for part in signature.split(',') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("t=") {
            if t.is_none() {
                t = Some(rest);
            }
        } else if let Some(rest) = part.strip_prefix("v1=") {
            if v1.is_none() {
                v1 = Some(rest);
            }
        }
    }
    (t, v1)
}

/// `None` means "no readable clock in this header".
fn stripe_signature_timestamp(signature: &str) -> Option<i64> {
    stripe_signature_parts(signature)
        .0
        .and_then(|t| t.parse::<i64>().ok())
}

fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// HMAC-SHA256 over `"{t}.{body}"`, compared in constant time.
fn verify_stripe_signature(body: &[u8], signature: &str, secret: &str) -> bool {
    let (t, v1) = stripe_signature_parts(signature);
    let (Some(t), Some(v1)) = (t, v1) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(t.as_bytes());
    mac.update(b".");
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    let Ok(provided) = hex::decode(v1) else {
        return false;
    };
    ct_eq_bytes(expected.as_slice(), &provided)
}

/// The ordered refusal decision. `None` means the delivery is acceptable.
fn stripe_rejection(
    secret: Option<&str>,
    signature: Option<&str>,
    signature_ok: bool,
    signed_at: Option<i64>,
    now: i64,
    tolerance_secs: i64,
) -> Option<StripeRejection> {
    // 1. CONFIG — nothing to verify against.
    if secret.map(|s| s.trim().is_empty()).unwrap_or(true) {
        return Some(StripeRejection {
            reason: "stripe_webhook_secret_not_configured",
            http: StatusCode::SERVICE_UNAVAILABLE,
            audit_status: "not_configured",
            detail: "No Stripe webhook signing secret is configured, so a delivery cannot be verified. Add it in the admin panel; nothing was changed.".into(),
        });
    }
    // 2. PRESENCE — a delivery with no signature at all.
    if signature.map(|s| s.trim().is_empty()).unwrap_or(true) {
        return Some(StripeRejection {
            reason: "stripe_signature_missing",
            http: StatusCode::UNAUTHORIZED,
            audit_status: "signature_failed",
            detail: "The Stripe-Signature header is missing. Nothing was changed.".into(),
        });
    }
    // 3. AUTHENTICITY — wrong secret or tampered body.
    if !signature_ok {
        return Some(StripeRejection {
            reason: "stripe_signature_verification_failed",
            http: StatusCode::UNAUTHORIZED,
            audit_status: "signature_failed",
            detail: "The signature does not match this delivery. Nothing was changed.".into(),
        });
    }
    // 4. FRESHNESS — last, so a forged AND ancient pair reads as a verification failure.
    if signed_at
        .map(|t| (now - t).abs() > tolerance_secs)
        .unwrap_or(true)
    {
        return Some(StripeRejection {
            reason: "stripe_signature_timestamp_out_of_tolerance",
            http: StatusCode::SERVICE_UNAVAILABLE,
            audit_status: "signature_failed",
            detail: format!(
                "The signed timestamp is outside the {tolerance_secs}s tolerance (a replayed delivery). Nothing was changed."
            ),
        });
    }
    None
}

/// Record a delivery. Returns `true` when this is the FIRST time this event has been seen.
async fn record_event(
    state: &AppState,
    event_id: &str,
    event_type: &str,
    status: &str,
    error: Option<&str>,
    tenant_id: Option<Uuid>,
    payload: &Value,
) -> Result<bool, sqlx::Error> {
    // The HTTP code is derived from the status rather than passed in, so the audit row and the
    // response can never disagree about what happened.
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payment_webhook_events (provider_type, event_id, event_type, status, http_status, error_message, tenant_id, payload, processed_at)
         VALUES ('stripe', $1, $2, $3,
                 CASE $3 WHEN 'processed' THEN 200 WHEN 'ignored' THEN 200 WHEN 'duplicate' THEN 200
                         WHEN 'signature_failed' THEN 401 WHEN 'not_configured' THEN 503 ELSE NULL END,
                 $4, $5, $6, CASE WHEN $3 IN ('processed','ignored','duplicate') THEN NOW() ELSE NULL END)
         ON CONFLICT (provider_type, event_id) DO NOTHING
         RETURNING id",
    )
    .bind(event_id)
    .bind(event_type)
    .bind(status)
    .bind(error)
    .bind(tenant_id)
    .bind(payload)
    .fetch_optional(&state.pool)
    .await?;
    Ok(inserted.is_some())
}

/// The free plan that belongs to the same product side as `current`, used when a subscription ends.
async fn free_plan_for(state: &AppState, current: Uuid) -> Option<Uuid> {
    sqlx::query_scalar(
        "SELECT f.id FROM plans f
          WHERE COALESCE(f.price, 0) = 0
            AND f.side = (SELECT side FROM plans WHERE id = $1)
          ORDER BY f.created_at LIMIT 1",
    )
    .bind(current)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
}

/// How long ago the delivery was signed, in whole seconds — reported so a refusal can be explained.
fn stripe_signature_age(signature: &str, now: i64) -> Option<i64> {
    stripe_signature_timestamp(signature).map(|t| now - t)
}

/// POST /api/v1/webhooks/stripe
///
/// Unauthenticated by necessity (Stripe cannot present a session token) and therefore verified by
/// signature instead. Everything it can change goes through `plan_handler::set_active_plan`, which is
/// also where a referred customer's movement is DATED and the affiliate's commission is settled — so
/// paying here is exactly what credits the affiliate.
pub async fn stripe_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<(StatusCode, Json<Value>)> {
    let signature = headers
        .get("Stripe-Signature")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let now = chrono::Utc::now().timestamp();

    // Which provider's secret? There is no session to name the tenant, so the delivery is matched to
    // an ACTIVE Stripe provider by trying its secret — the tenant is then established by the delivery
    // that actually verifies, never by a field the caller could have written.
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT tenant_id, webhook_secret FROM payment_providers
          WHERE provider_type = 'stripe' AND is_active = true
            AND webhook_secret IS NOT NULL AND webhook_secret <> ''
          ORDER BY created_at LIMIT 50",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut matched: Option<(Uuid, String)> = None;
    let mut any_secret = false;
    if let Some(sig) = signature.as_deref() {
        for (tenant_id, stored) in &rows {
            let Ok(plain) =
                crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, stored)
                    .await
            else {
                continue;
            };
            if plain.trim().is_empty() {
                continue;
            }
            any_secret = true;
            if matched.is_none() && verify_stripe_signature(&body, sig, &plain) {
                matched = Some((*tenant_id, plain));
            }
        }
    }
    // A configured secret whose ciphertext cannot be read still counts as configured, so the refusal
    // below reports "unreadable" rather than "not configured" — those need different fixes.
    if !any_secret && !rows.is_empty() {
        any_secret = true;
    }

    let ok = matched.is_some();
    let secret_for_decision: Option<&str> = if rows.is_empty() {
        None
    } else {
        Some("configured")
    };
    if let Some(rejection) = stripe_rejection(
        secret_for_decision,
        signature.as_deref(),
        ok,
        stripe_signature_timestamp(signature.as_deref().unwrap_or("")),
        now,
        stripe_tolerance_secs(),
    ) {
        // An unreadable secret is the one CONFIG case that is not "nothing configured".
        let reason = if !rows.is_empty() && !any_secret {
            "stripe_webhook_secret_unreadable"
        } else {
            rejection.reason
        };
        let audit_id = format!("rejected:{}", &hex::encode(Sha256::digest(&body[..]))[..32]);
        let parsed: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
        let _ = record_event(
            &state,
            &audit_id,
            parsed
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown"),
            rejection.audit_status,
            Some(reason),
            None,
            &parsed,
        )
        .await;
        if rejection.reason == "stripe_signature_timestamp_out_of_tolerance" {
            tracing::error!(
                signed_at = ?stripe_signature_timestamp(signature.as_deref().unwrap_or("")),
                age = ?stripe_signature_age(signature.as_deref().unwrap_or(""), now).map(|a| format!("{a}s")),
                tolerance = %format!("{}s", stripe_tolerance_secs()),
                "Stripe webhook REFUSED: {}",
                rejection.reason
            );
        } else {
            tracing::error!(reason = %reason, "Stripe webhook REFUSED — nothing was changed");
        }
        return Ok((
            rejection.http,
            Json(
                json!({"error": reason, "message": rejection.detail, "configured": !rows.is_empty()}),
            ),
        ));
    }

    let (tenant_id, _secret) = matched.expect("matched is Some when no rejection was returned");
    let event: Value = serde_json::from_slice(&body)
        .map_err(|e| AppError::BadRequest(format!("unreadable event body: {e}")))?;
    let event_id = event
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let event_type = event
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if event_id.is_empty() {
        return Err(AppError::BadRequest("event has no id".into()));
    }
    let object = event
        .pointer("/data/object")
        .cloned()
        .unwrap_or_else(|| json!({}));

    // Idempotency: the provider retries for days, so the FIRST delivery wins and every later one is
    // recorded as a duplicate without touching a plan.
    let first_time = record_event(
        &state,
        &event_id,
        &event_type,
        "processing",
        None,
        Some(tenant_id),
        &event,
    )
    .await?;
    if !first_time {
        // A ROW THAT NEVER FINISHED IS NOT A DUPLICATE (2026-12-11). The claim and the fulfilment are
        // not one transaction, so a crash or a transient error after the claim leaves the row in
        // 'processing', and a failed fulfilment records 'error'. This arm used to answer
        // {"status":"duplicate"} to those rows — meaning the provider's retry was swallowed and a
        // customer who paid could lose the plan for good. Only a terminal outcome is a duplicate now;
        // anything else falls through and re-runs the (idempotent) fulfilment.
        let prior: Option<String> = sqlx::query_scalar(
            "SELECT status FROM payment_webhook_events WHERE provider_type = 'stripe' AND event_id = $1",
        )
        .bind(&event_id)
        .fetch_optional(&state.pool)
        .await?;
        match prior.as_deref() {
            Some("processed") | Some("ignored") => {
                return Ok((
                    StatusCode::OK,
                    Json(json!({"status": "duplicate", "event_id": event_id})),
                ))
            }
            other => {
                tracing::warn!(
                    event_id = %event_id,
                    prior_status = ?other,
                    "stripe webhook: re-running an event whose fulfilment never reached a terminal status"
                );
            }
        }
    }

    let meta_tenant = object
        .pointer("/metadata/tenant_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .or_else(|| {
            object
                .get("client_reference_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
        })
        .unwrap_or(tenant_id);
    let meta_plan = object
        .pointer("/metadata/plan_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    // THE TERM THAT WAS PAID FOR (2026-11-10, migration 125). `checkout/create` writes the interval it
    // charged into `checkout_sessions.metadata->>'billing_cycle'`; before migration 125 the activated
    // subscription stored no term at all, so a customer who PAID for a year was recorded monthly and
    // the operator's invoice would say so. Read from OUR OWN row (never from the provider payload,
    // which the customer cannot alter and which may not carry it), and stay silent when it is absent.
    let stripe_session_id = object.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let paid_term: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT metadata->>'billing_cycle' FROM checkout_sessions
          WHERE provider_type = 'stripe' AND provider_session_id = $1",
    )
    .bind(stripe_session_id)
    .fetch_optional(&state.pool)
    .await?
    .flatten();

    let outcome: Result<&str, String> = match event_type.as_str() {
        "checkout.session.completed" => match meta_plan {
            Some(plan_id) => match crate::handlers::plan_handler::set_active_plan(
                &state.pool,
                meta_tenant,
                plan_id,
                paid_term.as_deref(),
            )
            .await
            {
                Ok((_, slug)) => {
                    let _ = sqlx::query(
                        "UPDATE checkout_sessions SET status = 'completed', webhook_event_id = $1, webhook_received_at = NOW(), updated_at = NOW()
                          WHERE provider_type = 'stripe' AND provider_session_id = $2",
                    )
                    .bind(&event_id)
                    .bind(object.get("id").and_then(|v| v.as_str()).unwrap_or(""))
                    .execute(&state.pool)
                    .await;
                    // A PURCHASE TELLS THE CRM (kanban t_8f9e1bba). The plan committed above, so
                    // the buyer's card in the workspace's CoreSwift CRM now carries the tag
                    // "FunnelSwift Customer". BEST EFFORT and fire-and-forget: a CRM card must never
                    // fail, delay or unseat a plan that has already been paid for. The HUB workspace
                    // is resolved by slug inside the caller — this app's tenant id names a DIFFERENT
                    // company in the hub, so it can never be sent as the hub tenant.
                    let plan_name: String =
                        sqlx::query_scalar("SELECT name FROM plans WHERE id = $1")
                            .bind(plan_id)
                            .fetch_optional(&state.pool)
                            .await
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| slug.clone());
                    let charged: Option<String> = sqlx::query_scalar::<_, String>(
                        "SELECT amount::text FROM checkout_sessions \
                          WHERE provider_type = 'stripe' AND provider_session_id = $1",
                    )
                    .bind(stripe_session_id)
                    .fetch_optional(&state.pool)
                    .await
                    .ok()
                    .flatten();
                    crate::coreswift::spawn_purchase_push(
                        state.pool.clone(),
                        meta_tenant,
                        state.coreswift_url.clone(),
                        state.internal_sync_key.clone(),
                        crate::coreswift::PurchaseNotice {
                            purchase_id: if stripe_session_id.is_empty() {
                                event_id.clone()
                            } else {
                                stripe_session_id.to_string()
                            },
                            plan_slug: slug.clone(),
                            plan_name,
                            billing_cycle: paid_term.clone(),
                            amount: charged,
                            stripe_event_id: Some(event_id.clone()),
                            checkout_session_id: if stripe_session_id.is_empty() {
                                None
                            } else {
                                Some(stripe_session_id.to_string())
                            },
                        },
                    );
                    tracing::info!(
                        event = %event_id, tenant = %meta_tenant, plan = %slug,
                        "STRIPE: payment completed — plan activated, movement dated, affiliate settled"
                    );
                    Ok("plan_activated")
                }
                Err(e) => Err(format!("could not activate the plan: {e}")),
            },
            None => Err("completed session carried no plan_id in its metadata".into()),
        },
        // Stripe tells us a subscription ended: the customer has left a paying plan. This is the
        // downgrade the affiliate's dashboard has to see, dated, or their earnings keep looking real.
        "customer.subscription.deleted" | "customer.subscription.paused" => {
            let current: Option<Uuid> = sqlx::query_scalar(
                "SELECT tps.plan_id FROM tenant_plan_subscriptions tps
                  WHERE tps.tenant_id = $1 AND tps.status = 'active'
                  ORDER BY tps.start_date DESC LIMIT 1",
            )
            .bind(meta_tenant)
            .fetch_optional(&state.pool)
            .await?;
            let free = match current {
                Some(c) => free_plan_for(&state, c).await,
                None => None,
            };
            match free {
                Some(free_id) => {
                    match crate::handlers::plan_handler::set_active_plan(
                        &state.pool,
                        meta_tenant,
                        free_id,
                        None,
                    )
                    .await
                    {
                        Ok((_, slug)) => {
                            tracing::info!(event = %event_id, tenant = %meta_tenant, plan = %slug,
                                "STRIPE: subscription ended — downgraded, movement dated, commission reversed");
                            Ok("plan_downgraded")
                        }
                        Err(e) => Err(format!("could not downgrade: {e}")),
                    }
                }
                None => Err("no free plan to fall back to".into()),
            }
        }
        "checkout.session.expired" => {
            let _ = sqlx::query(
                "UPDATE checkout_sessions SET status = 'expired', webhook_event_id = $1, webhook_received_at = NOW(), updated_at = NOW()
                  WHERE provider_type = 'stripe' AND provider_session_id = $2 AND status = 'pending'",
            )
            .bind(&event_id)
            .bind(object.get("id").and_then(|v| v.as_str()).unwrap_or(""))
            .execute(&state.pool)
            .await;
            Ok("session_expired")
        }
        _ => Ok("ignored"),
    };

    match outcome {
        Ok(what) => {
            let _ = sqlx::query(
                "UPDATE payment_webhook_events SET status = $1, http_status = 200, processed_at = NOW()
                  WHERE provider_type = 'stripe' AND event_id = $2",
            )
            .bind(if what == "ignored" { "ignored" } else { "processed" })
            .bind(&event_id)
            .execute(&state.pool)
            .await;
            Ok((
                StatusCode::OK,
                Json(json!({"status": what, "event_id": event_id})),
            ))
        }
        Err(e) => {
            tracing::error!(event = %event_id, event_type = %event_type, error = %e, "Stripe webhook could NOT be applied");
            let _ = sqlx::query(
                "UPDATE payment_webhook_events SET status = 'error', http_status = 500, error_message = $1, processed_at = NOW()
                  WHERE provider_type = 'stripe' AND event_id = $2",
            )
            .bind(&e)
            .bind(&event_id)
            .execute(&state.pool)
            .await;
            // A 500 tells Stripe to retry, which is right for a transient failure.
            Ok((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "webhook_not_applied", "message": e})),
            ))
        }
    }
}

// ═════════════════════ Verifying the operator's payment key ═════════════════════
//
// kanban t_6a192c06. Until this route existed, the fleet's ONLY way to learn that a payment key was
// wrong, truncated or from another account was for a CUSTOMER to press Upgrade and receive the 424
// that carries Stripe's refusal. `payment_providers` is empty in every app (measured 2026-10-15), so
// every purchase refuses `payment_provider_not_configured` — and an operator pasting a key had no way
// to check it before it mattered. This route makes the key verifiable at the moment it is pasted.
//
// The check is a READ: Stripe's `GET /v1/balance`. It moves no money and creates no Stripe object.
//
// One body shape, `{ "api_key": "<key>" }`, and both arms are useful:
//   * `api_key` non-empty -> test THAT key. It is never stored, never logged and never echoed (only
//     [`crate::security::provider_key_crypto::mask`]-ed), so a typo cannot overwrite a working
//     credential the way a Save would. This is the button beside the Save form.
//   * `api_key` empty/absent -> test the key STORED for this workspace, resolved exactly as a purchase
//     resolves it ([`resolve_plan_provider`]: the workspace's own active row first, then the platform
//     operator's). This is the per-row button.
//
// Every refusal is a 4xx class JSON body, never a 502: a CDN replaces a 502 body and the operator
// would lose the reason, which is the same rule [`create_checkout_session`] follows.
pub async fn test_payment_provider(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider_type): Path<String>,
    payload: Option<Json<Value>>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let provider = provider_type.trim().to_ascii_lowercase();
    let supplied = payload
        .as_ref()
        .and_then(|j| j.0.get("api_key"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let (key, source) = if !supplied.is_empty() {
        (supplied, "supplied")
    } else {
        let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
        let resolved = resolve_plan_provider(&state, tenant_id).await?;
        let Some((row_tenant, row_provider)) = resolved else {
            return Ok((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "ok": false,
                    "error": "payment_provider_not_configured",
                    "reason": "payment_provider_not_configured",
                    "message": "No payment provider is stored for this workspace or for the platform, so there is no stored key to test. Paste a key and press Test key, or save one first.",
                })),
            ));
        };
        if provider != row_provider.to_ascii_lowercase() {
            return Ok((
                StatusCode::NOT_FOUND,
                Json(json!({
                    "ok": false,
                    "error": "payment_provider_not_stored",
                    "reason": "payment_provider_not_stored",
                    "message": format!(
                        "The stored provider for this workspace is '{row_provider}', not '{provider}', so there is no '{provider}' key to test."
                    ),
                })),
            ));
        }
        let stored: Option<String> = sqlx::query_scalar(
            "SELECT api_key FROM payment_providers \
             WHERE tenant_id = $1 AND provider_type = $2 AND is_active = true \
             ORDER BY created_at LIMIT 1",
        )
        .bind(row_tenant)
        .bind(&row_provider)
        .fetch_optional(&state.pool)
        .await?;
        match stored
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            Some(s) => {
                let plain =
                    crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, &s)
                        .await?;
                (plain, "stored")
            }
            None => {
                return Ok((
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "ok": false,
                        "error": "payment_provider_not_configured",
                        "reason": "payment_provider_not_configured",
                        "message": format!(
                            "The stored '{row_provider}' provider row carries no key, so there is nothing to test. Paste the key and press Save first."
                        ),
                    })),
                ));
            }
        }
    };

    // Stay in step with `create_checkout_session`: whatever that arm will not sell through, this one
    // must not claim to have verified.
    if provider != "stripe" {
        return Ok((
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({
                "ok": false,
                "error": "checkout_not_implemented",
                "provider": provider,
                "reason": "checkout_not_implemented",
                "message": format!(
                    "'{provider}' cannot be verified: only Stripe is implemented for checkout in this app, so a key for any other provider would be accepted here and then fail at the buy button."
                ),
            })),
        ));
    }

    let api_base = std::env::var("STRIPE_API_BASE")
        .unwrap_or_else(|_| "https://api.stripe.com".to_string())
        .trim_end_matches('/')
        .to_string();
    let masked = crate::security::provider_key_crypto::mask(&key);

    let sent = reqwest::Client::new()
        .get(format!("{api_base}/v1/balance"))
        .bearer_auth(&key)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await;
    let resp = match sent {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(provider = %provider, key_source = source, error = %e, "payment key test could not reach the provider");
            return Ok((
                StatusCode::FAILED_DEPENDENCY,
                Json(json!({
                    "ok": false,
                    "error": "provider_unreachable",
                    "provider": provider,
                    "key_source": source,
                    "api_key_masked": masked,
                    "reason": "provider_unreachable",
                    "message": format!("Could not reach Stripe at all: {e}"),
                })),
            ));
        }
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();

    if status.is_success() {
        // Stripe's /v1/balance answers `{ "object": "balance", "livemode": <bool>, ... }`. Only
        // `livemode` is read, and reporting it is most of the value: a TEST-mode key is a working key
        // that will never charge anybody, and mistaking one for the other is the exact mistake this
        // route exists to prevent.
        let live = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("livemode").and_then(|b| b.as_bool()));
        let message = match live {
            Some(true) => {
                "Stripe accepted the key and it is a LIVE key — a real customer can be charged."
                    .to_string()
            }
            Some(false) => {
                "Stripe accepted the key but it is a TEST-mode key — no customer will ever be charged. Replace it with the live key before selling.".to_string()
            }
            None => "Stripe accepted the key.".to_string(),
        };
        return Ok((
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "provider": provider,
                "key_source": source,
                "livemode": live,
                "api_key_masked": masked,
                "message": message,
            })),
        ));
    }

    // Never echo the key. Stripe's own sentence is safe and is the whole point of the route.
    let msg = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("Stripe returned {status}"));
    tracing::warn!(provider = %provider, key_source = source, http = %status, "payment key was REFUSED by the provider");
    Ok((
        StatusCode::FAILED_DEPENDENCY,
        Json(json!({
            "ok": false,
            "error": "provider_refused",
            "provider": provider,
            "key_source": source,
            "api_key_masked": masked,
            "reason": "provider_refused",
            "message": format!("Stripe refused the key: {msg}"),
        })),
    ))
}

/// Is this a URL a browser can be sent to in order to pay?
///
/// `plans.purchase_url` is typed in by an operator, so a typo must REFUSE the sale rather than send
/// a buyer somewhere broken or insecure. https only (a payment page over plain http is a downgrade
/// worth refusing), a host with a dot in it, and no whitespace anywhere — enough to catch the two
/// mistakes an operator actually makes (a bare `stripe.com/pay` with no scheme, a pasted line with a
/// trailing space or a newline in the middle) without pretending to be a URL parser.
pub(crate) fn is_hosted_payment_url(raw: &str) -> bool {
    let u = raw.trim();
    let Some(rest) = u.strip_prefix("https://") else {
        return false;
    };
    if u.contains(char::is_whitespace) {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && host.contains('.')
}

/// File the tier a customer pressed "Upgrade" for as an OPEN plan request the operator can act on.
///
/// Returns `Some({"id","plan_slug","plan_name","already_open"})` when a request exists — the row just
/// written, or the one already open for that tier — and `None` when it could not be written.
/// BEST-EFFORT by design: the caller is already answering a 503, so a bookkeeping failure must never
/// turn a refusal into a 500. It is logged instead.
///
/// The row is the SAME shape `plan_request_handler::create` writes for the customer's own "Request
/// the plan" button (`plan_requests`, one open row per (tenant, plan_slug)), because that is what the
/// operator's Plan requests queue lists and what its Resolve arm reads to switch the workspace onto
/// the tier. It is inserted directly rather than through that handler so no receipt mail is queued:
/// this path charged nothing, and a second "we got your request" mail would be noise on top of the
/// screen the customer is already reading.
struct UpgradeAsk<'a> {
    tenant_id: Uuid,
    user_id: Option<Uuid>,
    requested_by: &'a str,
    plan_slug: &'a str,
    plan_name: &'a str,
    plan_price: f64,
    /// WHICH TERM THE BUYER ASKED FOR (2026-11-12), `"month"` or `"year"`. The console and the till
    /// have carried the term since 2026-10-24 — `checkout_sessions.metadata` records it and the sale
    /// is priced from `annual_price` — but this row was written with `plan_requests`' own default
    /// (`'monthly'`), so a yearly ask reached the operator's queue labelled monthly. Measured live:
    /// a `billing_cycle: "year"` press for suite recorded `amount 290.00` and `billing_cycle "year"`
    /// on the session while the request row read `monthly`.
    billing_cycle: &'a str,
    /// The hosted payment page the buyer was handed to, when the plan carries one.
    payment_link: Option<&'a str>,
    /// WHY THE ASK WAS FILED, spoken verbatim in the operator alert and in the row note.
    /// Two arms file an ask automatically and they fail for different reasons: no provider is
    /// configured, or (2026-11-19) a provider EXISTS and REFUSED the session. Reusing the
    /// "no payment provider is configured" sentence for the second told the operator a provider was
    /// missing while one was present with an unusable key — the exact wrong repair.
    filed_because: &'a str,
}

async fn record_upgrade_request(db: &sqlx::PgPool, ask: UpgradeAsk<'_>) -> Option<Value> {
    let UpgradeAsk {
        tenant_id,
        user_id,
        requested_by,
        plan_slug,
        plan_name,
        plan_price,
        billing_cycle,
        payment_link,
        filed_because,
    } = ask;
    let open: Option<Uuid> = match sqlx::query_scalar(
        "SELECT id FROM plan_requests \
          WHERE tenant_id = $1 AND plan_slug = $2 AND status IN ('open','contacted') \
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(tenant_id)
    .bind(plan_slug)
    .fetch_optional(db)
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("checkout/create: could not look for an open plan request: {e:?}");
            return None;
        }
    };

    if let Some(id) = open {
        // The newest press wins the TERM on an ask that is still open: the buy is the same plan, and
        // the operator must seat the term the customer last chose, not the one they chose first.
        if let Err(e) = sqlx::query(
            "UPDATE plan_requests SET billing_cycle = $2, updated_at = now() \
              WHERE id = $1 AND billing_cycle <> $2",
        )
        .bind(id)
        .bind(billing_cycle)
        .execute(db)
        .await
        {
            tracing::error!("checkout/create: could not refresh the open request's term: {e:?}");
        }
        return Some(json!({
            "id": id.to_string(),
            "plan_slug": plan_slug,
            "plan_name": plan_name,
            "billing_cycle": billing_cycle,
            "already_open": true,
        }));
    }

    let unit = if matches!(billing_cycle, "year" | "yearly" | "annual") {
        "year"
    } else {
        "month"
    };
    let written: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
        "INSERT INTO plan_requests (tenant_id, user_id, requested_by, plan_slug, plan_name, note, \
                                    billing_cycle) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(requested_by)
    .bind(plan_slug)
    .bind(plan_name)
    .bind(format!(
        "This workspace pressed Upgrade on the {plan_name} plan (${plan_price:.0}/{unit}); \
         {filed_because}, so nothing was charged and nothing can be billed. Filed \
         automatically by the checkout refusal arm, so the ask survives even if the customer closes \
         the tab. Resolving this request seats the workspace on the plan.{}",
        match payment_link {
            Some(url) => format!(
                " A hosted payment link for this plan ({url}) was opened for the buyer, so CHECK FOR \
                 THE PAYMENT before resolving: a hosted link tells this installation nothing, and \
                 the workspace is only seated when this request is resolved."
            ),
            None => String::new(),
        }
    ))
    .bind(billing_cycle)
    .fetch_one(db)
    .await;

    match written {
        Ok(id) => {
            // TELL THE OPERATOR (2026-11-09): this arm files the ask automatically when a customer
            // presses Upgrade and no payment provider is configured, so it is the second common way
            // a paid ask arrives. Best effort — the row is already on record.
            if let Err(e) = crate::email::send_plan_request_operator_alert(
                db,
                tenant_id,
                id,
                plan_name,
                requested_by,
                &format!("Filed when the customer pressed Upgrade and {filed_because}."),
            )
            .await
            {
                tracing::warn!(
                    plan = %plan_slug, tenant = %tenant_id,
                    "checkout: plan-request operator alert was not sent: {e}"
                );
            }
            Some(json!({
                "id": id.to_string(),
                "plan_slug": plan_slug,
                "plan_name": plan_name,
                "already_open": false,
            }))
        }
        Err(e) => {
            tracing::error!("checkout/create: could not file the plan request: {e:?}");
            None
        }
    }
}
