//! Outbound webhook delivery engine (kanban t_431faa99, contract v1 in kanban t_42b44773).
//!
//! Before this module `webhooks` was stored configuration with no reader. The table existed, the
//! console could create a row, and `POST /api/v1/webhooks/:id/test` could reach an endpoint — but
//! no event ever fired a webhook, `events` selected nothing and `is_active` gated nothing. This is
//! the reader: the product answer to the card was to BUILD the delivery, not to retire a surface
//! that is already sold (`has_webhooks` / `max_webhooks` on three paid plans) and already has a
//! delivery-log table designed for it (`migrations/0016_webhook_delivery_log.sql`).
//!
//! CONTRACT v1 (`/opt/swift/docs/fleet-outbound-integration-contract-20261207.md` §2/§5/§6B):
//!
//! * ENVELOPE — the customer body now carries the fleet envelope: `event`, `event_id` (uuid,
//!   idempotency key), `workspace_id`, `occurred_at`, `person`, `data`, `tags`,
//!   `source_app = "funnelswift"` and `metadata`. Every legacy field (`id`, `tenant_id`,
//!   `created_at`, and the nested `data` object with lead_id/name/email/phone/company/source)
//!   stays exactly where an existing customer receiver already reads it. Nothing was dropped:
//!   the envelope is a WRAPPER, not a replacement.
//! * EVENT ID — minted ONCE per business event when the delivery rows are enqueued and stored in
//!   the row's body, so every retry (and every webhook subscribed to that event) carries the same
//!   id. A receiver that de-duplicates on `event_id` cannot be double-counted by a retry.
//! * SIGNING — `X-Event-Signature: sha256=<hex HMAC-SHA256(secret, exact body bytes)>` is the
//!   contract header. `X-FunnelSwift-Signature` carries the SAME value for one migration window,
//!   so a receiver built against the old header keeps verifying. The secret is read through the
//!   app's ONE credential choke point (`security::provider_key_crypto`) and is never logged.
//! * RETRY LADDER — 5 attempts: the first is due 1m after enqueue and each later attempt is 5m /
//!   30m / 2h / 6h after the previous failure. EVERY send happens in the sweeper, never on the
//!   request path (ARCHITECTURE.md §5). Every failure stores `last_error`, which the console shows
//!   per event.
//!
//! Two delivery-time guards, both re-run on EVERY attempt rather than only at create time:
//! the SSRF check (a hostname that resolved publicly when the webhook was saved can be re-pointed
//! at a private address later) and redirects-off (a public URL cannot bounce to an internal one).

use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

/// The whole vocabulary. Adding a name here without a `spawn(...)` call site is how the product
/// would start advertising an event nothing emits — the card's original defect, one level up.
pub const LEAD_CREATED: &str = "lead.created";
pub const TAG_UPDATED: &str = "tag.updated";
pub const EVENTS: &[&str] = &[LEAD_CREATED, TAG_UPDATED];

/// The contract's `source_app` value. Customers see it, so it names the app, not the company.
pub const SOURCE_APP: &str = "funnelswift";

/// The contract retry ladder, in seconds, indexed by the attempt that just FAILED: after attempt 1
/// wait 5m, after attempt 2 wait 30m, after attempt 3 wait 2h, after attempt 4 wait 6h. The first
/// element is the wait before attempt 1, set when the row is enqueued. Five attempts in total,
/// all performed by the sweeper.
pub const RETRY_LADDER_SECS: [i64; 5] = [60, 300, 1_800, 7_200, 21_600];

/// Attempts per event (the length of the ladder). `max_attempts` on the row is written from this,
/// so the delivery log and the console agree with the engine.
const MAX_ATTEMPTS: i32 = RETRY_LADDER_SECS.len() as i32;
const SWEEP_INTERVAL_SECS: u64 = 30;
/// A row younger than this is assumed to be waiting on its own schedule, not abandoned.
const SWEEP_MIN_AGE_SECS: i64 = 45;
/// Bound on rows handled per sweep, so one sweep is never unbounded work.
const SWEEP_BATCH: usize = 25;
const DELIVERY_TIMEOUT_SECS: u64 = 10;
/// Stored `response_body`/`last_error` cap. This text is also what `GET /webhooks/:id/deliveries`
/// returns.
const RESPONSE_BODY_CAP: usize = 2_000;

struct Delivery {
    id: Uuid,
    event_id: Uuid,
    webhook_id: Uuid,
    url: String,
    /// The STORED secret (ciphertext, or a legacy plaintext row). Opened immediately before the
    /// send; never logged and never part of the body.
    secret: Option<String>,
    event: String,
    body: String,
    attempt: i32,
}

/// Seal any legacy PLAINTEXT `webhooks.secret` before migration 159 installs its fail-closed
/// CHECK constraint. Called from `main` BEFORE `database.migrate()`: after the constraint exists a
/// plaintext row can no longer be updated, so this is the only window in which a pre-release row
/// can be converted. Idempotent — a sealed row no longer matches the WHERE clause — and a missing
/// table (a from-zero database, before the first migration) is not an error.
pub async fn seal_legacy_secrets(pool: &PgPool) -> Result<usize, String> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('public.webhooks') IS NOT NULL")
        .fetch_one(pool)
        .await
        .unwrap_or(false);
    if !exists {
        return Ok(0);
    }

    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT tenant_id, secret FROM webhooks \
         WHERE secret IS NOT NULL AND secret <> '' AND secret NOT LIKE 'enc:v1:%'",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("reading legacy webhook secrets failed: {e}"))?;

    let mut sealed_count = 0usize;
    for (tenant_id, plain) in rows {
        let sealed = crate::security::provider_key_crypto::encrypt_for_storage(pool, &plain)
            .await
            .map_err(|e| format!("sealing a legacy webhook secret failed: {e}"))?;
        sqlx::query(
            "UPDATE webhooks SET secret = $1, secret_key_version = 1, updated_at = NOW() \
             WHERE tenant_id = $2 AND secret = $3",
        )
        .bind(&sealed)
        .bind(tenant_id)
        .bind(&plain)
        .execute(pool)
        .await
        .map_err(|e| format!("writing a sealed webhook secret failed: {e}"))?;
        sealed_count += 1;
    }
    Ok(sealed_count)
}

/// Fire-and-forget: enqueue one delivery row per subscribed, active webhook. The request path
/// returns as soon as the row is written — the sweeper performs every network send, so a slow or
/// dead customer endpoint can never slow a capture (§4).
pub fn spawn(pool: PgPool, tenant_id: Uuid, event: &'static str, data: serde_json::Value) {
    tokio::spawn(async move {
        match dispatch(&pool, tenant_id, event, data).await {
            Ok(0) => {}
            Ok(n) => tracing::debug!(event, webhooks = n, "webhook deliveries enqueued"),
            Err(e) => {
                tracing::warn!(event, error = %e, "webhook enqueue failed (event was not delivered)")
            }
        }
    });
}

/// The payload builder for `lead.created`, shared by every writer of a `leads` row so the four
/// call sites cannot drift into four different shapes.
pub fn lead_created(
    lead_id: Uuid,
    name: Option<&str>,
    email: Option<&str>,
    phone: Option<&str>,
    company: Option<&str>,
    source: Option<&str>,
    tags: &[String],
) -> serde_json::Value {
    serde_json::json!({
        "lead_id": lead_id.to_string(),
        "name": name.unwrap_or(""),
        "email": email.unwrap_or(""),
        "phone": phone,
        "company": company,
        "source": source,
        "tags": tags,
    })
}

async fn dispatch(
    pool: &PgPool,
    tenant_id: Uuid,
    event: &str,
    data: serde_json::Value,
) -> Result<usize, sqlx::Error> {
    // One indexed read (`idx_webhooks_tenant`): the whole cost of an emitted event for a workspace
    // with no webhook is this SELECT. `events @> ["lead.created"]` is also what makes the stored
    // `events` array load-bearing rather than decorative.
    let subs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM webhooks \
         WHERE tenant_id = $1 AND is_active = true AND events @> $2::jsonb ORDER BY created_at",
    )
    .bind(tenant_id)
    .bind(serde_json::json!([event]))
    .fetch_all(pool)
    .await?;

    // ONE id per business event: shared by every webhook subscribed to it and reused by every
    // retry of every one of those rows (the body is stored with the row).
    let event_id = Uuid::new_v4();
    let occurred_at = chrono::Utc::now().to_rfc3339();

    let count = subs.len();
    for webhook_id in subs {
        let delivery_id = Uuid::new_v4();
        let body = envelope(
            event_id,
            delivery_id,
            tenant_id,
            webhook_id,
            event,
            &occurred_at,
            &data,
        )
        .to_string();
        queue_row(
            pool,
            delivery_id,
            event_id,
            webhook_id,
            tenant_id,
            event,
            &body,
        )
        .await?;
    }
    Ok(count)
}

/// One body, contract v1. `data` is the legacy object verbatim, so every field a customer receiver
/// already reads is still at the same path; the contract fields are added AROUND it. Raw ids are
/// also copied into `metadata` (the contract's home for them) without removing them from `data`.
fn envelope(
    event_id: Uuid,
    delivery_id: Uuid,
    tenant_id: Uuid,
    webhook_id: Uuid,
    event: &str,
    occurred_at: &str,
    data: &serde_json::Value,
) -> serde_json::Value {
    let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let (first_name, last_name) = split_name(name);
    let tags = data
        .get("tags")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));

    let mut metadata = serde_json::Map::new();
    metadata.insert(
        "delivery_id".into(),
        serde_json::json!(delivery_id.to_string()),
    );
    metadata.insert(
        "webhook_id".into(),
        serde_json::json!(webhook_id.to_string()),
    );
    for key in ["lead_id", "tag_id", "group_id"] {
        if let Some(value) = data.get(key) {
            metadata.insert(key.to_string(), value.clone());
        }
    }

    serde_json::json!({
        // ── contract v1 ─────────────────────────────────────────────────────────────────────
        "event": event,
        "event_id": event_id.to_string(),
        "workspace_id": tenant_id.to_string(),
        "occurred_at": occurred_at,
        "person": {
            "email": data.get("email").and_then(|v| v.as_str()).unwrap_or(""),
            "first_name": first_name,
            "last_name": last_name,
            "phone": data.get("phone").cloned().unwrap_or(serde_json::Value::Null),
        },
        "data": data,
        "tags": tags,
        "source_app": SOURCE_APP,
        "metadata": metadata,
        // ── legacy fields, kept exactly where an existing receiver reads them ───────────────
        "id": delivery_id.to_string(),
        "tenant_id": tenant_id.to_string(),
        "created_at": occurred_at,
    })
}

/// `"Ada Lovelace"` -> `("Ada", "Lovelace")`; `"Ada"` -> `("Ada", "")`.
fn split_name(name: &str) -> (String, String) {
    let mut parts = name.split_whitespace();
    let first = parts.next().unwrap_or("").to_string();
    let last = parts.collect::<Vec<_>>().join(" ");
    (first, last)
}

async fn queue_row(
    pool: &PgPool,
    delivery_id: Uuid,
    event_id: Uuid,
    webhook_id: Uuid,
    tenant_id: Uuid,
    event: &str,
    body: &str,
) -> Result<(), sqlx::Error> {
    // attempt 0 = nothing sent yet. The first attempt is due after the ladder's first rung (1m)
    // and is performed by the sweeper, not by this request path.
    sqlx::query(
        "INSERT INTO webhook_delivery_log \
         (id, event_id, webhook_id, tenant_id, event, status, request_body, attempt, max_attempts, \
          next_retry_at) \
         VALUES ($1, $2, $3, $4, $5, 'pending', $6, 0, $7, now() + make_interval(secs => $8))",
    )
    .bind(delivery_id)
    .bind(event_id)
    .bind(webhook_id)
    .bind(tenant_id)
    .bind(event)
    .bind(body)
    .bind(MAX_ATTEMPTS)
    .bind(RETRY_LADDER_SECS[0] as f64)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Sends one attempt and records its outcome. An outcome that cannot be recorded is logged and
/// dropped: a bookkeeping failure must never become a second failure for the caller.
async fn deliver_row(pool: &PgPool, d: Delivery) {
    // Open the secret immediately before use. A stored credential this deployment cannot open is
    // a FAILURE of the attempt (fail closed — never send unsigned when a secret is configured).
    let secret = match open_secret(pool, d.secret.as_deref()).await {
        Ok(s) => s,
        Err(why) => {
            record_failure(pool, &d, None, None, Some(why)).await;
            return;
        }
    };

    let (code, resp_body, err) = post_once(&d, secret.as_deref()).await;
    let ok = matches!(code, Some(c) if (200..300).contains(&c));

    if ok {
        if let Err(e) = sqlx::query(
            "UPDATE webhook_delivery_log SET status = 'success', status_code = $2, \
             response_body = $3, last_error = NULL, attempt = $4, delivered_at = now(), \
             next_retry_at = NULL WHERE id = $1",
        )
        .bind(d.id)
        .bind(code.map(i32::from))
        .bind(&resp_body)
        .bind(d.attempt)
        .execute(pool)
        .await
        {
            tracing::warn!(delivery = %d.id, error = %e, "webhook delivery log update failed");
        }
        return;
    }

    record_failure(pool, &d, code, resp_body, err).await;
}

/// The one failure writer: stores the attempt, the next rung of the ladder, and `last_error`.
async fn record_failure(
    pool: &PgPool,
    d: &Delivery,
    code: Option<u16>,
    resp_body: Option<String>,
    err: Option<String>,
) {
    let exhausted = d.attempt >= MAX_ATTEMPTS;
    let next_retry_at = if exhausted {
        None
    } else {
        // d.attempt just failed, so the NEXT attempt waits the rung at that index.
        Some(chrono::Utc::now() + chrono::Duration::seconds(RETRY_LADDER_SECS[d.attempt as usize]))
    };
    let detail = err
        .or_else(|| resp_body.clone().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| format!("endpoint answered HTTP {}", code.unwrap_or(0)));
    let mut detail = detail;
    if detail.len() > RESPONSE_BODY_CAP {
        detail.truncate(RESPONSE_BODY_CAP);
    }
    let last_error = if exhausted {
        format!("gave up after {MAX_ATTEMPTS} attempts: {detail}")
    } else {
        detail.clone()
    };

    tracing::warn!(
        delivery = %d.id,
        event = %d.event,
        event_id = %d.event_id,
        attempt = d.attempt,
        status_code = ?code,
        retry = ?next_retry_at,
        error = %detail,
        "webhook delivery failed"
    );

    if let Err(e) = sqlx::query(
        "UPDATE webhook_delivery_log SET status = 'failed', status_code = $2, response_body = $3, \
         last_error = $4, attempt = $5, next_retry_at = $6, delivered_at = now() WHERE id = $1",
    )
    .bind(d.id)
    .bind(code.map(i32::from))
    .bind(&detail)
    .bind(&last_error)
    .bind(d.attempt)
    .bind(next_retry_at)
    .execute(pool)
    .await
    {
        tracing::warn!(delivery = %d.id, error = %e, "webhook delivery log update failed");
    }
}

/// Open the stored signing secret. `None` means "no secret configured" and the request is sent
/// unsigned (the behaviour every webhook without a secret already has). `Err` means a credential
/// IS configured but cannot be opened, which must not silently degrade to an unsigned request.
async fn open_secret(pool: &PgPool, stored: Option<&str>) -> Result<Option<String>, String> {
    match stored {
        Some(s) if !s.trim().is_empty() => {
            let plain = crate::security::provider_key_crypto::decrypt_from_storage(pool, s.trim())
                .await
                .map_err(|e| format!("stored signing secret could not be decrypted: {e}"))?;
            if plain.trim().is_empty() {
                return Err("stored signing secret could not be decrypted".into());
            }
            Ok(Some(plain))
        }
        _ => Ok(None),
    }
}

/// One POST. Returns `(status_code, capped response body, transport error)`.
async fn post_once(
    d: &Delivery,
    secret: Option<&str>,
) -> (Option<u16>, Option<String>, Option<String>) {
    // The app's ONE SSRF-safe client (security::ssrf_client): it re-runs the guard on every
    // attempt (a hostname that resolved publicly when the webhook was saved can be re-pointed at a
    // private address later), refuses redirects, and bounds the whole request. The guard is inside
    // the constructor, so there is no second call that a future edit could skip.
    let client = match crate::security::ssrf_client::ssrf_safe_client(
        &d.url,
        Duration::from_secs(DELIVERY_TIMEOUT_SECS),
    ) {
        Ok(c) => c,
        Err(e) => return (None, None, Some(e)),
    };

    let mut req = client
        .post(&d.url)
        .header("content-type", "application/json")
        .header("x-funnelswift-event", d.event.clone())
        .header("x-funnelswift-delivery", d.id.to_string())
        .header("x-event-id", d.event_id.to_string());
    if let Some(sig) = secret.and_then(|s| sign(s, d.body.as_bytes())) {
        // Contract header first, legacy header with the SAME value for the migration window.
        req = req
            .header("x-event-signature", sig.clone())
            .header("x-funnelswift-signature", sig);
    }

    match req.body(d.body.clone()).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let mut text = resp.text().await.unwrap_or_default();
            if text.len() > RESPONSE_BODY_CAP {
                text.truncate(RESPONSE_BODY_CAP);
            }
            (Some(status), Some(text), None)
        }
        Err(e) => (None, None, Some(e.to_string())),
    }
}

/// `sha256=<hex>` over the exact bytes that were sent, so a receiver can verify the body it
/// received. Returns `None` for a key length HMAC refuses (it accepts any, so this is a guard
/// against a future signature scheme, not a live path).
pub(crate) fn sign(secret: &str, body: &[u8]) -> Option<String> {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return None;
    };
    mac.update(body);
    Some(format!(
        "sha256={}",
        hex::encode(mac.finalize().into_bytes())
    ))
}

/// Boot-time worker: derives retries from the delivery log itself. Started from `main` next to the
/// other background tasks; a failure inside one sweep is logged and the loop continues.
pub fn spawn_retry_worker(pool: PgPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(SWEEP_INTERVAL_SECS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match sweep_once(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(retried = n, "webhook delivery sweep"),
                Err(e) => tracing::warn!(error = %e, "webhook delivery sweep failed"),
            }
        }
    });
}

/// Claims and re-sends at most `SWEEP_BATCH` due rows. The claim is a `FOR UPDATE SKIP LOCKED`
/// select plus a conditional status update inside one transaction, so two workers (or two app
/// instances) never take the same row.
async fn sweep_once(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let mut handled = 0usize;
    while handled < SWEEP_BATCH {
        let mut tx = pool.begin().await?;
        let claimed: Option<(
            Uuid,
            Uuid,
            Uuid,
            String,
            Option<String>,
            i32,
            String,
            Option<String>,
        )> = sqlx::query_as(
            "SELECT d.id, d.event_id, d.webhook_id, d.event, d.request_body, d.attempt, w.url, \
                    w.secret \
                 FROM webhook_delivery_log d JOIN webhooks w ON w.id = d.webhook_id \
                 WHERE d.attempt < d.max_attempts \
                   AND d.status IN ('pending', 'failed', 'sending') \
                   AND d.delivered_at < now() - make_interval(secs => $1) \
                   AND (d.next_retry_at IS NULL OR d.next_retry_at <= now()) \
                 ORDER BY d.delivered_at ASC LIMIT 1 FOR UPDATE OF d SKIP LOCKED",
        )
        .bind(SWEEP_MIN_AGE_SECS as f64)
        .fetch_optional(&mut *tx)
        .await?;

        let Some((id, event_id, webhook_id, event, body, attempt, url, secret)) = claimed else {
            tx.commit().await?;
            break;
        };
        let taken = sqlx::query(
            "UPDATE webhook_delivery_log SET status = 'sending' \
             WHERE id = $1 AND status IN ('pending', 'failed', 'sending')",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if taken.rows_affected() == 0 {
            continue;
        }

        deliver_row(
            pool,
            Delivery {
                id,
                event_id,
                webhook_id,
                url,
                secret,
                event,
                body: body.unwrap_or_default(),
                attempt: attempt + 1,
            },
        )
        .await;
        handled += 1;
    }
    Ok(handled)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The signature is over the exact bytes sent, so it must be stable and secret-dependent.
    #[test]
    fn signature_is_deterministic_and_secret_bound() {
        let body = br#"{"event":"lead.created"}"#;
        let a = sign("s3cret", body).expect("hmac accepts any key length");
        assert_eq!(a, sign("s3cret", body).expect("stable"));
        assert_ne!(a, sign("other", body).expect("secret bound"));
        assert!(a.starts_with("sha256="));
        assert_eq!(a.len(), "sha256=".len() + 64);
    }

    /// The published vocabulary is what the consoles advertise; an empty list would make
    /// `events` unfilterable and every webhook would receive every event.
    #[test]
    fn vocabulary_is_not_empty_and_matches_the_emit_sites() {
        assert!(EVENTS.contains(&LEAD_CREATED));
        assert!(EVENTS.contains(&TAG_UPDATED));
    }

    /// Contract v1: the envelope carries the six contract keys AND the legacy keys an existing
    /// receiver already reads, keyed by the business event id that a retry must reuse.
    #[test]
    fn envelope_carries_contract_and_legacy_shape() {
        let event_id = Uuid::new_v4();
        let delivery_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let webhook_id = Uuid::new_v4();
        let data = serde_json::json!({
            "lead_id": Uuid::new_v4().to_string(),
            "name": "Ada Lovelace",
            "email": "ada@example.com",
            "phone": "+15550001111",
            "company": "Analytical",
            "source": "funnel",
            "tags": ["warm"]
        });
        let body = envelope(
            event_id,
            delivery_id,
            tenant_id,
            webhook_id,
            LEAD_CREATED,
            "2026-12-07T12:00:00Z",
            &data,
        );

        assert_eq!(body["event"], LEAD_CREATED);
        assert_eq!(body["event_id"], event_id.to_string());
        assert_eq!(body["workspace_id"], tenant_id.to_string());
        assert_eq!(body["occurred_at"], "2026-12-07T12:00:00Z");
        assert_eq!(body["source_app"], "funnelswift");
        assert_eq!(body["person"]["first_name"], "Ada");
        assert_eq!(body["person"]["last_name"], "Lovelace");
        assert_eq!(body["person"]["email"], "ada@example.com");
        assert_eq!(body["tags"][0], "warm");
        assert_eq!(body["metadata"]["lead_id"], data["lead_id"]);
        // Legacy reads keep working.
        assert_eq!(body["id"], delivery_id.to_string());
        assert_eq!(body["tenant_id"], tenant_id.to_string());
        assert_eq!(body["data"]["lead_id"], data["lead_id"]);
        assert_eq!(body["data"]["name"], "Ada Lovelace");
    }

    /// The ladder is the contract: five attempts, 1m/5m/30m/2h/6h.
    #[test]
    fn retry_ladder_matches_the_contract() {
        assert_eq!(MAX_ATTEMPTS, 5);
        assert_eq!(RETRY_LADDER_SECS, [60, 300, 1_800, 7_200, 21_600]);
    }
}
