use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, http::StatusCode, Json};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

/// The three attribution states an upgrade event can carry for `affiliate_id` (kanban t_5869ceb1).
enum InlineAttribution {
    /// Key present with a non-empty string — the authoritative named affiliate.
    Named(String),
    /// Key present with null or empty — explicitly unattributed, NO affiliate, no fallback.
    ExplicitNone,
    /// Key absent — legacy lead-originator fallback is still allowed.
    Absent,
}

/// Classify the `affiliate_id` field of an upgrade-event payload. A PRESENT-but-null (or empty)
/// key is an explicit "no affiliate" — it must NOT fall back to the lead originator, or an
/// unattributed event could credit a historical originator. A key that is entirely ABSENT keeps
/// the legacy fallback for senders that have not added the field yet.
fn classify_affiliate_attribution(payload: &Value) -> InlineAttribution {
    match payload.get("affiliate_id") {
        Some(v) if v.is_string() && !v.as_str().unwrap_or("").trim().is_empty() => {
            InlineAttribution::Named(v.as_str().unwrap().to_string())
        }
        Some(_) => InlineAttribution::ExplicitNone,
        None => InlineAttribution::Absent,
    }
}

/// Expand a product's tracking template (or its destination) into the link an affiliate copies.
///
/// THE DECISION (kanban t_ef7052c9): the link is built SERVER-SIDE, once, so the screen and the API can
/// never offer two different links for the same offer.
///   * `tracking_template` is the partner's own parameter, e.g. `https://adaswift.com/?ref={code}`.
///     Tokens: `{code}` (this link's tracking code). A template with no `{code}` token gets the code
///     appended as `ref=` rather than losing attribution silently.
///   * no template but a destination = the destination with `ref=<code>` appended.
///   * neither (an in-house product whose destination is this app itself) = `None`, and the caller
///     keeps the `/ref/<code>` signup link it has always copied.
pub fn expand_share_url(
    template: Option<&str>,
    destination: Option<&str>,
    code: &str,
) -> Option<String> {
    let append_ref = |base: &str| {
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}ref={code}")
    };
    if let Some(tpl) = template.map(str::trim).filter(|t| !t.is_empty()) {
        if tpl.contains("{code}") {
            return Some(tpl.replace("{code}", code));
        }
        return Some(append_ref(tpl));
    }
    destination
        .map(str::trim)
        .filter(|d| d.starts_with("http://") || d.starts_with("https://"))
        .map(append_ref)
}

#[derive(Debug, sqlx::FromRow)]
struct LinkRow {
    id: Uuid,
    affiliate_id: String,
    target_software: Option<String>,
    tracking_code: String,
    commission_rate: Option<f64>,
    created_at: chrono::NaiveDateTime,
    product_id: Option<Uuid>,
    product_name: Option<String>,
    product_origin: Option<String>,
    url: Option<String>,
    tracking_template: Option<String>,
}

pub async fn list_affiliate_links(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let rows: Vec<LinkRow> = sqlx::query_as(
        "SELECT al.id, al.affiliate_id, al.target_software, al.tracking_code, al.commission_rate::float8,
                al.created_at, al.product_id, p.name AS product_name, p.product_origin,
                p.url, p.tracking_template
           FROM affiliate_links al
           JOIN affiliates a ON a.id = al.affiliate_id
           LEFT JOIN affiliate_products p ON p.id = al.product_id
          WHERE a.tenant_id = $1
          ORDER BY al.created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| tracing::error!("list_affiliate_links query failed: {:?}", e))
    .unwrap_or_default();
    let links: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id.to_string(),
                "affiliate_id": r.affiliate_id,
                // The product the link credits, the rate it pays and when it was minted: without these
                // a caller can only show a bare code, which is why no screen ever rendered this list.
                "target_software": r.product_name.clone().or(r.target_software.clone()),
                "tracking_code": r.tracking_code,
                "commission_rate": r.commission_rate,
                "created_at": r.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                // WHO pays, and the link itself (kanban t_ef7052c9): a partner link goes to the
                // partner's own site, an in-house link goes to this app's signup door.
                "product_id": r.product_id.map(|v| v.to_string()),
                "product_origin": r.product_origin.as_deref().unwrap_or("in_house"),
                "share_url": expand_share_url(
                    r.tracking_template.as_deref(),
                    r.url.as_deref(),
                    &r.tracking_code,
                ),
            })
        })
        .collect();
    Ok(Json(json!(links)))
}
pub async fn create_affiliate_link(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // Resolve the affiliate from the authenticated user — never trust a body affiliate_id.
    let (affiliate_id, commission_rate): (String, Option<f64>) = sqlx::query_as(
        "SELECT id, commission_rate::float8 FROM affiliates WHERE email = $1 AND tenant_id = $2",
    )
    .bind(&auth.email)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Affiliate account not found".into()))?;

    // A link with no product is a code that credits nothing in particular: the product name is what
    // the affiliate and the operator both read to know what the link sells, so refuse an empty one
    // instead of minting an anonymous code.
    //
    // A product-bearing link also records WHICH row it sells (`product_id`) and the destination the
    // affiliate copies. The console now sends the id; the name is kept as the fallback for any older
    // caller and for a catalogue whose names are the only handle it has.
    let product_id_req = payload["product_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| Uuid::parse_str(s).ok());
    let name_req = payload["target_software"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let product: Option<(
        Uuid,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = match (product_id_req, name_req) {
        (Some(pid), _) => {
            sqlx::query_as(
                "SELECT id, name, url, tracking_template, product_origin
                       FROM affiliate_products
                      WHERE id = $1 AND is_active IS NOT FALSE
                        AND (tenant_id IS NULL OR tenant_id = $2 OR tenant_id = $3)",
            )
            .bind(pid)
            .bind(tenant_id)
            .bind(crate::system_tenant::system_tenant_id())
            .fetch_optional(&state.pool)
            .await?
        }
        (None, Some(name)) => {
            sqlx::query_as(
                "SELECT id, name, url, tracking_template, product_origin
                       FROM affiliate_products
                      WHERE name = $1 AND is_active IS NOT FALSE
                        AND (tenant_id IS NULL OR tenant_id = $2 OR tenant_id = $3)
                      ORDER BY created_at ASC LIMIT 1",
            )
            .bind(name)
            .bind(tenant_id)
            .bind(crate::system_tenant::system_tenant_id())
            .fetch_optional(&state.pool)
            .await?
        }
        (None, None) => None,
    };
    if product_id_req.is_some() && product.is_none() {
        return Err(AppError::NotFound(
            "That offer is not in your catalogue any more — refresh the list and pick it again."
                .into(),
        ));
    }
    let target_software = product
        .as_ref()
        .and_then(|p| p.1.clone())
        .or_else(|| name_req.map(str::to_string));
    let Some(target_software) = target_software else {
        return Err(AppError::Validation(
            "Choose the product this link promotes.".into(),
        ));
    };
    let id = Uuid::new_v4();
    let code = format!("TRACK{}", &id.to_string().replace("-", "")[..12]);
    let product_id = product.as_ref().map(|p| p.0);
    let target_url = product
        .as_ref()
        .and_then(|p| expand_share_url(p.3.as_deref(), p.2.as_deref(), &code));
    sqlx::query("INSERT INTO affiliate_links (id, affiliate_id, target_software, tracking_code, commission_rate, tenant_id, product_id, target_url) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(id)
        .bind(&affiliate_id)
        .bind(&target_software)
        .bind(&code)
        .bind(commission_rate)
        .bind(tenant_id)
        .bind(product_id)
        .bind(&target_url)
        .execute(&state.pool)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id.to_string(),
            "tracking_code": code,
            "commission_rate": commission_rate,
            "product_id": product_id.map(|v| v.to_string()),
            "product_origin": product.as_ref().and_then(|p| p.4.clone()),
            "share_url": target_url,
        })),
    ))
}

/// NOTE: `track_conversion` (`POST /api/v1/affiliate-conversions`) was REMOVED with kanban
/// t_617e957b — zero callers fleet-wide, and its PARTIAL `affiliate_commissions` insert (no
/// product_id / earned_at) duplicated the real ledger writes in `tag_logic` and the cross-app
/// webhook. See src/api_router.rs for the route-side note.
/// NOTE: `track_click` (GET /api/v1/track-click) was deleted with kanban t_813d51d4 — a no-op
/// stub that answered a constant `{"tracked":true}` and wrote nothing, with zero callers
/// fleet-wide and no reader of `affiliate_clicks` (see the note in `src/api_router.rs`).
/// A cross-app affiliate upgrade event (internal, x-internal-key).
///
/// Called by the other Swift apps (WorkflowSwift, CoreSwift, IncentiveSwift, etc.) when a
/// user — who was originally a FunnelSwift lead provisioned a free account via a system
/// tag — upgrades to a paid plan. Credits the referring affiliate PERMANENTLY: there is no
/// cookie/attribution expiry, so every upgrade (today, a year from now, after a downgrade
/// and re-upgrade) credits the same affiliate.
///
/// WHO-IS-CREDITED (CEO ruling 2026-12-15, bus 6065/6066; refined t_5869ceb1): the money event
/// carries the affiliate `affiliate_id` INLINE. Three states:
///   * PRESENT non-empty string = that named affiliate is credited directly — the receiver never
///     consults another table to know who is credited, so a replay reproduces the same result
///     from the payload alone.
///   * PRESENT null / empty = explicitly unattributed — NO affiliate and NO lead-originator
///     fallback (an "unattributed" event must never credit a historical originator).
///   * ABSENT = legacy fallback to the lead's originating user account
///     (leads.created_by -> affiliates.user_id) so a sender that has not added the field yet
///     still credits correctly.
pub async fn handle_affiliate_upgrade_event(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let key = headers
        .get("x-internal-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if state.internal_sync_key.is_empty() || key != state.internal_sync_key {
        return Err(AppError::Unauthorized("Invalid internal key".into()));
    }

    let email = payload["email"].as_str().unwrap_or("");
    let source_app = payload["source_app"].as_str().unwrap_or("");
    let plan_name = payload["plan_name"].as_str().unwrap_or("");
    // Inline attribution (CEO ruling 2026-12-15, bus 6065/6066; refined t_5869ceb1): the money
    // event carries the affiliate id INSIDE the payload. Three states:
    //   * PRESENT non-empty string = authoritative — credit the named id, never consult the
    //     (person, product) attribution lookup for who-is-credited.
    //   * PRESENT null / empty = explicitly unattributed — NO affiliate, NO lead-originator
    //     fallback (an "unattributed" event must never credit a historical originator).
    //   * ABSENT = legacy fallback to the lead-originator lookup below.
    let inline_attribution = classify_affiliate_attribution(&payload);
    // EXACT ENTRY (kanban t_e2a6f982): the sibling app's price is the MONEY this commission is
    // computed from. A JSON string (the exact digits) or a number is parsed by Decimal — never
    // `as_f64` — and more than 4 decimal places is refused by the parser rather than rounded.
    let plan_price = crate::exact_decimal::from_value("plan_price", payload.get("plan_price"))
        .map_err(AppError::BadRequest)?
        .unwrap_or(Decimal::ZERO);
    let event_id = payload["event_id"].as_str().map(|s| s.to_string());

    if email.is_empty() || source_app.is_empty() {
        return Err(AppError::BadRequest(
            "email and source_app are required".into(),
        ));
    }

    // Idempotency: skip if this exact upgrade event was already credited.
    if let Some(ref eid) = event_id {
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM affiliate_commissions WHERE metadata->>'event_id' = $1)",
        )
        .bind(eid)
        .fetch_one(&state.pool)
        .await?;
        if already {
            return Ok(Json(json!({"status": "already-credited", "event_id": eid})));
        }
    }

    // Resolve the lead by email — the join key captured when the free account was provisioned.
    let lead: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, created_by FROM leads WHERE email = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(email)
    .fetch_optional(&state.pool)
    .await?;
    let Some((lead_id, created_by)) = lead else {
        return Ok(Json(json!({"status": "no-lead", "email": email})));
    };

    // Resolve the affiliate. Inline named id first (authoritative), explicit-none returns
    // no-affiliate immediately (no fallback), else the lead's originating user account
    // (permanent link) — the fallback for senders that have not added the field.
    let mut affiliate_id;
    let mut rate;
    let mut affiliate_window;
    match &inline_attribution {
        InlineAttribution::ExplicitNone => {
            // Key PRESENT but null/empty — explicitly unattributed. Never credit a historical
            // originator for an event the sender marked as having no affiliate.
            return Ok(Json(json!({
                "status": "no-affiliate",
                "email": email,
                "reason": "affiliate_id was null",
            })));
        }
        InlineAttribution::Named(inline_id) => {
            // The inline affiliate_id is the affiliate's `user_id` (a UUID) — the id the flagship
            // named at provisioning time, and the same column the lead-originator fallback below
            // resolves by. `affiliates.id` is a display code ("AFF-…") that never crosses an app
            // boundary, so it is NOT the lookup key here.
            let Ok(inline_uuid) = Uuid::parse_str(inline_id) else {
                return Ok(Json(json!({
                    "status": "no-affiliate",
                    "email": email,
                    "affiliate_id": inline_id,
                })));
            };
            let affiliate: Option<(String, Option<Decimal>, Option<i32>)> = sqlx::query_as(
                "SELECT id, commission_rate, attribution_window_months FROM affiliates WHERE user_id = $1 AND is_active = true LIMIT 1",
            )
            .bind(inline_uuid)
            .fetch_optional(&state.pool)
            .await?;
            let Some((aid, arate, awindow)) = affiliate else {
                return Ok(Json(json!({
                    "status": "no-affiliate",
                    "email": email,
                    "affiliate_id": inline_id,
                })));
            };
            affiliate_id = aid;
            rate = arate;
            affiliate_window = awindow;
        }
        InlineAttribution::Absent => {
            let Some(user_id) = created_by else {
                return Ok(Json(json!({"status": "no-affiliate", "email": email})));
            };
            let affiliate: Option<(String, Option<Decimal>, Option<i32>)> = sqlx::query_as(
                "SELECT id, commission_rate, attribution_window_months FROM affiliates WHERE user_id = $1 AND is_active = true LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await?;
            let Some((aid, arate, awindow)) = affiliate else {
                return Ok(Json(json!({"status": "no-affiliate", "email": email})));
            };
            affiliate_id = aid;
            rate = arate;
            affiliate_window = awindow;
        }
    }

    // Resolve the affiliate product by source app. The ONE reader of this column, with a
    // deterministic plan-aware tiebreak — see src/affiliate_products.rs for the decision and
    // migration 075 for the database-side invariant it relies on.
    let product_id = crate::affiliate_products::resolve_active_by_source_app(
        &state.pool,
        source_app,
        Some(plan_name),
    )
    .await?;

    // ── (person, product) attribution — first touch wins (kanban t_e54fd761, rule 4). ──────────
    // When the money event carries an inline affiliate_id, that named affiliate is already
    // authoritative for this event (CEO ruling, bus 6065/6066) — so the stored attribution is
    // never consulted to override it. We still record the first touch (ON CONFLICT DO NOTHING on
    // the unique (lead_id, product_id)) so the pair is captured for future lookup-path events.
    // Without an inline id, the stored attribution IS the override: a person referred to a second
    // product by a second affiliate credits THAT affiliate, never the first product's.
    if let Some(pid) = product_id {
        if matches!(inline_attribution, InlineAttribution::Absent) {
            let stored: Option<String> = sqlx::query_scalar(
                "SELECT a.id FROM affiliate_attributions aa
                  JOIN affiliates a ON a.id = aa.affiliate_id
                 WHERE aa.lead_id = $1 AND aa.product_id = $2 LIMIT 1",
            )
            .bind(lead_id)
            .bind(pid)
            .fetch_optional(&state.pool)
            .await?;
            if let Some(stored_id) = stored {
                let row: Option<(String, Option<Decimal>, Option<i32>)> = sqlx::query_as(
                    "SELECT id, commission_rate, attribution_window_months FROM affiliates
                      WHERE id = $1 AND is_active = true LIMIT 1",
                )
                .bind(&stored_id)
                .fetch_optional(&state.pool)
                .await?;
                if let Some((sid, srate, swindow)) = row {
                    affiliate_id = sid;
                    rate = srate;
                    affiliate_window = swindow;
                }
            } else {
                let _ = sqlx::query(
                    "INSERT INTO affiliate_attributions (lead_id, product_id, affiliate_id, tenant_id)
                     VALUES ($1, $2, $3, (SELECT tenant_id FROM leads WHERE id = $1))
                     ON CONFLICT (lead_id, product_id) DO NOTHING",
                )
                .bind(lead_id)
                .bind(pid)
                .bind(&affiliate_id)
                .execute(&state.pool)
                .await?;
            }
        } else {
            let _ = sqlx::query(
                "INSERT INTO affiliate_attributions (lead_id, product_id, affiliate_id, tenant_id)
                 VALUES ($1, $2, $3, (SELECT tenant_id FROM leads WHERE id = $1))
                 ON CONFLICT (lead_id, product_id) DO NOTHING",
            )
            .bind(lead_id)
            .bind(pid)
            .bind(&affiliate_id)
            .execute(&state.pool)
            .await?;
        }
    }

    // Commission = the offer's own shape (kanban t_ef7052c9): a flat partner offer pays its flat
    // amount, everything else keeps the percentage maths in `commission_for`. The terms come back with
    // the amount so the row can be explained later.
    let offer = crate::commission::offer_commission(
        &state.pool,
        product_id,
        plan_price,
        rate.unwrap_or(Decimal::ZERO),
    )
    .await;
    // The attribution window is applied SERVER-SIDE, when the commission is computed (kanban
    // t_e76597e1). Two independent terms both must still be open: the affiliate's OWN snapshot
    // (the value in force when they were approved — NULL = lifetime) and the per-offer window
    // (migration 176 — a partner's contract may be 6 months while the software is lifetime).
    if crate::commission::attribution_expired(
        &state.pool,
        Some(lead_id),
        offer.attribution_window_months,
    )
    .await
        || crate::commission::attribution_expired(&state.pool, Some(lead_id), affiliate_window)
            .await
    {
        return Ok(Json(json!({
            "status": "attribution-expired",
            "event_id": event_id,
            "product_id": product_id.map(|v| v.to_string()),
            "window_months": offer.attribution_window_months,
            "affiliate_window_months": affiliate_window,
        })));
    }
    let commission = offer.amount;

    let id = Uuid::new_v4();
    // Metadata is a display record the console renders, so its numbers stay JSON numbers; the
    // money that is DECIDED here is `commission`, computed from the exact decimal above.
    let metadata = json!({
        "source_app": source_app,
        "plan_name": plan_name,
        "plan_price": plan_price.to_f64().unwrap_or(0.0),
        "event_id": event_id,
        "product_origin": offer.origin,
        "commission_type": offer.commission_type,
        "currency": offer.currency,
        "hold_days": offer.hold_days,
    });
    // A sibling app reporting a purchase IS the earning event: the referred customer has started
    // paying. It was written as 'pending' here and NOTHING in the codebase ever changed it, so an
    // affiliate's money stayed "pending" for ever however many customers upgraded. `earned_at` dates
    // it, and a later downgrade reverses it with its own date.
    // THE DATABASE DECIDES, NOT A PRE-CHECK (2026-12-11). The SELECT EXISTS above is the friendly
    // fast path; the unique index on `idempotency_key` is the guarantee. A None here means this
    // purchase is already credited and the timeline must not be written a second time either.
    let purchase_key = crate::commission::purchase_key(&payload);
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO affiliate_commissions (id, affiliate_id, lead_id, product_id, amount, status, earned_at, metadata, tenant_id, idempotency_key)
         VALUES ($1, $2, $3, $4, $5, 'earned', NOW(), $6, (SELECT tenant_id FROM leads WHERE id = $3), $7)
         ON CONFLICT (idempotency_key) DO NOTHING
         RETURNING id",
    )
    .bind(id)
    .bind(&affiliate_id)
    .bind(lead_id)
    .bind(product_id)
    .bind(commission)
    .bind(&metadata)
    .bind(purchase_key.as_deref())
    .fetch_optional(&state.pool)
    .await?;
    if inserted.is_none() {
        return Ok(Json(json!({
            "status": "already-credited",
            "event_id": event_id,
            "purchase_key": purchase_key,
        })));
    }

    // And the dated timeline entry, so this shows on both dashboards as "upgraded <date>". The
    // moving tenant belongs to the SIBLING's database, so it is passed as unknown and the lead is
    // found by email instead — the affiliate's history is the point, not the workspace id.
    if let Err(e) = crate::plan_movement::record(
        &state.pool,
        crate::plan_movement::Report {
            tenant_id: None,
            lead_email: Some(email),
            to_plan: plan_name,
            // The timeline row is a display record (`f64` on its struct); the money decided above
            // is already exact. This conversion happens after the commission is stored.
            to_price: plan_price.to_f64().unwrap_or(0.0),
            from: None,
            event_key: event_id.as_deref(),
            force_movement: Some("upgrade"),
            affiliate_hint: Some(affiliate_id.as_str()),
        },
    )
    .await
    {
        tracing::error!(%email, error = %e, "could not date this upgrade on the affiliate timeline");
    }

    Ok(Json(json!({
        "status": "credited",
        "id": id.to_string(),
        "affiliate_id": affiliate_id,
        "product_id": product_id.map(|v| v.to_string()),
        "plan_name": plan_name,
        "plan_price": plan_price.to_f64().unwrap_or(0.0),
        "commission": commission.to_f64().unwrap_or(0.0),
    })))
}

#[cfg(test)]
mod tests {
    use super::{classify_affiliate_attribution, expand_share_url, InlineAttribution};
    use serde_json::json;

    #[test]
    fn affiliate_present_null_is_explicit_none_not_absent() {
        // kanban t_5869ceb1: a PRESENT-but-null key is an explicit "no affiliate", never a
        // fallback trigger. If it were classified Absent the handler would consult the lead
        // originator and could credit a historical affiliate for an unattributed event.
        let payload = json!({"affiliate_id": null});
        assert!(matches!(
            classify_affiliate_attribution(&payload),
            InlineAttribution::ExplicitNone
        ));
    }

    #[test]
    fn affiliate_present_empty_string_is_explicit_none() {
        let payload = json!({"affiliate_id": ""});
        assert!(matches!(
            classify_affiliate_attribution(&payload),
            InlineAttribution::ExplicitNone
        ));
        let payload = json!({"affiliate_id": "   "});
        assert!(matches!(
            classify_affiliate_attribution(&payload),
            InlineAttribution::ExplicitNone
        ));
    }

    #[test]
    fn affiliate_absent_is_absent_legacy_fallback() {
        // Key entirely absent keeps the legacy lead-originator fallback for senders that have
        // not added the field yet.
        let payload = json!({"email": "a@b.c"});
        assert!(matches!(
            classify_affiliate_attribution(&payload),
            InlineAttribution::Absent
        ));
    }

    #[test]
    fn affiliate_present_nonempty_string_is_named() {
        // The classifier only distinguishes non-empty string vs null/empty vs absent; UUID
        // validity is the handler's job (Uuid::parse_str), so a plain token is enough here and
        // avoids a hardcoded UUID literal (gate rule 5a).
        let payload = json!({"affiliate_id": "affiliate-user-token"});
        assert!(matches!(
            classify_affiliate_attribution(&payload),
            InlineAttribution::Named(ref s) if s == "affiliate-user-token"
        ));
    }

    #[test]
    fn a_tracking_template_owns_the_link() {
        // The partner's own parameter wins over the destination: it is the thing the partner reads.
        assert_eq!(
            expand_share_url(
                Some("https://partner.test/?ref={code}"),
                Some("https://ignored.test/"),
                "TRACK1"
            )
            .as_deref(),
            Some("https://partner.test/?ref=TRACK1")
        );
    }

    #[test]
    fn a_template_without_the_token_still_carries_the_code() {
        assert_eq!(
            expand_share_url(Some("https://partner.test/apply"), None, "TRACK1").as_deref(),
            Some("https://partner.test/apply?ref=TRACK1")
        );
    }

    #[test]
    fn a_destination_gets_the_code_appended() {
        assert_eq!(
            expand_share_url(None, Some("https://adaswift.com/"), "TRACK1").as_deref(),
            Some("https://adaswift.com/?ref=TRACK1")
        );
        // A destination that already has a query keeps it.
        assert_eq!(
            expand_share_url(None, Some("https://x.test/p?a=1"), "TRACK1").as_deref(),
            Some("https://x.test/p?a=1&ref=TRACK1")
        );
    }

    #[test]
    fn no_usable_destination_means_no_partner_link() {
        assert_eq!(expand_share_url(None, None, "TRACK1"), None);
        // A non-http scheme is not a destination an affiliate can promote.
        assert_eq!(
            expand_share_url(None, Some("javascript:alert(1)"), "TRACK1"),
            None
        );
        assert_eq!(expand_share_url(Some("   "), None, "TRACK1"), None);
    }
}
