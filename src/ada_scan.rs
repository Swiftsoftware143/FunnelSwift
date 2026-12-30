//! ADASwift accessibility checks for FunnelSwift bio pages (2026-12-30).
//!
//! A card owner can turn on two things per page: the ADASwift assistive toolbar (rendered by the
//! page itself from the card's `ada_toolbar` column) and the "WCAG 2.1 AA Checked by ADASwift"
//! badge. The badge is only ever drawn while `kinetic_cards.ada_scan` holds a FINISHED scan of the
//! card's own public page with zero axe violations — never from an assumption, never from an old
//! scan taken before an edit.
//!
//! Flow (one scan per save of a live card):
//!   1. `spawn_scan_request` — called from `update_card` after a successful save. POSTs the card's
//!      public URL to ADASwift's `/api/v1/internal/platform-scan` (fleet internal key; the same
//!      queue + axe runner as the public quick scan, without the visitor hourly cap) and stores
//!      `{status:"queued", scan_id, requested_at, url}` in `ada_scan`.
//!   2. `spawn_worker` — a boot-time poller (20s) reads every card still `queued`/`running`, asks
//!      ADASwift for the result and writes the snapshot back (done/failed). The host runner caps
//!      one page at 45s; the worker gives up after 10 minutes and records `failed` rather than
//!      leaving a page in limbo for ever.
//!
//! Honesty: a scan that could not run is stored as `failed` with the reason. A page with no scan
//! (or a failed one) shows NO badge. A missing ADASwift is a warning in the log, not a broken save.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::time::Duration;
use uuid::Uuid;

/// ADASwift's base URL, env-first with the loopback default every fleet worker uses.
pub fn base_url() -> String {
    std::env::var("ADASWIFT_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8087".to_string())
}

/// The public address ADASwift scans for a card: its product-domain link.
pub fn page_url(slug: &str) -> String {
    format!("https://funnelswift.net/c/{slug}")
}

/// Ask ADASwift for a scan of one card page and store the pending scan on the card.
///
/// Detached by design: the save has already committed, and a slow or unavailable ADASwift must
/// never turn a successful card save into an error. `db::spawn_scoped` carries the caller's
/// tenant scope into the task so the write below stays inside the card's own tenant.
pub fn spawn_scan_request(
    pool: PgPool,
    tenant_id: Uuid,
    card_id: Uuid,
    slug: String,
    internal_key: String,
) {
    crate::db::spawn_scoped(async move {
        let url = page_url(&slug);
        let requested_at = Utc::now().to_rfc3339();
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("{}/api/v1/internal/platform-scan", base_url()))
            .header("x-internal-key", internal_key)
            .json(&json!({ "url": url }))
            .timeout(Duration::from_secs(15))
            .send()
            .await;

        let stored: Value = match resp {
            Ok(r) if r.status().is_success() => match r.json::<Value>().await {
                Ok(v) => json!({
                    "status": "queued",
                    "scan_id": v.get("scan_id").cloned().unwrap_or(Value::Null),
                    "requested_at": requested_at,
                    "url": url,
                }),
                Err(e) => json!({
                    "status": "failed",
                    "error": format!("could not read the scan answer: {e}"),
                    "requested_at": requested_at,
                    "url": url,
                }),
            },
            Ok(r) => {
                let body = r.text().await.unwrap_or_default();
                let short: String = body.chars().take(160).collect();
                json!({
                    "status": "failed",
                    "error": format!("the scan request was refused: {short}"),
                    "requested_at": requested_at,
                    "url": url,
                })
            }
            Err(e) => json!({
                "status": "failed",
                "error": format!("the scan request failed: {e}"),
                "requested_at": requested_at,
                "url": url,
            }),
        };

        if let Err(e) =
            sqlx::query("UPDATE kinetic_cards SET ada_scan = $3 WHERE id = $1 AND tenant_id = $2")
                .bind(card_id)
                .bind(tenant_id)
                .bind(&stored)
                .execute(&pool)
                .await
        {
            tracing::warn!(%card_id, "ada_scan: could not store the scan request ({e})");
        }
    });
}

/// Boot-time poller: collects finished ADASwift scans for cards still `queued`/`running`.
pub fn spawn_worker(pool: PgPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(20));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match poll_pending(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(updated = n, "ada_scan: collected scan results"),
                Err(e) => tracing::warn!("ada_scan poll failed: {e}"),
            }
        }
    });
}

async fn poll_pending(pool: &PgPool) -> Result<usize, sqlx::Error> {
    // The worker runs on the SERVICE pool (cross-tenant by design, like every other worker).
    let rows = sqlx::query(
        "SELECT id, tenant_id, ada_scan FROM kinetic_cards \
          WHERE ada_scan IS NOT NULL AND ada_scan->>'status' IN ('queued', 'running')",
    )
    .fetch_all(pool)
    .await?;

    let client = reqwest::Client::new();
    let mut updated = 0usize;
    for r in rows {
        let card_id: Uuid = r.try_get("id").unwrap_or_default();
        // kinetic_cards.tenant_id is NOT NULL, but `Row::get` on a NULL panics and drops the
        // worker with no status line — `try_get` cannot (tenant_decode_guard).
        let tenant_id: Uuid = r.try_get("tenant_id").unwrap_or_default();
        let scan: Value = r.get("ada_scan");
        let scan_id = scan
            .get("scan_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if scan_id.is_empty() {
            continue;
        }

        let resp = client
            .get(format!(
                "{}/api/v1/public/ada-quick-scan/{}",
                base_url(),
                scan_id
            ))
            .timeout(Duration::from_secs(10))
            .send()
            .await;

        let mut next: Option<Value> = None;
        match resp {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<Value>().await {
                    let st = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
                    if st == "done" || st == "failed" {
                        let mut out = scan.clone();
                        out["status"] = json!(st);
                        if st == "done" {
                            out["violations"] =
                                v.get("violation_count").cloned().unwrap_or(Value::Null);
                            out["impact"] = v.get("impact").cloned().unwrap_or(Value::Null);
                            out["top_issues"] = v.get("top_issues").cloned().unwrap_or(json!([]));
                            out["scanned_at"] = v.get("scanned_at").cloned().unwrap_or(Value::Null);
                            out["final_url"] = v.get("final_url").cloned().unwrap_or(Value::Null);
                        } else {
                            out["error"] = v.get("error").cloned().unwrap_or(Value::Null);
                        }
                        next = Some(out);
                    }
                }
            }
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                // The quick-scan row is gone (its 24h retention) — keep what we have, say so.
                let mut out = scan.clone();
                out["status"] = json!("failed");
                out["error"] = json!("the scan result expired before it was collected");
                next = Some(out);
            }
            _ => {}
        }

        if next.is_none() {
            let requested = scan
                .get("requested_at")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if let Ok(t) = DateTime::parse_from_rfc3339(requested) {
                if (Utc::now() - t.with_timezone(&Utc)).num_seconds() > 600 {
                    let mut out = scan.clone();
                    out["status"] = json!("failed");
                    out["error"] = json!("the scan did not finish within ten minutes");
                    next = Some(out);
                }
            }
        }

        if let Some(v) = next {
            sqlx::query("UPDATE kinetic_cards SET ada_scan = $3 WHERE id = $1 AND tenant_id = $2")
                .bind(card_id)
                .bind(tenant_id)
                .bind(&v)
                .execute(pool)
                .await?;
            updated += 1;
        }
    }
    Ok(updated)
}
