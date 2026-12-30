use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Column widths the campaign writers bind into, read from the live schema: `campaigns.name`
/// `varchar(255)`, `campaign_type` `varchar(64)`, `status` `varchar(32)` (`description` is `text`).
/// Neither writer checked any of them, so an over-long name posted from the panel reached the
/// INSERT/UPDATE and came back as the raw `500 {"error":"Database error"}` — the same class the
/// tag-name fix closed on `tags`.
const CAMPAIGN_NAME_CHARS: usize = 255;
const CAMPAIGN_TYPE_CHARS: usize = 64;
const CAMPAIGN_STATUS_CHARS: usize = 32;

/// Refuse a value the column cannot store, naming the field the way the panel labels it.
fn check_storable(value: &str, max_chars: usize, label: &str) -> AppResult<()> {
    crate::security::display_name::check_len(value, max_chars, label)
        .map_err(AppError::UnprocessableEntity)
}

#[derive(Debug, Deserialize)]
pub struct CreateCampaignRequest {
    pub name: String,
    // The admin console's campaign form posts `type` (www-admin/index.html ->
    // renderCampaigns/openCampaignModal); the column is `campaign_type`. Alias it so the
    // operator's choice is stored instead of silently dropped.
    #[serde(alias = "type")]
    pub campaign_type: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    /// Lead-tag binding by ID (kanban t_9bccda81). Combined with `tag_names` (see
    /// `resolve_campaign_tags`); a present key REPLACES the stored list, so `[]` clears it.
    pub tag_ids: Option<Vec<Uuid>>,
    /// Lead-tag binding by NAME — each name resolves to its tag row (create-if-missing).
    pub tag_names: Option<Vec<String>>,
}

/// Partial update: an absent field is left as-is (COALESCE in the UPDATE).
/// The console posts {name, type, status}; `type` aliases the `campaign_type` column.
#[derive(Debug, Deserialize)]
pub struct UpdateCampaignRequest {
    pub name: Option<String>,
    #[serde(alias = "type")]
    pub campaign_type: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    /// Lead-tag binding by ID (kanban t_9bccda81). Combined with `tag_names`; a present key
    /// REPLACES the stored list (`[]` clears it), an absent key leaves it as-is.
    pub tag_ids: Option<Vec<Uuid>>,
    /// Lead-tag binding by NAME — each name resolves to its tag row (create-if-missing).
    pub tag_names: Option<Vec<String>>,
}

#[derive(Debug, FromRow, Serialize)]
pub struct Campaign {
    pub id: String,
    pub tenant_id: Uuid,
    pub name: String,
    pub campaign_type: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    /// Tag(s) lead capture stamps onto leads (kanban t_9bccda81). Mirrors
    /// `web_to_lead_configs.tag_ids`: set by name/id through the campaign API, create-if-missing.
    pub tag_ids: Vec<Uuid>,
    pub created_at: Option<chrono::NaiveDateTime>,
    pub updated_at: Option<chrono::NaiveDateTime>,
}

/// Resolve the campaign's lead-tag list from `tag_ids` + `tag_names` (kanban t_9bccda81).
///
/// * Both absent → `None` (leave the stored list untouched).
/// * Names resolve BY NAME to an existing tag row (tenant or system) and, when the name does not
///   exist, CREATE the tag and use the new id — the Route B "attach each city tag to its draft
///   campaign" path needs the tag to exist, so a name that is not yet a tag must not 404 the call.
/// * The two lists merge and dedupe; `Some([])` clears the campaign's tags.
async fn resolve_campaign_tags(
    state: &AppState,
    tenant_id: Uuid,
    tag_ids: Option<Vec<Uuid>>,
    tag_names: Option<Vec<String>>,
) -> AppResult<Option<Vec<Uuid>>> {
    let provided = tag_ids.is_some() || tag_names.is_some();
    let mut final_ids: Vec<Uuid> = tag_ids.unwrap_or_default();
    if let Some(names) = tag_names {
        for raw in names {
            let name = crate::security::display_name::normalize_capped(&raw, 255, "tag name")
                .map_err(AppError::UnprocessableEntity)?;
            let existing: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM tags WHERE lower(name) = lower($1) AND (tenant_id = $2 OR is_system = true) ORDER BY created_at ASC LIMIT 1",
            )
            .bind(&name)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?;
            let id = match existing {
                Some(id) => id,
                None => {
                    // Create-if-missing honours the SAME plan cap the tag door enforces, so a
                    // campaign attach cannot mint tags past the workspace's `max_tags` allowance.
                    crate::features::enforce_feature_limit(state, tenant_id, "max_tags", "Tags")
                        .await?;
                    let id = Uuid::new_v4();
                    sqlx::query("INSERT INTO tags (id, tenant_id, name) VALUES ($1, $2, $3)")
                        .bind(id)
                        .bind(tenant_id)
                        .bind(&name)
                        .execute(&state.pool)
                        .await?;
                    id
                }
            };
            if !final_ids.contains(&id) {
                final_ids.push(id);
            }
        }
    }
    if !provided {
        return Ok(None);
    }
    Ok(Some(final_ids))
}

pub async fn list_campaigns(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // Mobile app (CAMPAIGNS-API.md): `?source=respondr` returns the workspace's MissedCall
    // Respondr text-in campaigns. Same `connected` contract as the incentiveswift arm below: a
    // not-connected / unreachable sibling still gets a 200 `{connected:false}`, never an error.
    if params.get("source").map(|s| s.as_str()) == Some("respondr") {
        let body =
            crate::handlers::respondr_handler::campaigns_for_tenant(&state, tenant_id, &auth.email)
                .await?;
        return Ok(Json(body.unwrap_or_else(|| json!({ "connected": false }))));
    }

    // Mobile app (CAMPAIGNS-API.md): `?source=incentiveswift` returns the workspace's
    // IncentiveSwift campaigns for the campaign cards. `connected` is REQUIRED — the app shows
    // "Try again" without it, so a not-connected account still gets a 200 `{connected:false}`.
    if params.get("source").map(|s| s.as_str()) == Some("incentiveswift") {
        let campaigns =
            crate::handlers::incentiveswift_handler::campaigns_for_tenant(&state, tenant_id)
                .await?;
        return match campaigns {
            None => Ok(Json(json!({ "connected": false }))),
            Some(list) => Ok(Json(json!({
                "connected": true,
                "campaigns": list
                    .into_iter()
                    .map(|c| json!({
                        "id": c.get("slug").cloned().or_else(|| c.get("id").cloned()).unwrap_or(Value::Null),
                        "name": c.get("name").cloned().unwrap_or(Value::Null),
                        "summary": c.get("type").cloned().or_else(|| c.get("status").cloned()).unwrap_or(Value::Null),
                    }))
                    .collect::<Vec<_>>(),
            }))),
        };
    }

    let campaigns = sqlx::query_as::<_, Campaign>(
        "SELECT * FROM campaigns WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(serde_json::to_value(campaigns).unwrap_or(json!([]))))
}

/// `POST /api/v1/campaigns/{id}/message` (mobile app, CAMPAIGNS-API.md): the finished message text
/// for a lead + an IncentiveSwift campaign — the lead's first name plus the campaign's public link.
/// Never sends anything. Deterministic (same lead + campaign = same message). Verifies both the
/// campaign and the lead belong to the caller's workspace.
pub async fn campaign_message(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let lead_id = body
        .get("lead_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::BadRequest("lead_id is required".into()))?;
    let lead_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM leads WHERE id = $1 AND tenant_id = $2")
            .bind(lead_id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let Some(lead_name) = lead_name else {
        return Err(AppError::NotFound("Lead not found".into()));
    };

    let campaigns =
        crate::handlers::incentiveswift_handler::campaigns_for_tenant(&state, tenant_id)
            .await?
            .unwrap_or_default();
    if let Some(c) = campaigns.iter().find(|c| {
        c.get("slug").and_then(|v| v.as_str()) == Some(id.as_str())
            || c.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
    }) {
        let name = c
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("this reward");
        let link = c.get("link").and_then(|v| v.as_str()).unwrap_or("");

        let first = lead_name.split_whitespace().next().unwrap_or(&lead_name);
        let message = if link.is_empty() {
            format!("Hi {first}, here's your reward from {name}!")
        } else {
            format!("Hi {first}, here's your reward from {name}: {link}")
        };

        return Ok(Json(json!({ "message": message })));
    }

    // Not an IncentiveSwift campaign — ask MissedCall Respondr for its finished text (2026-12-30).
    // The words belong to the Respondr campaign: the voice-text flow's first SMS step, or the SMS
    // campaign's metadata message / keyword line. Nothing is sent; Respondr validates the campaign
    // against this workspace's own Respondr account (by the owner's email) and answers 404 for a
    // campaign that is not ours.
    if let Some(base) = crate::app_provision::base_url("missedcallrespondr") {
        let url = format!("{base}/api/v1/internal/respondr-campaigns/message");
        let req = json!({
            "source_tenant_id": tenant_id.to_string(),
            "email": auth.email.trim(),
            "campaign_id": id,
            "lead_name": lead_name,
        });
        if let Ok(resp) = reqwest::Client::new()
            .post(&url)
            .header("x-internal-key", &state.internal_sync_key)
            .json(&req)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(m) = v
                        .get("message")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                    {
                        return Ok(Json(json!({ "message": m })));
                    }
                }
            }
        }
    }
    return Err(AppError::NotFound("Campaign not found".into()));
}

pub async fn create_campaign(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<CreateCampaignRequest>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let campaign_id = Uuid::new_v4().to_string();

    // Refused before the write, so the console shows the field instead of a server error.
    check_storable(&req.name, CAMPAIGN_NAME_CHARS, "name")?;
    if let Some(t) = req.campaign_type.as_deref() {
        check_storable(t, CAMPAIGN_TYPE_CHARS, "type")?;
    }
    if let Some(s) = req.status.as_deref() {
        check_storable(s, CAMPAIGN_STATUS_CHARS, "status")?;
    }

    // `description` is free text (`text`), so newlines stay — but a pasted NUL byte is not
    // storable and used to answer a raw 500 "Database error" with the campaign lost (measured
    // live 2026-11-26 on this door: `{"name":"Camp","description":"d\u0000x"}` -> 500).
    let description = req
        .description
        .as_deref()
        .map(crate::security::lead_fields::strip_nul);

    let tag_ids = resolve_campaign_tags(
        &state,
        tenant_id,
        req.tag_ids.clone(),
        req.tag_names.clone(),
    )
    .await?
    .unwrap_or_default();

    sqlx::query(
        "INSERT INTO campaigns (id, tenant_id, name, campaign_type, description, status, tag_ids) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(&campaign_id)
    .bind(tenant_id)
    .bind(&req.name)
    .bind(&req.campaign_type)
    .bind(description.as_deref())
    .bind(&req.status)
    .bind(&tag_ids)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": campaign_id, "message": "Campaign created"})),
    ))
}

/// GET /api/v1/campaigns/:id — the console's Edit prefill
/// (www-admin/index.html: openCampaignModal -> rowForEdit(..., api('/campaigns/'+id))).
/// Tenant-scoped: an id owned by another tenant answers 404, never another tenant's row.
pub async fn get_campaign(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let campaign =
        sqlx::query_as::<_, Campaign>("SELECT * FROM campaigns WHERE id = $1 AND tenant_id = $2")
            .bind(&id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Campaign not found".into()))?;

    // Resolve the stored tag ids back to names so the caller reads the binding without a second
    // tags call (kanban t_9bccda81).
    let tag_names: Vec<String> = if campaign.tag_ids.is_empty() {
        vec![]
    } else {
        sqlx::query_scalar(
            "SELECT name FROM tags WHERE id = ANY($1) AND (tenant_id = $2 OR is_system = true) ORDER BY name",
        )
        .bind(&campaign.tag_ids)
        .bind(tenant_id)
        .fetch_all(&state.pool)
        .await?
    };

    let mut value = serde_json::to_value(campaign).unwrap_or(json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert("tags".into(), serde_json::json!(tag_names));
    }
    Ok(Json(value))
}

/// PUT /api/v1/campaigns/:id — the console's Update
/// (openCampaignModal submit -> api('/campaigns/'+id, {method:'PUT'})). Partial update,
/// tenant-scoped; a missing/foreign id answers 404 so the console cannot falsely report success.
pub async fn update_campaign(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateCampaignRequest>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    // A rename or a status/type change carries the risk on the UPDATE exactly as the create does.
    if let Some(n) = req.name.as_deref() {
        check_storable(n, CAMPAIGN_NAME_CHARS, "name")?;
    }
    if let Some(t) = req.campaign_type.as_deref() {
        check_storable(t, CAMPAIGN_TYPE_CHARS, "type")?;
    }
    if let Some(s) = req.status.as_deref() {
        check_storable(s, CAMPAIGN_STATUS_CHARS, "status")?;
    }

    // The same free-text rule on the edit door: an invisible byte is scrubbed, never a 500.
    let description = req
        .description
        .as_deref()
        .map(crate::security::lead_fields::strip_nul);

    let tag_ids = resolve_campaign_tags(
        &state,
        tenant_id,
        req.tag_ids.clone(),
        req.tag_names.clone(),
    )
    .await?;

    let res = sqlx::query(
        "UPDATE campaigns SET \
           name = COALESCE($3, name), \
           campaign_type = COALESCE($4, campaign_type), \
           description = COALESCE($5, description), \
           status = COALESCE($6, status), \
           tag_ids = COALESCE($7, tag_ids), \
           updated_at = now() \
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(&id)
    .bind(tenant_id)
    .bind(&req.name)
    .bind(&req.campaign_type)
    .bind(description.as_deref())
    .bind(&req.status)
    .bind(tag_ids)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Campaign not found".into()));
    }

    Ok(Json(json!({"id": id, "message": "Campaign updated"})))
}

/// DELETE /api/v1/campaigns/:id — remove one campaign this workspace created.
///
/// The campaigns screen shipped with three of the four CRUD arms and no DELETE, so a campaign
/// created by mistake (a typo, a duplicate, a trial run) could be renamed and re-statused but never
/// taken off the list — permanent for the life of the workspace. Every other list the console
/// offers (leads, tags, funnels) can be pruned, so this was the one screen where a mistake was
/// forever. Measured live 2026-10-22 with a probe workspace on the served console: `DELETE
/// /api/v1/campaigns/<id>` answered `405 Method Not Allowed`, and the row was still returned by
/// `GET /api/v1/campaigns` afterwards.
///
/// Tenant-scoped exactly like its siblings: the id is matched WITH `tenant_id`, so a campaign
/// belonging to another workspace answers `404` — it is neither deleted nor even confirmed to
/// exist. `campaigns` has no inbound foreign keys (measured: `pg_constraint` `contype='f'` +
/// `confrelid='campaigns'::regclass` = 0 rows), so this is a single-row delete with no children to
/// reconsider.
pub async fn delete_campaign(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let res = sqlx::query("DELETE FROM campaigns WHERE id = $1 AND tenant_id = $2")
        .bind(&id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Campaign not found".into()));
    }

    Ok(Json(json!({"id": id, "message": "Campaign deleted"})))
}
