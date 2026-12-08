//! The playbook STORE: create, edit (which always writes a new version), list, and the
//! last-30-days result the one screen shows.
//!
//! Every write here goes through [`crate::playbooks::doc::parse`] first, so a rule, a goal or a
//! stop-condition set that the runner could not honour never reaches the table — the console, the
//! API key and the MCP door all save through this one door.

use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::playbooks::doc;

/// One playbook row as the console/API/MCP see it: the record, its goal, its version, the live
/// delivery counts, and the 30-day score against the goal.
pub fn row_to_json(r: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": r.get::<Uuid, _>("id"),
        "slug": r.get::<String, _>("slug"),
        "name": r.get::<String, _>("name"),
        "enabled": r.get::<bool, _>("enabled"),
        "version": r.get::<i32, _>("version"),
        "goal": {
            "metric": r.get::<String, _>("goal_metric"),
            "target": r.get::<f64, _>("goal_target"),
        },
        "variant_winner": r.get::<Option<String>, _>("variant_winner"),
        "doc": r.get::<Value, _>("doc"),
        "created_at": r.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
        "updated_at": r.get::<chrono::DateTime<chrono::Utc>, _>("updated_at"),
    })
}

/// The last-30-days result for one playbook, scored against its ONE goal.
///
/// `runs` counts enrolments that started in the window, `messages_sent` counts steps that really
/// left (status `sent`), and the metric comes from the outcome ledger — never from a count of
/// queued work, which is the difference between "we sent 40 messages" and "we recovered $1,240".
pub async fn result_30d(
    pool: &PgPool,
    playbook_id: Uuid,
    metric: &str,
    target: f64,
) -> AppResult<Value> {
    let r = sqlx::query(
        "SELECT
            (SELECT count(*) FROM playbook_runs x
              WHERE x.playbook_id = $1 AND x.started_at >= now() - interval '30 days')::bigint AS runs,
            (SELECT count(*) FROM playbook_runs x
              WHERE x.playbook_id = $1 AND x.status = 'active')::bigint AS active_runs,
            (SELECT count(*) FROM playbook_runs x
              WHERE x.playbook_id = $1 AND x.stopped_at >= now() - interval '30 days'
                AND x.stop_reason IS DISTINCT FROM 'steps_exhausted')::bigint AS stopped,
            (SELECT count(*) FROM playbook_steps s
              WHERE s.playbook_id = $1 AND s.status = 'sent'
                AND s.sent_at >= now() - interval '30 days')::bigint AS messages_sent,
            (SELECT count(*) FROM playbook_steps s
              WHERE s.playbook_id = $1 AND s.status = 'failed')::bigint AS messages_failed,
            (SELECT count(*) FROM playbook_outcomes o
              WHERE o.playbook_id = $1 AND o.kind = 'purchase'
                AND o.occurred_at >= now() - interval '30 days')::bigint AS purchases,
            (SELECT COALESCE(sum(o.value_cents), 0) FROM playbook_outcomes o
              WHERE o.playbook_id = $1 AND o.kind = 'purchase'
                AND o.occurred_at >= now() - interval '30 days')::bigint AS revenue_cents,
            (SELECT count(*) FROM playbook_outcomes o
              WHERE o.playbook_id = $1 AND o.kind = 'reply'
                AND o.occurred_at >= now() - interval '30 days')::bigint AS replies,
            (SELECT count(*) FROM playbook_outcomes o
              WHERE o.playbook_id = $1 AND o.kind = 'booking'
                AND o.occurred_at >= now() - interval '30 days')::bigint AS bookings",
    )
    .bind(playbook_id)
    .fetch_one(pool)
    .await?;

    let n = |col: &str| r.get::<i64, _>(col);
    let achieved = match metric {
        "recovered_revenue_cents" => n("revenue_cents") as f64,
        "recovered_orders" | "purchases" => n("purchases") as f64,
        "bookings" => n("bookings") as f64,
        "replies" => n("replies") as f64,
        _ => 0.0,
    };
    let pct = if target > 0.0 {
        Some(((achieved / target) * 100.0).round())
    } else {
        None
    };

    Ok(json!({
        "window_days": 30,
        "metric": metric,
        "target": target,
        "achieved": achieved,
        "percent_of_target": pct,
        "runs": n("runs"),
        "active_runs": n("active_runs"),
        "stopped_runs": n("stopped"),
        "messages_sent": n("messages_sent"),
        "messages_failed": n("messages_failed"),
        "purchases": n("purchases"),
        "revenue_cents": n("revenue_cents"),
        "replies": n("replies"),
        "bookings": n("bookings"),
    }))
}

/// Every playbook in a workspace, newest first, each with its 30-day result.
pub async fn list(pool: &PgPool, tenant: Uuid) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT id, slug, name, enabled, goal_metric, goal_target::float8 AS goal_target, version,
                variant_winner, doc, created_at, updated_at
           FROM playbooks WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut v = row_to_json(r);
        let id: Uuid = r.get("id");
        let metric: String = r.get("goal_metric");
        let target: f64 = r.get("goal_target");
        v["result"] = result_30d(pool, id, &metric, target).await?;
        out.push(v);
    }
    Ok(out)
}

/// One playbook by id or slug, with its result and its version history.
pub async fn one(pool: &PgPool, tenant: Uuid, id_or_slug: &str) -> AppResult<Option<Value>> {
    let row = if let Ok(id) = Uuid::parse_str(id_or_slug) {
        sqlx::query(
            "SELECT id, slug, name, enabled, goal_metric, goal_target::float8 AS goal_target,
                    version, variant_winner, doc, created_at, updated_at
               FROM playbooks WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id)
        .fetch_optional(pool)
        .await?
    } else {
        sqlx::query(
            "SELECT id, slug, name, enabled, goal_metric, goal_target::float8 AS goal_target,
                    version, variant_winner, doc, created_at, updated_at
               FROM playbooks WHERE tenant_id = $1 AND slug = $2",
        )
        .bind(tenant)
        .bind(id_or_slug)
        .fetch_optional(pool)
        .await?
    };
    let Some(r) = row else { return Ok(None) };

    let mut v = row_to_json(&r);
    let id: Uuid = r.get("id");
    v["result"] = result_30d(
        pool,
        id,
        &r.get::<String, _>("goal_metric"),
        r.get::<f64, _>("goal_target"),
    )
    .await?;
    v["versions"] = json!(versions(pool, tenant, id).await?);
    Ok(Some(v))
}

/// The version history, newest first. `doc` is NOT projected in full here: the list is a history,
/// and the record itself is answered by `one`.
pub async fn versions(pool: &PgPool, tenant: Uuid, playbook_id: Uuid) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT version, changed_by, note, created_at,
                (doc->'goal') AS goal,
                (doc->>'name') AS name
           FROM playbook_versions
          WHERE playbook_id = $1 AND tenant_id = $2
          ORDER BY version DESC",
    )
    .bind(playbook_id)
    .bind(tenant)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "version": r.get::<i32, _>("version"),
                "name": r.get::<Option<String>, _>("name"),
                "goal": r.get::<Option<Value>, _>("goal"),
                "changed_by": r.get::<Option<String>, _>("changed_by"),
                "note": r.get::<Option<String>, _>("note"),
                "created_at": r.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
            })
        })
        .collect())
}

/// A slug that is free inside the workspace. A name is what a person types, so a collision is
/// resolved here instead of refusing the save with "pick another name".
async fn free_slug(
    pool: &PgPool,
    tenant: Uuid,
    base: &str,
    ignore: Option<Uuid>,
) -> AppResult<String> {
    for n in 1..=200 {
        let candidate = if n == 1 {
            base.to_string()
        } else {
            format!("{base}-{n}")
        };
        let taken: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM playbooks WHERE tenant_id = $1 AND slug = $2 AND ($3::uuid IS NULL OR id <> $3)",
        )
        .bind(tenant)
        .bind(&candidate)
        .bind(ignore)
        .fetch_optional(pool)
        .await?;
        if taken.is_none() {
            return Ok(candidate);
        }
    }
    Err(AppError::Conflict(
        "This workspace already has too many playbooks with that name.".to_string(),
    ))
}

/// Create a playbook, snapshotting version 1 in the same transaction.
pub async fn create(
    pool: &PgPool,
    tenant: Uuid,
    document: &Value,
    changed_by: &str,
) -> AppResult<Value> {
    let parsed = doc::parse(document).map_err(AppError::UnprocessableEntity)?;
    let slug = free_slug(pool, tenant, &doc::slug_of(&parsed.name), None).await?;

    let mut tx = pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO playbooks (tenant_id, slug, name, doc, goal_metric, goal_target, version)
         VALUES ($1, $2, $3, $4, $5, $6, 1) RETURNING id",
    )
    .bind(tenant)
    .bind(&slug)
    .bind(&parsed.name)
    .bind(&parsed.raw)
    .bind(&parsed.goal_metric)
    .bind(parsed.goal_target)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO playbook_versions (playbook_id, tenant_id, version, doc, changed_by, note)
         VALUES ($1, $2, 1, $3, $4, 'created')",
    )
    .bind(id)
    .bind(tenant)
    .bind(&parsed.raw)
    .bind(changed_by)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    one(pool, tenant, &id.to_string())
        .await?
        .ok_or_else(|| AppError::Internal("the playbook vanished after it was written".into()))
}

/// Save a new version of a playbook. The OLD document stays readable in `playbook_versions`, and
/// running enrolments keep the version they started on.
pub async fn update(
    pool: &PgPool,
    tenant: Uuid,
    id: Uuid,
    document: &Value,
    changed_by: &str,
    note: Option<&str>,
) -> AppResult<Value> {
    let parsed = doc::parse(document).map_err(AppError::UnprocessableEntity)?;
    let current: Option<(i32, String)> =
        sqlx::query_as("SELECT version, slug FROM playbooks WHERE tenant_id = $1 AND id = $2")
            .bind(tenant)
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some((version, old_slug)) = current else {
        return Err(AppError::NotFound(
            "That playbook is not in this workspace.".into(),
        ));
    };
    let wanted = doc::slug_of(&parsed.name);
    let slug = if wanted == old_slug {
        old_slug
    } else {
        free_slug(pool, tenant, &wanted, Some(id)).await?
    };

    let next = version + 1;
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE playbooks
            SET doc = $3, name = $4, slug = $5, goal_metric = $6, goal_target = $7,
                version = $8, updated_at = now()
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(&parsed.raw)
    .bind(&parsed.name)
    .bind(&slug)
    .bind(&parsed.goal_metric)
    .bind(parsed.goal_target)
    .bind(next)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO playbook_versions (playbook_id, tenant_id, version, doc, changed_by, note)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(tenant)
    .bind(next)
    .bind(&parsed.raw)
    .bind(changed_by)
    .bind(note)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    one(pool, tenant, &id.to_string())
        .await?
        .ok_or_else(|| AppError::Internal("the playbook vanished after it was written".into()))
}

/// Switch a playbook on or off. Turning it OFF does not kill live enrolments (a person mid-sequence
/// gets the rest of what was promised); it stops new ones. Turning it on changes nothing that is
/// already queued.
pub async fn set_enabled(
    pool: &PgPool,
    tenant: Uuid,
    id: Uuid,
    enabled: bool,
    changed_by: &str,
) -> AppResult<Value> {
    let done = sqlx::query(
        "UPDATE playbooks SET enabled = $3, updated_at = now()
          WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(enabled)
    .execute(pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "That playbook is not in this workspace.".into(),
        ));
    }
    // Who flipped it is part of the record: on/off is the one control that changes what customers
    // receive without changing the document, so it is snapshotted as a version note.
    let doc_now: Option<Value> =
        sqlx::query_scalar("SELECT doc FROM playbooks WHERE tenant_id = $1 AND id = $2")
            .bind(tenant)
            .bind(id)
            .fetch_optional(pool)
            .await?;
    if let Some(d) = doc_now {
        let v: Option<i32> =
            sqlx::query_scalar("SELECT version FROM playbooks WHERE tenant_id = $1 AND id = $2")
                .bind(tenant)
                .bind(id)
                .fetch_optional(pool)
                .await?;
        if let Some(v) = v {
            sqlx::query(
                "INSERT INTO playbook_versions (playbook_id, tenant_id, version, doc, changed_by, note)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (playbook_id, version) DO NOTHING",
            )
            .bind(id)
            .bind(tenant)
            .bind(v)
            .bind(&d)
            .bind(changed_by)
            .bind(if enabled { "switched on" } else { "switched off" })
            .execute(pool)
            .await?;
        }
    }
    one(pool, tenant, &id.to_string())
        .await?
        .ok_or_else(|| AppError::Internal("the playbook vanished after it was written".into()))
}
