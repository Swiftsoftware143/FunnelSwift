use crate::error::AppError;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Evaluates tag rules when tags change on a lead.
/// Returns (tags_to_remove, tags_to_add) based on active rules.
pub async fn evaluate_tag_rules(
    pool: &PgPool,
    tenant_id: Uuid,
    current_tags: &[Value],
    newly_assigned_tag_ids: &[Uuid],
) -> std::result::Result<(Vec<String>, Vec<String>), AppError> {
    if newly_assigned_tag_ids.is_empty() {
        return Ok((vec![], vec![]));
    }

    // Get active rules that trigger on any of the newly assigned tags
    let rules = sqlx::query_as::<_, (String, String, Option<Uuid>, Option<String>)>(
        r#"
        SELECT r.action_type, t.name AS trigger_tag_name, r.action_tag_id, at.name AS action_tag_name
        FROM tag_rules r
        JOIN tags t ON t.id = r.trigger_tag_id
        LEFT JOIN tags at ON at.id = r.action_tag_id
        WHERE (r.tenant_id = $1 OR r.tenant_id = $3)
          AND r.is_active = true
          AND r.trigger_tag_id = ANY($2)
        "#
    )
    .bind(tenant_id)
    .bind(newly_assigned_tag_ids)
    // $3 — the fleet's system tenant (its rules apply to every workspace). BOUND, never a UUID
    // literal in the SQL text: see crate::system_tenant (kanban t_92ce05b3).
    .bind(crate::system_tenant::system_tenant_id())
    .fetch_all(pool)
    .await?;

    let mut to_remove: Vec<String> = vec![];
    let mut to_add: Vec<String> = vec![];

    // Get current tag names for lookup
    let current_tag_names: Vec<String> = current_tags
        .iter()
        .filter_map(|t| t.as_str().map(|s| s.to_string()))
        .collect();

    for (action_type, _trigger_name, _action_tag_id, action_tag_name) in rules {
        match action_type.as_str() {
            "remove_tag" => {
                if let Some(ref name) = action_tag_name {
                    if current_tag_names.contains(name) && !to_remove.contains(name) {
                        to_remove.push(name.clone());
                    }
                }
            }
            "add_tag" => {
                if let Some(ref name) = action_tag_name {
                    if !current_tag_names.contains(name) && !to_add.contains(name) {
                        to_add.push(name.clone());
                    }
                }
            }
            "replace" => {
                // Remove all current tags, add the action tag
                for t in &current_tag_names {
                    if !to_remove.contains(t) {
                        to_remove.push(t.clone());
                    }
                }
                if let Some(ref name) = action_tag_name {
                    if !to_add.contains(name) {
                        to_add.push(name.clone());
                    }
                }
            }
            _ => {}
        }
    }

    Ok((to_remove, to_add))
}

/// System tag IDs (deterministic namespace-based UUIDs)
pub const SOLD_TAG_ID: &str = "3b008e4a-dbc8-5558-8762-2e1787ec7c2c";
pub const QUALIFIED_TAG_ID: &str = "15698a9a-67fe-5bf1-9aac-1dcd7a1ccd9e";
pub const SOLD_TAG_NAME: &str = "Sold";
pub const QUALIFIED_TAG_NAME: &str = "Qualified";

/// The shared temperature vocabulary. Seeded as system tags by migration 192, so the two apps
/// speak the SAME names and the standard tags sync 1:1 by name. WARM IS THE DEFAULT and `hot` is
/// the one temperature tag a lead carries — the word `cold` is retired (David 2026-12-20: "the
/// software is for warm and hot leads; if it's not tagged for hot then it's automatically warm").
/// Ordered HOTTEST FIRST: `hot` > `warm`.
pub const TEMPERATURE_TAGS: [&str; 2] = ["hot", "warm"];

/// Enforce the temperature rule: a lead carries AT MOST ONE temperature tag.
///
/// `hot` and `warm` are one axis, not two independent labels. WARM IS THE DEFAULT — a lead that
/// is not tagged `hot` is warm. When both are present the HOTTEST wins (`hot` > `warm`) and the
/// cooler is dropped IN THE SAME WRITE — so tagging a warm lead hot cools nothing and never leaves
/// both on the lead, and a `warm` tag can never cool a lead that is already hot (first paid deal
/// -> hot). The retired word `cold` is not a temperature tag at all, so it neither wins nor drops.
///
/// Matching is case/space-insensitive; the returned names are the EXACT strings dropped, for the
/// change log and the cross-app `remove_tags` sync.
pub fn enforce_temperature_exclusivity(tags: &mut Vec<String>) -> Vec<String> {
    let winner = TEMPERATURE_TAGS
        .iter()
        .find(|t| tags.iter().any(|x| x.trim().eq_ignore_ascii_case(t)))
        .copied();
    let Some(winner) = winner else {
        return vec![];
    };
    let mut dropped = Vec::new();
    tags.retain(|x| {
        let is_temperature = TEMPERATURE_TAGS
            .iter()
            .any(|t| x.trim().eq_ignore_ascii_case(t));
        if is_temperature && !x.trim().eq_ignore_ascii_case(winner) {
            dropped.push(x.clone());
            false
        } else {
            true
        }
    });
    dropped
}

/// Is this a tag whose row the APP ITSELF reads — i.e. deleting or renaming it silently switches a
/// documented behaviour off?
///
/// Measured 2026-10-31 (live `funnelswift`): no tag with id 3b008e4a… (Sold) existed, so every
/// paid upgrade ran `apply_sold_to_tenant_leads`, found no tag row and returned 0 with a WARN —
/// "Sold system tag (id=…) not found - skipping auto-apply" — so a customer who bought a plan had
/// no lead marked Sold and the "Sold removes Qualified" rule never fired. Migration 115 measured the
/// same shape on 2026-10-22 (`count(*) FROM tags` = 3: not one system tag existed, and the
/// tag→free-account executor was dead until that file re-seeded the seven free tags). Both breakages
/// had exactly one cause: `DELETE /api/v1/tags/:id` lets an admin delete a SYSTEM tag, and there is
/// no repair path in the product — the only recovery is another migration.
///
/// Two classes are reserved, and both are read by this crate rather than by a human:
///  * the lifecycle pair — `apply_sold_to_tenant_leads` resolves Sold BY ID (this constant) and
///    writes `SOLD_TAG_NAME` into `leads.tags`, while the seeded `Sold removes Qualified` tag rule
///    is keyed on both ids. A rename breaks it too: the lead's stored string would no longer match
///    any tag row, which is the exact defect `update_tag`'s rename rewrite exists to prevent;
///  * any tag carrying a free-account mapping (`provisions_account`) — `app_provision` resolves it BY
///    NAME out of this table, so losing the row switches tag-driven signup off.
///
/// Everything else that is `is_system` stays deletable: the fleet's shared vocabulary (Referral,
/// Website, …) is the operator's to retire.
pub fn is_platform_reserved(id: Uuid, is_system: bool, provisions_account: bool) -> bool {
    if !is_system {
        return false;
    }
    let id = id.to_string();
    id == SOLD_TAG_ID || id == QUALIFIED_TAG_ID || provisions_account
}

/// The one sentence an operator reads when they try to delete or rename a reserved tag.
pub fn reserved_refusal(name: &str) -> String {
    format!(
        "\"{name}\" is a tag FunnelSwift itself uses: a paid upgrade marks every lead in the workspace \
         with it, and a tag that provisions a free account signs a lead up in another app. Deleting or \
         renaming it would switch that off for every workspace with no way back. Recolour it, or turn \
         its Free plan mapping off, instead."
    )
}

/// Auto-apply the "Sold" tag to all leads in a tenant when the plan the tenant was just put on is
/// a PAID one, which in turn triggers the "Sold removes Qualified" tag rule via assign_lead_tags.
///
/// The paid test is `plans.price > 0` — the PLAN ROW, not a slug literal (kanban t_3641f326).
/// It used to be `matches!(new_plan_slug, "pro" | "enterprise")`, a vocabulary that exists only on
/// a from-zero install: live's slugs are capture-free / kinetic-free / capture-starter /
/// kinetic-pro / suite / agency, so on live the test could never be true and no upgrade ever
/// reached this branch. `plans.price` is `double precision NOT NULL DEFAULT 0` and is what the
/// operator actually prices the tier at (measured 2026-10-02: live 9/9/29/79, from-zero 29/79/199
/// for the paid tiers), so it is true on BOTH databases.
pub async fn apply_sold_to_tenant_leads(
    pool: &PgPool,
    tenant_id: Uuid,
    new_plan_id: Uuid,
) -> std::result::Result<u64, AppError> {
    // The caller (`set_active_plan`) has already proven this plan exists, so a miss here is a
    // real anomaly: treat it as unpaid and say so rather than assuming a paid tier.
    let plan: Option<(String, f64)> =
        sqlx::query_as("SELECT slug, COALESCE(price, 0)::float8 FROM plans WHERE id = $1")
            .bind(new_plan_id)
            .fetch_optional(pool)
            .await?;
    let (new_plan_slug, new_plan_price) = match plan {
        Some(row) => row,
        None => {
            tracing::warn!(
                plan = %new_plan_id,
                tenant = %tenant_id,
                "apply_sold: plan row not found — treating the upgrade as unpaid and applying no Sold tag"
            );
            return Ok(0);
        }
    };

    let is_paid = new_plan_price > 0.0;
    if !is_paid {
        tracing::info!(
            "apply_sold: plan {} (price {}) is not paid, skipping",
            new_plan_slug,
            new_plan_price
        );
        return Ok(0);
    }

    // Verify Sold tag exists
    let sold_tag_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tags WHERE id = $1::uuid)")
            .bind(Uuid::parse_str(SOLD_TAG_ID).expect(" SOLD_TAG_ID is a valid UUID constant"))
            .fetch_one(pool)
            .await
            .unwrap_or(false);

    if !sold_tag_exists {
        tracing::warn!(
            "Sold system tag (id={}) not found - skipping auto-apply for tenant {}",
            SOLD_TAG_ID,
            tenant_id
        );
        return Ok(0);
    }

    // Find all leads in this tenant that don't already have Sold
    // and update their tags to include "Sold", then evaluate rules
    let leads: Vec<(Uuid, Option<Value>)> =
        sqlx::query_as("SELECT id, tags FROM leads WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_all(pool)
            .await?;

    let mut updated_count = 0u64;
    let sold_tag_name = SOLD_TAG_NAME.to_string();

    for (lead_id, tags_val) in &leads {
        let mut current_tags: Vec<String> = match tags_val {
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => vec![],
        };

        if current_tags.contains(&sold_tag_name) {
            continue; // Already has Sold
        }

        // Add Sold tag — a paid plan is a first paid deal, so the lead is now HOT, not warm
        // (David 2026-12-19, kanban t_1ba76eeb). Both are applied here and the temperature rule
        // below drops any warm in the SAME write.
        current_tags.push(sold_tag_name.clone());
        current_tags.push("hot".to_string());

        // Evaluate tag rules (this will auto-remove Qualified if the rule is active)
        let newly_assigned_ids =
            vec![Uuid::parse_str(SOLD_TAG_ID).expect(" SOLD_TAG_ID is a valid UUID constant")];
        let (to_remove, to_add) = evaluate_tag_rules(
            pool,
            tenant_id,
            &current_tags
                .iter()
                .map(|s| Value::String(s.clone()))
                .collect::<Vec<_>>(),
            &newly_assigned_ids,
        )
        .await?;

        // Apply rule results
        current_tags.retain(|t| !to_remove.contains(t));
        for t in &to_add {
            if !current_tags.contains(t) {
                current_tags.push(t.clone());
            }
        }

        // Temperature rule: hot wins over warm — the ones dropped are folded into the change
        // log and the cross-app `remove_tags` sync below, so CoreSwift cools the same contact.
        let temperature_drops = enforce_temperature_exclusivity(&mut current_tags);

        let tags_json: Value = Value::Array(
            current_tags
                .iter()
                .map(|t| Value::String(t.clone()))
                .collect(),
        );

        sqlx::query("UPDATE leads SET tags = $1::jsonb, updated_at = NOW() WHERE id = $2")
            .bind(&tags_json)
            .bind(lead_id)
            .execute(pool)
            .await?;

        // Log changes — added is Sold AND hot (a paid plan is a first paid deal -> hot), removed is
        // the rule-driven removals plus any warm the temperature rule dropped in this write.
        let added = vec![sold_tag_name.clone(), "hot".to_string()];
        let mut removed = to_remove.clone();
        for d in &temperature_drops {
            if !removed.contains(d) {
                removed.push(d.clone());
            }
        }
        log_tag_change(
            pool,
            tenant_id,
            *lead_id,
            &added,
            &removed,
            "plan_upgrade",
            None,
        )
        .await?;

        // Fire cross-app sync to CoreSwift through the CONTACT WRITER (POST /api/external/contacts)
        // — the same door lead capture uses, never a second writer (David 2026-12-19, kanban
        // t_1ba76eeb). The lead's full current tag list travels as `tags`; the names this write took
        // off (warm and rule removals) travel as `remove_tags` so the hub cools the same
        // contact. Fire-and-forget; `pushable_body` refuses harness-residue addresses.
        let lead_info: Option<(String, String, String, Option<String>, Option<String>)> =
            sqlx::query_as(
                "SELECT COALESCE(name, ''), COALESCE(email, ''), COALESCE(phone, ''), company, source \
                 FROM leads WHERE id = $1",
            )
            .bind(lead_id)
            .fetch_optional(pool)
            .await
            .unwrap_or(None);

        if let Some((lname, lemail, lphone, lcompany, lsource)) = lead_info {
            let payload = crate::coreswift::LeadPayload {
                email: (!lemail.is_empty()).then_some(lemail),
                phone: (!lphone.is_empty()).then_some(lphone),
                name: (!lname.is_empty()).then_some(lname),
                company: lcompany,
                tags: current_tags.clone(),
                source: lsource.filter(|s| !s.trim().is_empty()),
                list_id: None,
                fields: Default::default(),
            };
            let removed_sync = removed.clone();
            let db = (*pool).clone();
            tokio::spawn(async move {
                let _ = crate::coreswift::push_tag_change_to_coreswift(
                    &db,
                    tenant_id,
                    payload,
                    &removed_sync,
                )
                .await;
            });
        }

        updated_count += 1;
    }

    tracing::info!(
        "Auto-applied Sold tag to {} leads in tenant {} (upgraded to {})",
        updated_count,
        tenant_id,
        new_plan_slug
    );

    Ok(updated_count)
}

/// Logs tag changes for audit trail and cross-app sync
pub async fn log_tag_change(
    pool: &PgPool,
    tenant_id: Uuid,
    lead_id: Uuid,
    added_tags: &[String],
    removed_tags: &[String],
    triggered_by: &str,
    tagged_by: Option<Uuid>,
) -> std::result::Result<(), AppError> {
    sqlx::query(
        r#"INSERT INTO tag_change_log (tenant_id, lead_id, added_tags, removed_tags, triggered_by, tagged_by)
           VALUES ($1, $2, $3::jsonb, $4::jsonb, $5, $6)"#,
    )
    .bind(tenant_id)
    .bind(lead_id)
    .bind(serde_json::to_value(added_tags).unwrap_or_default())
    .bind(serde_json::to_value(removed_tags).unwrap_or_default())
    .bind(triggered_by)
    .bind(tagged_by)
    .execute(pool)
    .await?;

    Ok(())
}

/// LEAD BANK (kanban t_c9efd489): keep `leads.is_affiliate` true to the live affiliate table for one
/// email. A lead is an affiliate exactly when an ACTIVE affiliate row carries the same (normalised)
/// address — the "one person, one record" link. Called on approve/reject and on a lead email change.
pub async fn sync_lead_affiliate_flag(
    pool: &PgPool,
    email: &str,
) -> std::result::Result<bool, AppError> {
    let norm = email.trim().to_lowercase();
    let is_affiliate: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM affiliates \
          WHERE lower(email) = $1 AND is_active = true AND COALESCE(approval_status, 'active') = 'active')",
    )
    .bind(&norm)
    .fetch_one(pool)
    .await?;

    sqlx::query("UPDATE leads SET is_affiliate = $1, updated_at = NOW() WHERE lower(email) = $2")
        .bind(is_affiliate)
        .bind(&norm)
        .execute(pool)
        .await?;

    Ok(is_affiliate)
}

/// LEAD BANK (kanban t_c9efd489): every approved affiliate is a lead — one record, flagged. Returns
/// the existing lead id when one already carries the email (any tenant; "one person, one record"),
/// otherwise creates the lead in the affiliate's own tenant with `source = 'affiliate'`.
pub async fn ensure_affiliate_lead(
    pool: &PgPool,
    tenant_id: Uuid,
    name: &str,
    email: &str,
) -> std::result::Result<Uuid, AppError> {
    let norm = email.trim().to_lowercase();
    if let Some(id) = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM leads WHERE lower(email) = $1 ORDER BY created_at ASC LIMIT 1",
    )
    .bind(&norm)
    .fetch_optional(pool)
    .await?
    {
        return Ok(id);
    }

    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO leads (id, tenant_id, name, email, source, status, stage, is_affiliate) \
         VALUES ($1, $2, $3, $4, 'affiliate', 'new', 'New', true)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(name)
    .bind(&norm)
    .execute(pool)
    .await?;

    Ok(id)
}

/// Attribute affiliate commissions when a lead is tagged with a system tag that is
/// linked to an affiliate product (the tag-based routing signal).
///
/// David's model: affiliate products = the SwiftSoftware products; a system tag points at one.
/// When a lead flowing through FunnelSwift gets that tag, record a pending commission
/// linking the referring affiliate → lead → product. The actual amount is filled in
/// later when the upsell happens inside the respective app (the tag is always the
/// free-plan connection).
pub async fn attribute_affiliate_on_tags(
    pool: &PgPool,
    lead_id: Uuid,
    newly_assigned_tag_ids: &[Uuid],
) -> std::result::Result<(), AppError> {
    if newly_assigned_tag_ids.is_empty() {
        return Ok(());
    }

    // Resolve the user account the lead flowed through (the affiliate attribution anchor).
    let created_by: Option<Uuid> = sqlx::query_scalar("SELECT created_by FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_optional(pool)
        .await?
        .flatten();
    let Some(user_id) = created_by else {
        return Ok(());
    };

    // Resolve the affiliate for that user account — only if they signed up for the
    // affiliate program (admin / non-affiliate users have no affiliate record → no attribution).
    let affiliate_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM affiliates WHERE user_id = $1 AND is_active = true LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let Some(affiliate_id) = affiliate_id else {
        return Ok(());
    };

    // Find active affiliate products linked to any of the newly-assigned tags.
    //
    // THE DECISION (kanban t_c06d643c, recorded here because this query is the call site that makes
    // the tag vocabulary load-bearing): the tag vocabulary IS product-owned platform seed data, so
    // it was RESTORED under the System tenant by migration 0060 rather than the reader being
    // deleted. Evidence for the restore arm: every tag this query can act on is declared by a
    // migration (000001_initial.sql:263-285 the 22 shared tags, 043:13-39 the seven per-app Free
    // tags, 0014:5-12 Sold/Qualified), each Free tag is the routing signal for exactly one app's
    // free tier, and deleting the System tenant CASCADE-deleted the whole set (tags.is_system = 0 on
    // a table of 5 rows, every affiliate_products.system_tag_id NULL) which is why this SELECT
    // resolved zero products and recorded no commission for any tag. 0060 restores the taxonomy and
    // links each product to its tag, which is the state this query needs; the sibling reader
    // affiliate_tracking_handler::handle_affiliate_upgrade_event resolves by source_app instead.
    // Whoever changes this predicate is changing the affiliate money path - keep the link and this
    // reader in step, and keep `is_active = true` here (a retired product stops being attributable).
    let product_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM affiliate_products WHERE system_tag_id = ANY($1) AND is_active = true",
    )
    .bind(newly_assigned_tag_ids)
    .fetch_all(pool)
    .await?;

    for product_id in product_ids {
        // ATTRIBUTION ON THE (PERSON, PRODUCT) PAIR (kanban t_e54fd761). This is the canonical
        // record of WHO referred this person to THIS product — distinct from the commission ledger
        // below, which is the money. First touch wins per pair: the unique (lead_id, product_id)
        // index makes a later affiliate's write a no-op, so the affiliate credited for app A never
        // bleeds into app B, and a later affiliate never overwrites the first on the same product.
        let _ = sqlx::query(
            "INSERT INTO affiliate_attributions (lead_id, product_id, affiliate_id, tenant_id)
             VALUES ($1, $2, $3, (SELECT tenant_id FROM leads WHERE id = $1))
             ON CONFLICT (lead_id, product_id) DO NOTHING",
        )
        .bind(lead_id)
        .bind(product_id)
        .bind(&affiliate_id)
        .execute(pool)
        .await?;

        // At most ONE commission row per (lead, product) — the row is never duplicated, and what
        // happens when the tag is applied AGAIN depends on the STATUS that row is already in
        // (kanban t_769b93ba):
        //
        //   pending  — the attribution already stands; skip. Unchanged, and it is what makes the same
        //              tag applied twice still leave exactly one row (t_d4ce013c leg C).
        //   reversed — there are TWO ways a row gets here and they must NOT be conflated:
        //                * `reverse_affiliate_on_tags` below withdrew it because the tag that
        //                  produced it came OFF the lead. It marks the row
        //                  `metadata->>'reversed_by' = 'tag_removed'`, and for THAT row re-applying
        //                  the tag is the operator asking for the attribution back, so the row is
        //                  RE-OPENED to pending (and the mark is consumed).
        //                * `plan_movement.rs:189` withdrew it because the customer LEFT a paying
        //                  plan. That one stays reversed: a tag coming back is not a payment, and
        //                  re-opening it would invent money the customer is not paying. Only the
        //                  authoritative money event un-reverses this one (a real conversion sets
        //                  `earned` and clears `reversed_at`, `plan_movement.rs:172`).
        //              Either way it is the SAME row, never a second one; its affiliate, amount and
        //              metadata are kept.
        //   earned / paid — settled money. The authoritative money event is the conversion webhook,
        //              not the tag, so a re-tag never rewrites or re-opens it.
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM affiliate_commissions WHERE lead_id = $1 AND product_id = $2 LIMIT 1",
        )
        .bind(lead_id)
        .bind(product_id)
        .fetch_optional(pool)
        .await?;
        match status.as_deref() {
            Some("reversed") => {
                let reopened = sqlx::query(
                    "UPDATE affiliate_commissions
                        SET status = 'pending', reversed_at = NULL,
                            metadata = metadata - 'reversed_by'
                      WHERE lead_id = $1 AND product_id = $2 AND status = 'reversed'
                        AND metadata->>'reversed_by' = 'tag_removed'",
                )
                .bind(lead_id)
                .bind(product_id)
                .execute(pool)
                .await?;
                if reopened.rows_affected() > 0 {
                    tracing::info!(%lead_id, %product_id,
                        "affiliate commission RE-OPENED to pending — the tag that produces it is back on the lead");
                }
                continue;
            }
            Some(_) => continue,
            None => {}
        }

        // A pending commission used to be written with the amount HARDCODED to 0 and no record of
        // what rate applied, so the row could never be explained or paid. It now carries the rate the
        // one resolver decided, an estimate of what it is worth at the product's list price, and the
        // rule that produced the rate. The authoritative money event remains the conversion webhook,
        // which recomputes from the real sale amount.
        let resolved =
            crate::commission::resolve(pool, Some(product_id), Some(&affiliate_id)).await;
        let list_price: Option<Decimal> =
            sqlx::query_scalar("SELECT price FROM affiliate_products WHERE id = $1")
                .bind(product_id)
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
        // The offer's own shape (kanban t_ef7052c9): a flat partner offer's estimate IS its flat
        // amount, so the pending row does not promise a percentage the offer will never pay.
        let offer = crate::commission::offer_commission(
            pool,
            Some(product_id),
            list_price.unwrap_or(Decimal::ZERO),
            resolved.rate,
        )
        .await;
        let estimate = offer.amount;
        let meta = sqlx::types::Json(serde_json::json!({
            "rate": crate::commission::display_f64(resolved.rate),
            "rate_source": resolved.source,
            "rate_explanation": resolved.explanation,
            "rate_group": resolved.group_name,
            "list_price": list_price.map(crate::commission::display_f64),
            "estimate": crate::commission::display_f64(estimate),
            "product_origin": offer.origin,
            "commission_type": offer.commission_type,
            "currency": offer.currency,
            "hold_days": offer.hold_days,
            "note": "pending: computed from the product list price; the conversion webhook recomputes from the real sale amount",
        }));

        sqlx::query(
            "INSERT INTO affiliate_commissions (id, affiliate_id, lead_id, product_id, amount, status, metadata, tenant_id)
             VALUES ($1, $2, $3, $4, $5, 'pending', $6, (SELECT tenant_id FROM leads WHERE id = $3))",
        )
        .bind(Uuid::new_v4())
        .bind(&affiliate_id)
        .bind(lead_id)
        .bind(product_id)
        .bind(estimate)
        .bind(meta)
        .execute(pool)
        .await?;
    }

    Ok(())
}

/// RETRACT the tag-based attribution when a product-linked system tag comes OFF a lead.
///
/// kanban t_769b93ba. `attribute_affiliate_on_tags` above is the one writer of the tag-driven
/// commission, and until this card there was no counter-writer: the lead modal's picker can only
/// ADD tags (`apply_lead_tags` merges), so an operator who tagged a lead with the WRONG
/// product-linked system tag left a pending `affiliate_commissions` row behind that nothing in the
/// app could retract — a mis-tag was also a mis-attribution.
///
/// THE DECISION (one arm, chosen by measurement, recorded at the call site): a removed tag REVERSES
/// the row — `status = 'reversed', reversed_at = NOW()` — it does NOT delete it.
///
///   * `src/plan_movement.rs:189` is the app's existing withdrawal mechanism for exactly this money
///     (`status = 'reversed', reversed_at = NOW()` when the customer leaves a paying plan), and
///     `reversed_at` is the column that records WHEN. Deleting the row would erase the audit trail of
///     an attribution that really was made, and would leave nothing for the un-reversal below.
///   * Only a row still `pending` is withdrawn. `pending` means "attributed at tag time, computed
///     from the product list price" (`attribute_affiliate_on_tags` writes it that way; the
///     authoritative money event is the conversion webhook). A row that has already moved on —
///     `earned`/`paid` — is left EXACTLY as it is: withdrawing settled money because a label was
///     taken off a lead is not this arm's business.
///   * The withdrawal is not one-way, and its un-doing is PRECISE. This arm marks the row it
///     withdrew (`metadata->>'reversed_by' = 'tag_removed'`), so re-applying the tag re-opens exactly
///     that row to `pending` (the `Some("reversed")` arm of `attribute_affiliate_on_tags`) — while a
///     row `plan_movement.rs` reversed because the customer left a paying plan keeps no such mark and
///     STAYS reversed, because a tag coming back is not a payment. A real conversion un-reverses that
///     one the only other way there is (`earned` + `reversed_at = NULL`, `plan_movement.rs:172`).
///     Still at most one row per (lead, product).
///
/// `removed_tag_ids` are the tags this request took off the lead; `remaining_tag_ids` are the tags
/// still on it. A product is withdrawn only if NO tag left on the lead still points at it, so a
/// product reachable through a second tag keeps its attribution.
pub async fn reverse_affiliate_on_tags(
    pool: &PgPool,
    lead_id: Uuid,
    removed_tag_ids: &[Uuid],
    remaining_tag_ids: &[Uuid],
) -> std::result::Result<u64, AppError> {
    if removed_tag_ids.is_empty() {
        return Ok(0);
    }

    // Products the tags that came OFF the lead point at (the same predicate, and the same
    // `is_active = true` guard, as the attribution reader above — a retired product is not money).
    let removed_products: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM affiliate_products WHERE system_tag_id = ANY($1) AND is_active = true",
    )
    .bind(removed_tag_ids)
    .fetch_all(pool)
    .await?;
    if removed_products.is_empty() {
        return Ok(0);
    }

    // …minus the ones a tag STILL on the lead points at: the attribution survives if the lead is
    // still reachable to that product through another tag.
    let still_linked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM affiliate_products WHERE system_tag_id = ANY($1) AND is_active = true",
    )
    .bind(remaining_tag_ids)
    .fetch_all(pool)
    .await?;

    let to_reverse: Vec<Uuid> = removed_products
        .into_iter()
        .filter(|p| !still_linked.contains(p))
        .collect();
    if to_reverse.is_empty() {
        return Ok(0);
    }

    // `reversed_by` is what makes the un-reversal precise: `attribute_affiliate_on_tags` re-opens a
    // reversed row ONLY when this arm is the one that reversed it. A row `plan_movement.rs` reversed
    // (the customer left a paying plan) carries no such mark and stays reversed — a tag coming back is
    // not a payment.
    let res = sqlx::query(
        "UPDATE affiliate_commissions
            SET status = 'reversed', reversed_at = NOW(),
                metadata = coalesce(metadata, '{}'::jsonb)
                           || jsonb_build_object('reversed_by', 'tag_removed')
          WHERE lead_id = $1 AND product_id = ANY($2) AND status = 'pending'",
    )
    .bind(lead_id)
    .bind(&to_reverse)
    .execute(pool)
    .await?;

    if res.rows_affected() > 0 {
        tracing::info!(%lead_id, rows = res.rows_affected(),
            "affiliate commission REVERSED — the tag that produced it was removed from the lead");
    }
    Ok(res.rows_affected())
}

/// SET-BASED form of the counter-writer above, for the tag DELETE arm (kanban t_ca4693e3).
///
/// The SAME rule, the same mark and the same restraint as `reverse_affiliate_on_tags` — and it lives
/// here, beside it, so the tag-attribution money rule has one home: only a `pending` row is withdrawn,
/// it is REVERSED (`status='reversed'`, `reversed_at=NOW()`) and marked
/// `metadata->>'reversed_by' = 'tag_removed'` (never deleted, and a row that has already settled —
/// `earned`/`paid` — is left exactly as it is), and a product stays attributed when a tag STILL on the
/// lead points at it.
///
/// The only difference is the shape: deleting a tag strips the name from EVERY lead that carried it in
/// one transaction, so "no remaining tag on this lead points at this product" is evaluated once,
/// set-based, against each lead's OWN stored list — which the caller has already stripped, so what is
/// read here IS the remaining list. That is also why the caller must run this BEFORE deleting the tag
/// row: `affiliate_products.system_tag_id` is `ON DELETE SET NULL`, so after the delete the product
/// link is gone and the attribution could never be resolved (or retracted) again.
pub async fn reverse_affiliate_on_tags_bulk(
    conn: &mut sqlx::PgConnection,
    lead_ids: &[Uuid],
    removed_tag_ids: &[Uuid],
) -> std::result::Result<u64, AppError> {
    if lead_ids.is_empty() || removed_tag_ids.is_empty() {
        return Ok(0);
    }

    // The products the deleted tag(s) pointed at (the same predicate, and the same `is_active`
    // guard, as `attribute_affiliate_on_tags` and the per-lead withdrawal above), minus the ones a
    // tag STILL on the lead points at.
    let res = sqlx::query(
        "UPDATE affiliate_commissions c
            SET status = 'reversed', reversed_at = NOW(),
                metadata = coalesce(c.metadata, '{}'::jsonb)
                           || jsonb_build_object('reversed_by', 'tag_removed')
          WHERE c.status = 'pending'
            AND c.lead_id = ANY($1::uuid[])
            AND c.product_id IN (SELECT id FROM affiliate_products
                                  WHERE system_tag_id = ANY($2::uuid[]) AND is_active = true)
            AND NOT EXISTS (
                SELECT 1
                  FROM leads l
                  JOIN tags t ON (t.tenant_id = l.tenant_id OR t.is_system = true)
                             AND l.tags @> to_jsonb(t.name)
                  JOIN affiliate_products p ON p.system_tag_id = t.id AND p.is_active = true
                 WHERE l.id = c.lead_id AND p.id = c.product_id)",
    )
    .bind(lead_ids)
    .bind(removed_tag_ids)
    .execute(conn)
    .await?;

    if res.rows_affected() > 0 {
        tracing::info!(
            rows = res.rows_affected(),
            leads = lead_ids.len(),
            "affiliate commissions REVERSED — the tag that produced them was DELETED"
        );
    }
    Ok(res.rows_affected())
}
