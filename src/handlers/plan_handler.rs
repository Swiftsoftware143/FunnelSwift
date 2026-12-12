use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::handlers::checkout_handler::is_hosted_payment_url;
use crate::models::plan::*;
use crate::state::AppState;
use crate::tag_logic;
use sqlx::Row;

// ── Column-width guards for the plan writers ──

/// Column widths these two writers bind into, read from the LIVE schema (`plans`), so nothing that
/// fits today is refused and a value that never fit stops reaching the INSERT.
///
/// MEASURED LIVE 2026-11-27 at the origin: `POST /api/v1/plans` answered
/// `500 {"error":"Database error"}` for a 300-character `name`, for a `name` holding U+0000, and for a
/// 20-character `billing_cycle` (`varchar(10)`) — three ways to lose the whole plan save with no field
/// named. `PUT /api/v1/plans/{id}` binds the same values, so a rename could lose an edit the same way.
/// A NUL is not storable in ANY text/varchar column (`invalid byte sequence for encoding "UTF8": 0x00`),
/// and the plan editor is a PANEL door: the operator is present and can fix the text, so the value is
/// REFUSED with a 422 that names the field (the public capture doors scrub instead — see
/// `security::lead_fields`).
const PLAN_NAME_CHARS: usize = 255; // plans.name
const PLAN_SLUG_CHARS: usize = 255; // plans.slug
/// `plans.billing_cycle`.
const BILLING_CYCLE_CHARS: usize = 10;
/// `plans.payment_provider`.
const PAYMENT_PROVIDER_CHARS: usize = 64;

/// Refuse a plan text field the column cannot hold, naming it, instead of failing inside the INSERT.
fn check_plan_text(value: &str, max_chars: usize, label: &str) -> AppResult<()> {
    crate::security::display_name::check_len(value, max_chars, label)
        .map_err(AppError::UnprocessableEntity)
}

// ── Retired `features` keys ──

/// Refuse a plan `features` object that carries the RETIRED key `card_types`.
///
/// **The decision (kanban t_cbd500ca, 2026-09-26): `plans.features.card_types` is RETIRED**, not
/// promoted to an enforced per-plan card-kind matrix. Every plan that carried it held
/// `["bio-link","digital-card","mini-page"]` — a THIRD spelling that was read by no code at all
/// (`grep -rn "card_types" src/ www-app/ www-admin/ migrations/ docs/ scripts/` found doc comments
/// only) and that cannot be promoted honestly:
///
/// * `digital-card` is not a card type this service can produce (`card_types::canonical` returns
///   `None` for it), while Suite and Agency — which DO carry `"mini_funnels": true` — omit
///   `mini-funnel` from the same list, so promoting it verbatim would both offer a bogus kind and
///   take a real one away from paying plans;
/// * the enforced per-plan card gate already exists and is BOOLEAN: the `has_mini_funnels` column
///   with the `mini_funnels` jsonb override (`features.rs::flag_jsonb_key`, applied by
///   `kinetic_handler.rs::create_card`). The plan matrix's jsonb vocabulary has no list shape at
///   all, and which plan sells which card archetype is a product decision (architecture lane).
///
/// Migration 063 removes the key from every row; this guard is what makes the retirement STICKY —
/// a future UI, seed or gate cannot re-open the drift by writing the key back. The canonical ids are
/// named in the refusal from their ONE declaration, [`crate::card_types::CARD_TYPES`].
fn reject_retired_feature_keys(features: &serde_json::Value) -> AppResult<()> {
    if features.get("card_types").is_some() {
        return Err(AppError::BadRequest(format!(
            "features.card_types is retired (kanban t_cbd500ca) and cannot be written back: it was \
             dead data in a third spelling of the card kinds ([\"bio-link\",\"digital-card\",\
             \"mini-page\"]) read by no code, and `digital-card` is not a card type this service can \
             produce. The card ids are {} (src/card_types.rs); which kinds a plan sells is enforced \
             by the `has_mini_funnels` column and the `mini_funnels` feature flag. Send the features \
             map without `card_types`.",
            crate::card_types::CARD_TYPES.join(", ")
        )));
    }
    Ok(())
}

/// The `plans.side` vocabulary the rest of the product actually reads. `plan_resolver::ProductSide`
/// treats the capture product as `main` (or `both`) and the kinetic product as `kinetic` (or
/// `both`), so a stored value outside that set makes the plan invisible to the side it was meant
/// for — the plan picker stops listing it and the free-tier resolver stops finding it.
///
/// The console's plan editor used to post `capture`, which no resolver matches, and because the
/// store took any string, editing a plan silently detached it (measured live 2026-10-19: a plan put
/// to `capture` dropped out of the price-0 `main|both` set). The editor now posts `main`, and this
/// guard is the durable half: `capture` is normalised to `main` so an already-cached console cannot
/// corrupt a row, and anything else is refused instead of stored.
fn canonical_plan_side(side: &str) -> AppResult<&'static str> {
    match side.trim().to_ascii_lowercase().as_str() {
        "main" | "capture" => Ok("main"),
        "kinetic" => Ok("kinetic"),
        "both" => Ok("both"),
        other => Err(AppError::BadRequest(format!(
            "side must be one of main, kinetic or both ('capture' is accepted as an alias of main); got '{other}'. \
             The plan resolver reads main|both for the capture side and kinetic|both for the kinetic side, \
             so any other value would hide the plan from every side."
        ))),
    }
}

// ── Affiliate Product Auto-Sync helpers ──

/// THE ONE WRITER of a plan-derived affiliate product (kanban t_6d326447).
///
/// **The decision: ONE WRITER.** Every plan -> product materialisation in this service goes through
/// this function, and this function takes NOT ONE commercial value from its caller: it reads
/// `name`, `price` and `commission_rate` off the `plans` row itself, because the plan is the source
/// of truth for what its product sells at and pays. Callers only decide WHEN a product must exist
/// (`create_plan`/`update_plan` sync eagerly, `admin_sync_affiliate_products` backfills the products
/// that are missing). Neither caller knows a column value any more.
///
/// Measured before the change: the two other materialisation routes each carried their own
/// hand-rolled `INSERT ... VALUES (..., 10.0)` — `POST /api/v1/admin/affiliate-products/sync`
/// (affiliate_product_handler.rs) and `POST /api/v1/internal/sync-affiliate-plan` (the route the
/// sibling plan sync posted to — RETIRED in kanban t_141162e7) — with a LITERAL 10.0 rate, no
/// description and no category_id. A probe plan with `plans.commission_rate = 7.5` therefore
/// materialised `default_commission_rate = 10.00` through either route and `7.50` through this one:
/// the commission a plan product advertised depended on WHICH route created the row. The cross-app
/// route is gone; the one that remains delegates here and carries no value of its own.
///
/// **`is_active` is deliberately NOT synced** (kanban t_9c30ce49). It is a lifecycle flag owned by
/// the product's own screen (`PUT /api/v1/affiliate-products/:id`) and by
/// [`deactivate_affiliate_product_for_plan`] when the plan is deleted. This function rewrites the
/// product's COMMERCIAL fields only: name, description, price, commission. Measured before the
/// change: an admin retired a plan-derived product and then edited the plan's price → the product
/// came back `is_active = true` with no mention in the UI.
///
/// The alternative ("the plan owns it") is not available in this schema: `plans` has no `is_active`
/// column at all, so a plan-level flag would have to be invented (column + migration + an admin
/// control that does not exist) while the product checkbox already writes the real one.
///
/// A brand-new product still starts ACTIVE — it takes the column's own `DEFAULT true`, so a new
/// plan is sellable and this function never mentions the flag.
///
/// Returns the id of the product this plan owns (inserted or refreshed), or `AppError::NotFound`
/// when there is no such plan — a plan-derived product without its plan has no commission to carry.
///
/// **The OWNER is DECIDED here, not derived from a caller (kanban t_3152f9ba).** A plan is
/// platform-level: `plans` has no `tenant_id` column at all (migration 000001), and the affiliate
/// catalogue lives in the fleet's SYSTEM tenant — [`crate::system_tenant`] names "the plan-derived
/// affiliate products" as exactly the rows that tenant owns. Measured live 2026-10-02: all 7
/// `affiliate_products` rows, including both REAL plan-derived ones ("FunnelSwift Kinetic Free",
/// "FunnelSwift Capture Free"), are system-tenant.
///
/// This function used to take an `Option<Uuid>` `tenant_id` and, on `None`, pick the owner with
/// `SELECT id FROM tenants ORDER BY created_at LIMIT 1` — *whichever workspace is OLDEST*. All three
/// `/api/v1/plans` call sites passed `None`, so a platform plan's product was stamped with a
/// **workspace** id chosen by creation order: today the operator's own tenant `88a13d86…`, on a fresh
/// install, a restored dump, or after the oldest tenant is retired → a CUSTOMER's workspace. That
/// parameter is GONE and there is no fallback left to choose it: the only value written is the system
/// tenant, from its ONE definition. The backfill route used to pass the *caller's* tenant
/// (`AuthUser.tenant_id`) — the same defect with a different chooser — and now passes nothing.
///
/// The decided owner is asserted on BOTH arms: an insert stamps it, and an update REPAIRS a row whose
/// workspace owner came from the old fallback. Nothing else writes `plan_id` (the console's
/// create/update routes never set it), so no deliberate admin choice is overridden by the repair.
pub async fn sync_plan_to_affiliate_product(
    pool: &sqlx::PgPool,
    plan_id: uuid::Uuid,
) -> Result<Option<uuid::Uuid>, crate::error::AppError> {
    // The values come from the PLAN, never from a caller (t_6d326447).
    let plan: Option<(String, Decimal, Decimal)> =
        sqlx::query_as("SELECT name, price, commission_rate FROM plans WHERE id = $1")
            .bind(plan_id)
            .fetch_optional(pool)
            .await?;
    let Some((plan_name, plan_price, commission_rate)) = plan else {
        return Err(crate::error::AppError::NotFound(format!(
            "plan {plan_id} not found — a plan-derived affiliate product takes its name, price and \
             commission from its plan"
        )));
    };
    let name = plan_name.as_str();
    let price = plan_price;

    // A PAID plan owns NO affiliate product, by design — so do not ask the database to make one.
    //
    // Migration 070's trigger `enforce_affiliate_products_are_free` refuses any product linked to a
    // plan whose price is not zero ("affiliates may only hand out free plans; the customer upgrades
    // in app and pays for it themselves"), and the admin backfill route has honoured that rule as a
    // READ since it shipped. The three plan-save call sites did not: every save of a paid plan
    // (measured live 2026-10-31: Agency / Scale, $79, saved repeatedly) ran the INSERT, the trigger
    // refused it, and the caller logged `affiliate product sync failed` for a write that can never
    // succeed. The rule lives in the ONE writer, so all three call sites inherit it.
    //
    // This arm also closes the hole the trigger structurally cannot see: the trigger fires on the
    // PRODUCT row, and pricing a plan up writes only the PLAN row — so a product created while its
    // plan was free stays ACTIVE after the plan costs money, which would let an affiliate hand out a
    // plan the customer is now charged for. Retiring it here is the only writer of `plan_id` acting.
    if !price.is_zero() {
        let retired = sqlx::query(
            "UPDATE affiliate_products SET is_active = false, updated_at = NOW() \
             WHERE plan_id = $1 AND is_active = true",
        )
        .bind(plan_id)
        .execute(pool)
        .await?;
        if retired.rows_affected() > 0 {
            tracing::info!(
                plan_id = %plan_id,
                plan = name,
                price = %price,
                retired = retired.rows_affected(),
                "affiliate product retired: the plan is PAID, and an affiliate may only hand out a free plan"
            );
        }
        return Ok(None);
    }

    // Look up the FunnelSwift Plans category; fall back to any available category
    let category_id: Option<uuid::Uuid> = match sqlx::query_scalar(
        "SELECT id FROM product_categories WHERE slug = 'funnelswift-plans' LIMIT 1",
    )
    .fetch_optional(pool)
    .await?
    {
        Some(id) => Some(id),
        None => {
            // Fallback: try to get any category
            sqlx::query_scalar::<_, uuid::Uuid>("SELECT id FROM product_categories LIMIT 1")
                .fetch_optional(pool)
                .await?
        }
    };

    // The plan-derived product's OWNER, DECIDED (kanban t_3152f9ba): the fleet's SYSTEM tenant — the
    // same tenant that owns the other catalogue rows and the categories they point at. Bound from its
    // ONE definition (`system_tenant.rs`), so this is not a UUID literal and not "the oldest tenant".
    let effective_tenant_id: uuid::Uuid = crate::system_tenant::system_tenant_id();

    // The owner must EXIST before it is stamped: `affiliate_products.tenant_id` is a real foreign
    // key, so a sentinel with no `tenants` row fails every insert (measured live 2026-10-19: the
    // catalogue was empty and every plan create/edit logged the constraint violation). Repaired
    // here, by the one function that writes the owner, so the fix covers all three call sites.
    crate::system_tenant::ensure_system_tenant(pool).await?;

    // Check if affiliate product already exists for this plan
    let existing: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM affiliate_products WHERE plan_id = $1")
            .bind(plan_id)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

    let description = format!("{} — FunnelSwift Plan", name);

    if existing > 0 {
        // Update existing. `is_active` is deliberately absent from this SET list: a plan edit must
        // not resurrect a product an admin retired (kanban t_9c30ce49). `tenant_id` IS set: the
        // owner is the decided system tenant (t_3152f9ba), so a row a caller-scoped or oldest-tenant
        // fallback put in a workspace CONVERGES on the first plan edit instead of keeping a
        // workspace owner forever. Nothing else writes `plan_id`, so no admin choice is overridden.
        sqlx::query(
            r#"UPDATE affiliate_products SET
                tenant_id = $1,
                name = $2,
                description = $3,
                price = $4,
                default_commission_rate = $5,
                updated_at = NOW()
            WHERE plan_id = $6"#,
        )
        .bind(effective_tenant_id)
        .bind(name)
        .bind(&description)
        .bind(price)
        .bind(commission_rate)
        .bind(plan_id)
        .execute(pool)
        .await?;
    } else {
        // Insert new. `affiliate_products.id` has NO column default, so the id must be supplied or
        // the INSERT dies on a NOT NULL violation (measured: every new plan produced no product at
        // all, because the caller discarded the error — kanban t_9c30ce49). `is_active` is left out
        // on purpose so the column DEFAULT owns "a new plan is sellable".
        sqlx::query(
            r#"INSERT INTO affiliate_products
                (id, tenant_id, name, description, price, default_commission_rate, category_id, plan_id, owner_name, product_type, source_app)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'SwiftSoftware', 'software', 'funnelswift')"#
        )
        .bind(uuid::Uuid::new_v4())
        .bind(effective_tenant_id)
        .bind(name)
        .bind(&description)
        .bind(price)
        .bind(commission_rate)
        .bind(category_id)
        .bind(plan_id)
        .execute(pool)
        .await?;
    }

    // Hand the caller back the product this plan owns, so a route can report what it touched
    // without re-deriving the id (the cross-app sync answers with it).
    let product_id: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM affiliate_products WHERE plan_id = $1 ORDER BY created_at LIMIT 1",
    )
    .bind(plan_id)
    .fetch_optional(pool)
    .await?;

    Ok(product_id)
}

/// Set the affiliate product to inactive when a plan is deleted, preserving historical data.
async fn deactivate_affiliate_product_for_plan(
    pool: &sqlx::PgPool,
    plan_id: uuid::Uuid,
) -> Result<(), crate::error::AppError> {
    sqlx::query(
        "UPDATE affiliate_products SET is_active = false, updated_at = NOW() WHERE plan_id = $1 AND is_active = true"
    )
    .bind(plan_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// The `plans` column list and the `Plan` row shape, in ONE place.
///
/// The money columns (`price`, `annual_price`, `commission_rate`) are selected WITHOUT a `::float8`
/// cast so they decode straight into `Plan`'s `Decimal` fields — money never passes through an f64
/// on the way out of the database (the migration that widens these columns to `numeric(14,4)`).
///
/// This is a MACRO, not a `const` spliced in with `format!`: `concat!` takes literals, so the
/// query text is assembled at COMPILE time and no SQL is built at run time (pre-build gate rule
/// 5d, kanban t_92ce05b3). Values were always bound; only the column list is interpolated.
macro_rules! plan_select {
    ($tail:literal) => {
        concat!(
            "SELECT id, name, slug, price, \
    annual_price, commission_rate, \
    side, max_custom_domains, max_cards, max_qr_codes, max_action_buttons, max_forms, \
    max_leads, max_tags, max_team_members, max_ocr_scans, has_webhooks, has_api, \
    has_dual_routing, has_mini_funnels, has_card_gating, has_remove_branding, \
    has_white_label, has_multi_tenant, has_analytics, has_import_export, billing_cycle, \
    purchase_url, payment_provider, COALESCE(is_active, true) AS is_active, \
    features, created_at, updated_at FROM plans ",
            $tail
        )
    };
}

pub async fn list_plans(State(state): State<AppState>) -> AppResult<Json<Vec<Plan>>> {
    let plans = sqlx::query_as::<_, Plan>(plan_select!("ORDER BY price"))
        .fetch_all(&state.pool)
        .await?;

    Ok(Json(plans))
}

/// `GET /api/v1/public/plans` — the prices this install actually sells, for the ANONYMOUS
/// marketing pricing page.
///
/// Why this exists (measured 2026-10-30): `www/pricing.html` tells the visitor that "Every price
/// below is the one this install sells", while its cards are hand-authored HTML wired to nothing.
/// An operator price change in the console therefore left the public page quoting a number the
/// app no longer charges, and no check anywhere on the box could see the drift. The page now
/// reads its amounts from here and keeps its authored copy.
///
/// The payload is deliberately tiny and carries nothing a tenant owns: the plan name and slug the
/// visitor clicks, the two prices the card prints, the product side that groups them, and the
/// allowance caps each card prints (leads / tags / card scans / forms / custom domains) so the
/// marketing page can paint the same record the app enforces instead of hand-authored numbers
/// that drift. No ids, no feature flags, no purchase URLs — those stay on the authenticated
/// `/api/v1/plans` the console reads. It also carries the operator's own `payment_instructions`
/// (2026-11-17), because a visitor deciding to buy is exactly who needs to know how this
/// installation can take the money while no card provider is configured.
/// It sits on [`crate::auth::route_policy::PUBLIC_ROUTES`] on purpose: a stranger is exactly who
/// needs a price.
pub async fn public_plans(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let rows = sqlx::query(
        "SELECT name, slug, price::float8 AS price, \
                COALESCE(annual_price, 0)::float8 AS annual_price, \
                COALESCE(billing_cycle, 'month') AS billing_cycle, \
                COALESCE(side, 'both') AS side, \
                max_leads, max_tags, max_ocr_scans, max_forms, max_custom_domains \
           FROM plans WHERE COALESCE(is_active, true) ORDER BY price, slug",
    )
    .fetch_all(&state.pool)
    .await?;

    let plans: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let price = r.get::<f64, _>("price");
            let annual_price = r.get::<f64, _>("annual_price");
            // TWO RAILS (ARCHITECTURE 4.17): today's price is the CARD price; the list price is
            // derived (÷ 0.95 to the cent) and PayPal pays it. Computed here, once, from integer
            // cents — never a second editable number.
            let card_cents = (price * 100.0).round() as i64;
            let annual_cents = (annual_price * 100.0).round() as i64;
            let month = crate::payment_processors::rails::prices_for(
                crate::payment_processors::rails::Rail::Card,
                card_cents,
            );
            let year = crate::payment_processors::rails::prices_for(
                crate::payment_processors::rails::Rail::Card,
                annual_cents,
            );
            json!({
                "name": r.get::<String, _>("name"),
                "slug": r.get::<String, _>("slug"),
                "price": price,
                "annual_price": annual_price,
                "billing_cycle": r.get::<String, _>("billing_cycle"),
                "side": r.get::<String, _>("side"),
                "pricing": {
                    "monthly": {
                        "card_cents": month.charged_cents,
                        "list_cents": month.list_cents,
                        "discount_cents": month.discount_cents,
                    },
                    "yearly": {
                        "card_cents": year.charged_cents,
                        "list_cents": year.list_cents,
                        "discount_cents": year.discount_cents,
                    },
                    "copy": crate::payment_processors::rails::CARD_DISCOUNT_COPY,
                },
                // The same caps the plan row enforces. `null`/`-1` means "no limit recorded".
                "limits": {
                    "leads": r.get::<Option<i32>, _>("max_leads"),
                    "tags": r.get::<Option<i32>, _>("max_tags"),
                    "ocr_scans": r.get::<Option<i32>, _>("max_ocr_scans"),
                    "forms": r.get::<Option<i32>, _>("max_forms"),
                    "custom_domains": r.get::<Option<i32>, _>("max_custom_domains"),
                },
            })
        })
        .collect();

    // HOW TO PAY while this installation has no card provider (2026-11-17). The operator writes his
    // own payment details once on the Payment Providers screen; every signed-in buyer already reads
    // them on the Upgrade screen and in the receipt mail, but a VISITOR on the public pricing page
    // had no way to see them — so the one rail this install can actually collect on was invisible
    // everywhere a customer decides to buy. Empty/absent keeps the page exactly as it shipped.
    let settings = crate::platform_settings::load(&state.pool).await;
    let payment_instructions = settings
        .payment_instructions
        .filter(|v| !v.trim().is_empty());

    Ok(Json(json!({
        "plans": plans,
        "payment_instructions": payment_instructions,
    })))
}

/// `PUT /api/v1/admin/plans/:id/listing` — retire a plan from the catalogue, or put it back on sale.
///
/// Body: `{"is_active": true|false}`.
///
/// Why this exists (measured 2026-11-15): `DELETE /api/v1/admin/plans/:id` refuses to remove a plan
/// any workspace sits on — `tenant_plan_subscriptions.plan_id` is ON DELETE NO ACTION — and both that
/// refusal and the console's disabled Delete button told the operator to "switch the plan off
/// instead". `plans` carried no lifecycle column at all (36 columns, none of them `is_active`), so
/// there was nothing to switch: an obsolete plan stayed on sale for ever.
///
/// `is_active = false` means HIDDEN FROM SALE, never "off": the row, its subscribers, its limits and
/// its features are untouched, every workspace already on it keeps working, and only the anonymous
/// price list (`GET /api/v1/public/plans`, the one the marketing pricing page reads) stops offering
/// it. The reply names how many workspaces still hold the plan, so the operator knows who keeps it.
pub async fn set_plan_listing(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let is_active = body
        .get("is_active")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| {
            AppError::BadRequest(
                "Say whether the plan should be listed: {\"is_active\": true} or {\"is_active\": false}."
                    .into(),
            )
        })?;

    let name: Option<String> = sqlx::query_scalar("SELECT name FROM plans WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let name = name.ok_or_else(|| AppError::NotFound("Plan not found".into()))?;

    // ONE WRITER of this column. Nothing else in the app writes `plans.is_active`, so the badge the
    // console paints is always the value this route last set.
    sqlx::query("UPDATE plans SET is_active = $2, updated_at = NOW() WHERE id = $1")
        .bind(id)
        .bind(is_active)
        .execute(&state.pool)
        .await?;

    let holders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tenant_plan_subscriptions WHERE plan_id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);

    let message = if is_active {
        format!("{name} is on sale again: it is offered to new customers.")
    } else if holders == 0 {
        format!("{name} is no longer offered to new customers. Nothing was deleted.")
    } else {
        format!(
            "{name} is no longer offered to new customers. The {holders} workspace{} already on it keep it, with its limits and features.",
            if holders == 1 { "" } else { "s" }
        )
    };

    Ok(Json(json!({
        "status": "ok",
        "plan": name,
        "is_active": is_active,
        "tenants_on_plan": holders,
        "message": message,
    })))
}

/// A plan's `purchase_url` is a hosted payment page an OPERATOR types in, so refuse a typo at
/// SAVE time instead of at the till.
///
/// The checkout refuses a link that is not a full `https://` address
/// (`checkout_handler::is_hosted_payment_url`), which is right for a buyer — but the operator only
/// found out when a customer pressed Buy: measured live 2026-10-25, `PUT /api/v1/plans/{id}` stored
/// `buy.stripe.com/not-a-url` and answered "Plan updated". An empty box stays allowed (a plan that
/// is free, or sold another way, carries no link).
fn require_hosted_payment_url(raw: &str) -> AppResult<()> {
    let u = raw.trim();
    if u.is_empty() || is_hosted_payment_url(u) {
        return Ok(());
    }
    Err(AppError::BadRequest(
        "The payment link must be a full https:// address, for example https://buy.stripe.com/abc123. \
         It is where a buyer is sent when they pick this plan, so a link without https:// cannot take \
         a payment. Leave the box empty if this plan is not sold by link."
            .into(),
    ))
}

/// THE DEAD LINK REFUSED AT SAVE TIME (2026-11-11).
///
/// `require_hosted_payment_url` above proves the SHAPE of a payment link; it cannot tell a live page
/// from a slug that was retired, mistyped, or pasted from a different product. Measured live on this
/// app: `PUT /api/v1/plans/{id}` stored `https://buy.stripe.com/probe-dead-…` and answered "Plan
/// updated" — so the plan stayed on sale-by-link and a buyer pressing Upgrade was handed a 404. That
/// is the same defect that made every CoreSwift plan page dead (card: "every paid plan's payment
/// page answers 404"), and the fix belongs at the moment the operator pastes the link, not in the
/// buyer's face.
///
/// The verdict is deliberately CONSERVATIVE — it refuses only what is definitively dead:
/// * a transport failure that proves there is no such host (`is_connect`: DNS failure, refused
///   connection);
/// * a `404 Not Found` / `410 Gone` from the host that answered.
///
/// Anything else is accepted, including `2xx`/`3xx`, and the 4xx a real payment page returns to a
/// robot (`401`, `403`, `405`, `429`) — refusing those would block the operator's working Stripe /
/// PayPal page for a reason that has nothing to do with the money reaching him. A TIMEOUT is not a
/// verdict either: we could not look, so the save goes through rather than failing on our own
/// network hiccup. The probe never follows more than 6 redirects and never takes longer than 6 s, so
/// an operator's save is not held hostage by a slow host.
async fn require_hosted_payment_url_resolves(raw: &str) -> AppResult<()> {
    let url = raw.trim().to_string();
    if url.is_empty() {
        return Ok(());
    }
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::limited(6))
        .user_agent(
            "Mozilla/5.0 (compatible; FunnelSwift-link-check/1.0; +https://funnelswift.net)",
        )
        .build()
    {
        Ok(c) => c,
        // A client we cannot build is OUR problem, not the operator's: never block the save on it.
        Err(_) => return Ok(()),
    };
    let verdict = match client.get(&url).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if status == 404 || status == 410 {
                Some(format!(
                    "the payment page answered {status} (it does not exist any more)"
                ))
            } else {
                None
            }
        }
        Err(e) if e.is_connect() => Some(
            "the address could not be reached at all (no such site, or the connection was refused)"
                .to_string(),
        ),
        // Timeout or a mid-flight failure: we could not verify it, so we do not refuse it.
        Err(_) => None,
    };
    match verdict {
        None => Ok(()),
        Some(why) => Err(AppError::BadRequest(format!(
            "That payment link did not work, so it was NOT saved: {why}. A buyer pressing Upgrade on \
             this plan would have landed on that broken page. Open the link in your own browser \
             first, copy the address a buyer should see, and paste that — or leave the box empty if \
             this plan is not sold by link."
        ))),
    }
}

pub async fn create_plan(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<CreatePlanRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    if let Some(f) = &req.features {
        reject_retired_feature_keys(f)?;
    }
    if let Some(url) = req.purchase_url.clone() {
        require_hosted_payment_url(&url)?;
        // A link that is well-formed but dead is refused here, before it can be offered to a buyer.
        require_hosted_payment_url_resolves(&url).await?;
    }
    let plan_id = Uuid::new_v4();
    check_plan_text(&req.name, PLAN_NAME_CHARS, "name")?;
    check_plan_text(&req.slug, PLAN_SLUG_CHARS, "slug")?;
    if let Some(cycle) = req.billing_cycle.as_deref() {
        check_plan_text(cycle, BILLING_CYCLE_CHARS, "billing_cycle")?;
    }
    if let Some(provider) = req.payment_provider.as_deref() {
        check_plan_text(provider, PAYMENT_PROVIDER_CHARS, "payment_provider")?;
    }
    // Column list == placeholder list == bind list, or this INSERT dies before it runs. It was
    // broken twice over (kanban t_9c30ce49, both measured live: `POST /api/v1/plans` answered
    // 500 "Database error" for every caller):
    //   1. 29 columns with 30 placeholders -> `INSERT has more expressions than target columns`;
    //   2. `max_custom_domains` and `max_team_members` are NOT NULL columns with their own DEFAULT,
    //      and binding `Option<i32> = None` sent an explicit NULL -> `null value in column
    //      "max_custom_domains" violates not-null constraint`.
    // Left out here so the COLUMN DEFAULTS own them (0 and 2); the nullable limits below still
    // accept NULL as "no limit recorded".
    sqlx::query(
        r#"INSERT INTO plans (id, name, slug, price, annual_price, side, billing_cycle, max_cards, max_qr_codes, max_action_buttons, max_forms, max_leads, max_tags, max_ocr_scans, has_webhooks, has_api, has_dual_routing, has_mini_funnels, has_card_gating, has_remove_branding, has_white_label, has_multi_tenant, has_analytics, has_import_export, purchase_url, payment_provider, features)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27)"#,
    )
    .bind(plan_id)
    .bind(&req.name)
    .bind(&req.slug)
    .bind(req.price)
    .bind(req.annual_price)
    .bind(canonical_plan_side(req.side.as_deref().unwrap_or("main"))?)
    .bind(req.billing_cycle.as_deref().unwrap_or("month"))
    .bind(req.max_cards)
    .bind(req.max_qr_codes)
    .bind(req.max_action_buttons)
    .bind(req.max_forms)
    .bind(req.max_leads)
    .bind(req.max_tags)
    .bind(req.max_ocr_scans)
    .bind(req.has_webhooks.unwrap_or(false))
    .bind(req.has_api.unwrap_or(false))
    .bind(req.has_dual_routing.unwrap_or(false))
    .bind(req.has_mini_funnels.unwrap_or(false))
    .bind(req.has_card_gating.unwrap_or(false))
    .bind(req.has_remove_branding.unwrap_or(false))
    .bind(req.has_white_label.unwrap_or(false))
    .bind(req.has_multi_tenant.unwrap_or(false))
    .bind(req.has_analytics.unwrap_or(false))
    .bind(req.has_import_export.unwrap_or(false))
    .bind(&req.purchase_url)
    .bind(&req.payment_provider)
        .bind(&req.features)
        .execute(&state.pool)
    .await?;

    if let Some(rate) = req.commission_rate {
        sqlx::query("UPDATE plans SET commission_rate = $1 WHERE id = $2")
            .bind(rate)
            .bind(plan_id)
            .execute(&state.pool)
            .await?;
    }

    // Auto-sync to affiliate products. Non-fatal, but never silent: this used to be `let _ =`,
    // which is how the sync's INSERT failure stayed invisible for every new plan (t_9c30ce49).
    // ONE WRITER (t_6d326447): no values are passed — the helper reads them off the plan row it
    // just wrote, so this call site cannot invent a name, a price or a commission. The product's
    // OWNER is the helper's decision too, not this route's (kanban t_3152f9ba).
    if let Err(e) = sync_plan_to_affiliate_product(&state.pool, plan_id).await {
        tracing::warn!(plan_id = %plan_id, error = %e, "affiliate product sync failed");
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": plan_id, "message": "Plan created"})),
    ))
}

pub async fn get_plan(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Plan>> {
    let plan = sqlx::query_as::<_, Plan>(plan_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Plan not found".into()))?;

    Ok(Json(plan))
}

pub async fn update_plan(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePlanRequest>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    if let Some(f) = &req.features {
        reject_retired_feature_keys(f)?;
    }
    if let Some(name) = req.name.as_deref() {
        check_plan_text(name, PLAN_NAME_CHARS, "name")?;
    }
    if let Some(slug) = req.slug.as_deref() {
        check_plan_text(slug, PLAN_SLUG_CHARS, "slug")?;
    }
    if let Some(cycle) = req.billing_cycle.as_deref() {
        check_plan_text(cycle, BILLING_CYCLE_CHARS, "billing_cycle")?;
    }
    if let Some(provider) = req.payment_provider.as_deref() {
        check_plan_text(provider, PAYMENT_PROVIDER_CHARS, "payment_provider")?;
    }
    let existing = sqlx::query_as::<_, Plan>(plan_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Plan not found".into()))?;

    if let Some(url) = req.purchase_url.clone() {
        require_hosted_payment_url(&url)?;
        // A link that is well-formed but dead is refused here, before it can be offered to a buyer.
        require_hosted_payment_url_resolves(&url).await?;
    }
    // A plan edit that does not mention the link must KEEP the stored one, exactly as
    // `payment_provider` next door does (`req.payment_provider.or(existing.payment_provider)`).
    // An omitted link used to be written as NULL, so any save that left the box out silently
    // DISARMED the plan's hosted payment page while answering "Plan updated" — measured live
    // 2026-10-25 on a throwaway plan: create with a link, PUT {price} -> 200, link read back NULL.
    let sync_purchase_url = req
        .purchase_url
        .clone()
        .or_else(|| existing.purchase_url.clone());
    let sync_name = req.name.clone().unwrap_or_else(|| existing.name.clone());
    let sync_price = req.price.unwrap_or(existing.price);
    let sync_slug = req.slug.clone().unwrap_or_else(|| existing.slug.clone());

    // A plan edit that does not mention the rate must KEEP the plan's rate. It used to fall back to
    // a literal 20.0, so any admin save that left the field out silently rewrote the plan's own
    // commission (a 50% plan became 20%) — the same "a caller invents a default instead of reading
    // the plan" defect as the two literal-10.0 product INSERTs this card removes (t_6d326447).
    let sync_rate = req
        .commission_rate
        .or(existing.commission_rate)
        .unwrap_or(Decimal::from(20));
    // t_plan_fwd (2026-10-13): the console's plan editor sends EVERY numeric/flag field
    // (`max_cards`, `max_forms`, `max_qr_codes`, `max_action_buttons`, `max_team_members`,
    // `max_ocr_scans`, `max_custom_domains`, `annual_price`, …), but this UPDATE wrote only a
    // handful of them, so a save that changed Max Cards (or Max Forms / Max QR Codes / …) reported
    // "Plan updated" and silently kept the OLD value. Measured live on a throwaway plan: create with
    // max_cards=7, PUT {max_cards:99, max_leads:99} -> 200, read back max_cards=7 while max_leads=99.
    // Every field the request accepts is now written, an omitted one keeping the stored value
    // (the same "read the plan, never invent a default" rule the rate comment above records).
    sqlx::query(
        r#"UPDATE plans SET name=$1, slug=$2, price=$3, purchase_url=$4, max_leads=$5, max_tags=$6,
           has_dual_routing=$7, has_multi_tenant=$8, has_white_label=$9, payment_provider=$10, features=$11, commission_rate=$12,
           annual_price=$13, side=$14, billing_cycle=$15,
           max_custom_domains=$16, max_cards=$17, max_qr_codes=$18, max_action_buttons=$19, max_forms=$20,
           max_team_members=$21, max_ocr_scans=$22,
           has_webhooks=$23, has_api=$24, has_mini_funnels=$25, has_card_gating=$26, has_remove_branding=$27,
           has_analytics=$28, has_import_export=$29, updated_at=NOW()
           WHERE id=$30"#,
    )
    .bind(&sync_name)
    .bind(&sync_slug)
    .bind(sync_price)
    .bind(&sync_purchase_url)
    .bind(req.max_leads.or(existing.max_leads))
    .bind(req.max_tags.or(existing.max_tags))
    .bind(req.has_dual_routing.unwrap_or(existing.has_dual_routing))
    .bind(req.has_multi_tenant.unwrap_or(existing.has_multi_tenant))
    .bind(req.has_white_label.unwrap_or(existing.has_white_label))
    .bind(req.payment_provider.or(existing.payment_provider))
    .bind(req.features.or(existing.features))
    .bind(sync_rate)
    .bind(req.annual_price.or(existing.annual_price))
    .bind(match req.side.as_deref() {
        Some(s) => canonical_plan_side(s)?.to_string(),
        None => existing.side.clone(),
    })
    .bind(req.billing_cycle.clone().unwrap_or_else(|| existing.billing_cycle.clone()))
    .bind(req.max_custom_domains.or(existing.max_custom_domains))
    .bind(req.max_cards.or(existing.max_cards))
    .bind(req.max_qr_codes.or(existing.max_qr_codes))
    .bind(req.max_action_buttons.or(existing.max_action_buttons))
    .bind(req.max_forms.or(existing.max_forms))
    .bind(req.max_team_members.or(existing.max_team_members))
    .bind(req.max_ocr_scans.or(existing.max_ocr_scans))
    .bind(req.has_webhooks.unwrap_or(existing.has_webhooks))
    .bind(req.has_api.unwrap_or(existing.has_api))
    .bind(req.has_mini_funnels.unwrap_or(existing.has_mini_funnels))
    .bind(req.has_card_gating.unwrap_or(existing.has_card_gating))
    .bind(req.has_remove_branding.unwrap_or(existing.has_remove_branding))
    .bind(req.has_analytics.unwrap_or(existing.has_analytics))
    .bind(req.has_import_export.unwrap_or(existing.has_import_export))
    .bind(id)
    .execute(&state.pool)
    .await?;

    // Auto-sync to affiliate products. NOTE: this rewrites the product's name/description/price/
    // commission only — never `is_active`, so editing a plan cannot resurrect a product an admin
    // retired (kanban t_9c30ce49). Non-fatal, but logged: it used to be discarded silently.
    // ONE WRITER (t_6d326447): no values are passed — the helper reads the plan row this UPDATE
    // just wrote, so the product can only ever follow the plan this route persisted. The product's
    // OWNER is the helper's decision too, not this route's (kanban t_3152f9ba).
    if let Err(e) = sync_plan_to_affiliate_product(&state.pool, id).await {
        tracing::warn!(plan_id = %id, error = %e, "affiliate product sync failed");
    }

    Ok(Json(json!({"message": "Plan updated"})))
}

pub async fn delete_plan_admin(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }

    // The plan has to exist BEFORE anything is retired: `affiliate_products.plan_id` is
    // ON DELETE SET NULL, so the join key is gone the instant the plan row goes.
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM plans WHERE id = $1)")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    if !exists {
        return Err(AppError::NotFound("Plan not found".into()));
    }

    // Deactivate the affiliate product FIRST (don't delete it — preserve historical conversion
    // data). Measured with the old delete-then-deactivate order: plan_id was already NULL by the
    // time the UPDATE ran, it matched 0 rows, and deleting a plan left its product `is_active =
    // true` (kanban t_9c30ce49). The error is propagated, not discarded: a retirement that did not
    // happen must not answer 200.
    // Pre-flight: a workspace that is ON this plan pins it (see the deletion arm below), and the
    // affiliate product is retired BEFORE the delete — so a plan that is in use has to be refused
    // HERE, or a refused delete leaves its product switched off while the plan itself lives on.
    // Same rule, same sentence as the database's own refusal; this arm simply runs before anything
    // is mutated.
    let holders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tenant_plan_subscriptions WHERE plan_id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    if holders > 0 {
        let name: String = sqlx::query_scalar("SELECT name FROM plans WHERE id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or_else(|_| "This plan".to_string());
        return Err(AppError::Validation(format!(
            "{name} is still the plan on {holders} workspace{}. Move them to another plan first, or switch the plan off instead of deleting it — nothing was changed.",
            if holders == 1 { "" } else { "s" }
        )));
    }

    deactivate_affiliate_product_for_plan(&state.pool, id).await?;

    let result = sqlx::query("DELETE FROM plans WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await;
    // A plan that a workspace is ON cannot be deleted: `tenant_plan_subscriptions.plan_id` is
    // ON DELETE NO ACTION, so Postgres refused the delete and this route answered 500 "update or
    // delete on table plans violates foreign key constraint
    // tenant_plan_subscriptions_plan_id_fkey" (measured live 2026-11-15 11:20 UTC, every attempt).
    // The operator saw "Internal Server Error" and had no idea which workspaces were in the way. The
    // refusal is a real product rule, so it gets a sentence and the count that explains it; the plan
    // is left untouched (nothing to undo — the delete did not happen).
    let result = match result {
        Ok(r) => r,
        Err(sqlx::Error::Database(ref db)) if db.code().as_deref() == Some("23503") => {
            let holders: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM tenant_plan_subscriptions WHERE plan_id = $1",
            )
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);
            let name: String = sqlx::query_scalar("SELECT name FROM plans WHERE id = $1")
                .bind(id)
                .fetch_one(&state.pool)
                .await
                .unwrap_or_else(|_| "this plan".to_string());
            return Err(AppError::Validation(format!(
                "{name} is still the plan on {holders} workspace{}. Move them to another plan first, or switch the plan off instead of deleting it — nothing was changed.",
                if holders == 1 { "" } else { "s" }
            )));
        }
        Err(e) => return Err(e.into()),
    };

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Plan not found".into()));
    }

    Ok(Json(json!({"message": "Plan deleted"})))
}

// ── Admin endpoints (follow funnelswift pattern - no auth extractor) ──

pub async fn admin_list_all_plans(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    // `tenant_count` is the number of workspaces whose subscription row pins this plan. It rides
    // this list because DELETE /api/v1/admin/plans/:id refuses to remove a plan that is in use
    // (`tenant_plan_subscriptions.plan_id` is ON DELETE NO ACTION) — and until now the console had
    // no way to know that BEFORE the operator clicked: every plan row looked deletable, and the
    // only feedback was the refusal afterwards. Measured live 2026-11-15 11:22 UTC: the delete
    // answered a bare 500 "violates foreign key constraint" for every in-use plan. The refusal was
    // made readable the same morning; this column is what lets the screen say it first.
    let plans = sqlx::query("SELECT id, name, slug, price::float8 AS price, annual_price::float8 AS annual_price, billing_cycle, max_leads, max_tags, max_cards, max_team_members, has_dual_routing, has_multi_tenant, has_white_label, has_webhooks, has_analytics, has_import_export, payment_provider, purchase_url, features, allowed_template_ids, created_at, updated_at, is_active, (SELECT COUNT(*) FROM tenant_plan_subscriptions s WHERE s.plan_id = plans.id) AS tenant_count FROM plans ORDER BY price")
        .fetch_all(&state.pool)
        .await?;

    let result: Vec<serde_json::Value> = plans.iter().map(|row| {
        json!({
            "id": row.try_get::<Uuid, _>("id").map(|u| u.to_string()).unwrap_or_default(),
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "slug": row.try_get::<String, _>("slug").unwrap_or_default(),
            "price": row.try_get::<f64, _>("price").unwrap_or(0.0),
            "max_leads": row.try_get::<Option<i32>, _>("max_leads").unwrap_or(None),
            "max_tags": row.try_get::<Option<i32>, _>("max_tags").unwrap_or(None),
            "max_cards": row.try_get::<Option<i32>, _>("max_cards").unwrap_or(None),
            // How many workspaces sit on this plan — 0 means the delete button is safe to press.
            "tenant_count": row.try_get::<i64, _>("tenant_count").unwrap_or(0),
            // THE CONSOLE'S PLAN TABLE RENDERS THESE, SO THE LIST MUST CARRY THEM (2026-11-13).
            // `www-admin/funnelswift` prints a plan's billing term, yearly price, team limit and
            // feature badges straight off this row, and its sellability badge is
            // `p.purchase_url ? "hosted payment link" : "no payment link — cannot be bought yet"`.
            // This projection omitted every one of them, so the table told the operator that
            // EVERY paid plan had no way to be paid (the exact warning that matters most) even
            // when a link was set, and showed no yearly price and no team limit at all.
            "max_team_members": row.try_get::<Option<i32>, _>("max_team_members").unwrap_or(None),
            "annual_price": row.try_get::<Option<f64>, _>("annual_price").unwrap_or(None),
            "billing_cycle": row.try_get::<Option<String>, _>("billing_cycle").unwrap_or(None),
            "purchase_url": row.try_get::<Option<String>, _>("purchase_url").unwrap_or(None),
            "has_webhooks": row.try_get::<bool, _>("has_webhooks").unwrap_or(false),
            "has_analytics": row.try_get::<bool, _>("has_analytics").unwrap_or(false),
            "has_import_export": row.try_get::<bool, _>("has_import_export").unwrap_or(false),
            "payment_provider": row.try_get::<Option<String>, _>("payment_provider").unwrap_or(None),
            "has_dual_routing": row.try_get::<bool, _>("has_dual_routing").unwrap_or(false),
            "has_multi_tenant": row.try_get::<bool, _>("has_multi_tenant").unwrap_or(false),
            "has_white_label": row.try_get::<bool, _>("has_white_label").unwrap_or(false),
            "features": row.try_get::<Option<serde_json::Value>, _>("features").unwrap_or(None),
            "allowed_template_ids": row.try_get::<Option<Vec<String>>, _>("allowed_template_ids").unwrap_or(None),
            // HIDDEN FROM SALE (migration 134): the console prints this badge and offers the switch
            // that writes it, so the list has to carry it. `unwrap_or(true)` matches the column
            // default — a row that somehow cannot be read as a bool is on sale, never silently hidden.
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
        })
    }).collect();

    Ok(Json(json!({"plans": result, "total": result.len()})))
}

/// What ONE stored payment page answered, in the vocabulary the operator sees.
///
/// A plan's `purchase_url` is proven once, when it is pasted
/// ([`require_hosted_payment_url_resolves`] refuses a page that answers 404/410 at save time).
/// Nothing ever opened it again afterwards, so a page retired by the provider left the plan reading
/// sellable while a buyer pressed Upgrade onto nothing. This asks the question again. `needs_browser`
/// is deliberately its own verdict: a provider that answers 403 to a script has NOT said the page is
/// dead, and calling that dead would train the operator to ignore the check.
async fn probe_payment_page(client: &reqwest::Client, url: &str) -> (&'static str, Option<u16>) {
    if !url.trim().to_ascii_lowercase().starts_with("https://") {
        return ("not_https", None);
    }
    match client.get(url).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if status == 404 || status == 410 {
                ("dead", Some(status))
            } else if (200..400).contains(&status) {
                ("ok", Some(status))
            } else {
                ("needs_browser", Some(status))
            }
        }
        Err(e) => {
            tracing::info!("payment-page check: {url} did not answer: {e}");
            ("unreachable", None)
        }
    }
}

/// `POST /api/v1/admin/plans/payment-pages/check` — re-open every plan's stored payment page NOW.
///
/// Read-only: it opens each stored URL once and writes nothing (no row, no column, no log table).
/// Every plan carrying a link is probed, active or not, because a plan an operator is about to
/// re-enable is exactly the one whose stale link nobody has looked at. Platform-admin only — the
/// plan catalogue on this app is fleet-wide, not per tenant.
pub async fn check_plan_payment_pages(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }

    let rows = sqlx::query(
        "SELECT id, name, slug, price, purchase_url FROM plans \
         WHERE purchase_url IS NOT NULL AND btrim(purchase_url) <> '' ORDER BY price, name",
    )
    .fetch_all(&state.pool)
    .await?;

    // A BROWSER-shaped user agent on purpose: several payment providers answer 403 to a bot UA, and
    // the operator would then see "could not check" on a page that opens fine in their browser.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::limited(6))
        .user_agent(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/131.0.0.0 Safari/537.36",
        )
        .build()
        .map_err(|e| {
            tracing::error!("payment-page check: could not build the HTTP client: {e:?}");
            AppError::Internal("Could not run the payment-page check just now".into())
        })?;

    let mut out: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
    let mut ok = 0usize;
    let mut dead = 0usize;
    for row in &rows {
        let url: String = row
            .try_get::<Option<String>, _>("purchase_url")
            .unwrap_or(None)
            .unwrap_or_default();
        let url = url.trim().to_string();
        if url.is_empty() {
            continue;
        }
        let (verdict, http) = probe_payment_page(&client, &url).await;
        if verdict == "ok" {
            ok += 1;
        }
        if verdict == "dead" {
            dead += 1;
        }
        out.push(json!({
            "id": row.try_get::<Uuid, _>("id").map(|u| u.to_string()).unwrap_or_default(),
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "slug": row.try_get::<String, _>("slug").unwrap_or_default(),
            "url": url,
            "status": verdict,
            "http": http,
        }));
    }

    let note = if out.is_empty() {
        "No plan carries a payment page yet, so there is nothing to open. Paste the address your payment \
         provider gives you for a plan (Edit plan → Payment link) and this check proves it before a buyer \
         ever sees it."
    } else if dead > 0 {
        "At least one stored payment page no longer opens. A buyer pressing Upgrade on that plan would \
         land on a dead page — replace the link, or take that plan off sale."
    } else {
        "Every stored payment page opened. A card can still be refused later, but nothing is silently \
         dead right now."
    };

    Ok(Json(json!({
        "checked": out.len(),
        "ok": ok,
        "dead": dead,
        "plans": out,
        "note": note,
    })))
}

pub async fn admin_create_plan_json(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let plan_id = Uuid::new_v4();
    let name = req
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let slug = req
        .get("slug")
        .and_then(|v| v.as_str())
        .unwrap_or(&name.to_lowercase().replace(" ", "-"))
        .to_string();
    // EXACT ENTRY (kanban t_72e1fae7): a string (the console's box text) or a literal number,
    // parsed by Decimal::from_str — never through as_f64.
    let price = crate::exact_decimal::from_value("price", req.get("price"))
        .map_err(AppError::BadRequest)?
        .unwrap_or(Decimal::ZERO);
    let max_leads = req
        .get("max_leads")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);
    let max_tags = req
        .get("max_tags")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);
    let has_dual_routing = req
        .get("has_dual_routing")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let has_multi_tenant = req
        .get("has_multi_tenant")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let has_white_label = req
        .get("has_white_label")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let purchase_url = req
        .get("purchase_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let payment_provider = req
        .get("payment_provider")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let features = req.get("features").cloned();
    if let Some(f) = &features {
        reject_retired_feature_keys(f)?;
    }
    if name.is_empty() {
        return Err(AppError::BadRequest("Plan name is required".into()));
    }

    sqlx::query(
        r#"INSERT INTO plans (id, name, slug, price, purchase_url, max_leads, max_tags, has_dual_routing, has_multi_tenant, has_white_label, payment_provider, features)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
    )
    .bind(plan_id)
    .bind(&name)
    .bind(&slug)
    .bind(price)
    .bind(&purchase_url)
    .bind(max_leads)
    .bind(max_tags)
    .bind(has_dual_routing)
    .bind(has_multi_tenant)
    .bind(has_white_label)
    .bind(&payment_provider)
    .bind(&features)
    .execute(&state.pool)
    .await?;

    if let Some(rate) =
        crate::exact_decimal::from_value("commission_rate", req.get("commission_rate"))
            .map_err(AppError::BadRequest)?
    {
        sqlx::query("UPDATE plans SET commission_rate = $1 WHERE id = $2")
            .bind(rate)
            .bind(plan_id)
            .execute(&state.pool)
            .await?;
    }

    // Auto-sync to affiliate products (commercial fields only — never `is_active`, t_9c30ce49).
    // ONE WRITER (t_6d326447): the values come from the plan row, never from this payload. Its
    // OWNER is the helper's decision too, not this route's (kanban t_3152f9ba).
    if let Err(e) = sync_plan_to_affiliate_product(&state.pool, plan_id).await {
        tracing::warn!(plan_id = %plan_id, error = %e, "affiliate product sync failed");
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": plan_id, "message": "Plan created"})),
    ))
}

pub async fn admin_update_plan_features(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let features = req
        .get("features")
        .ok_or_else(|| AppError::BadRequest("features object is required".to_string()))?;
    reject_retired_feature_keys(features)?;
    let features_str = features.to_string();

    sqlx::query(
        "UPDATE plans SET features = features::jsonb || $1::jsonb, updated_at = NOW() WHERE id = $2",
    )
    .bind(&features_str)
    .bind(id)
    .execute(&state.pool)
    .await?;

    // Also update allowed_template_ids if provided
    if let Some(templates) = req.get("allowed_template_ids") {
        if let Some(arr) = templates.as_array() {
            let ids: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            sqlx::query("UPDATE plans SET allowed_template_ids = $1 WHERE id = $2")
                .bind(&ids)
                .bind(id)
                .execute(&state.pool)
                .await?;
        } else if templates.is_null() {
            sqlx::query("UPDATE plans SET allowed_template_ids = NULL WHERE id = $1")
                .bind(id)
                .execute(&state.pool)
                .await?;
        }
    }

    Ok(Json(json!({"message": "Features updated"})))
}

/// Activate `plan_id` for `tenant_id` and return `(subscription_id, plan_slug)`.
///
/// This is the **only** writer of a tenant's plan. `tenants.plan_id` has never existed in this
/// database (`ERROR 42703`), and the plan really is the active `tenant_plan_subscriptions` row:
/// that is what `list_tenants` reads (LATERAL … WHERE status = 'active') and what this module's
/// own `admin_assign_plan` writes. Returns the slug so callers can log/report which plan was
/// activated (the paid-plan side effects key on the plan ID and its `price`, not on the slug —
/// kanban t_3641f326).
pub(crate) async fn set_active_plan(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    plan_id: Uuid,
    billing_cycle: Option<&str>,
) -> AppResult<(Uuid, String)> {
    // THE TERM THIS SUBSCRIPTION IS CHARGED ON (migration 125, 2026-11-10). Until this parameter the
    // plan moved and the term did not: a customer who filed a YEARLY ask was activated on the
    // catalogue default ('month' on every plan), so the operator invoiced a term nobody chose. The
    // caller that knows the customer's choice (the plan-request `done` arm) passes it; every other
    // caller passes None, which keeps the meaning it always had. Vocabulary is the one this column
    // shares with `plans.billing_cycle` — 'month' | 'year' — never 'monthly'/'yearly'.
    let term: &str = match billing_cycle.map(str::trim).map(str::to_ascii_lowercase) {
        None => "month",
        Some(ref raw) => match raw.as_str() {
            "year" | "yearly" | "annual" | "annually" | "yr" => "year",
            "month" | "monthly" | "mo" | "" => "month",
            other => {
                return Err(AppError::BadRequest(format!(
                    "billing_cycle must be \"month\" or \"year\" — got \"{other}\""
                )))
            }
        },
    };
    // Get the new plan slug before activating
    let new_plan_slug: String = sqlx::query_scalar("SELECT slug FROM plans WHERE id = $1")
        .bind(plan_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Plan not found".into()))?;

    // WHAT THE TENANT IS LEAVING — read before the swap, so the affiliate's timeline can say
    // "went from X to Y" and the commission can be settled in the right direction. This is the step
    // whose absence meant an in-app upgrade credited nobody and recorded no date.
    let previous = crate::plan_movement::current_plan(pool, tenant_id).await;
    let new_price: f64 =
        sqlx::query_scalar("SELECT COALESCE(price, 0)::float8 FROM plans WHERE id = $1")
            .bind(plan_id)
            .fetch_optional(pool)
            .await?
            .unwrap_or(0.0);

    // Deactivate existing subscription first
    sqlx::query(
        "UPDATE tenant_plan_subscriptions SET status = 'cancelled' WHERE tenant_id = $1 AND status = 'active'"
    )
    .bind(tenant_id)
    .execute(pool)
    .await?;

    let subscription_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status, start_date, billing_cycle)
           VALUES ($1, $2, $3, 'active', NOW(), $4)"#,
    )
    .bind(subscription_id)
    .bind(tenant_id)
    .bind(plan_id)
    .bind(term)
    .execute(pool)
    .await?;

    // A referred customer's movement is DATED and the affiliate is settled here. A failure must not
    // undo the plan change the customer asked for, so this is logged and never propagated: the plan
    // is the customer's, the commission is a consequence of it.
    match crate::plan_movement::record(
        pool,
        crate::plan_movement::Report {
            tenant_id: Some(tenant_id),
            lead_email: None,
            to_plan: &new_plan_slug,
            to_price: new_price,
            from: previous,
            event_key: None,
            force_movement: None,
            affiliate_hint: None,
        },
    )
    .await
    {
        Ok(Some(m)) => tracing::info!(
            tenant = %tenant_id, movement = %m.movement, to = %m.to_plan,
            credited = m.affiliate_id.is_some(), pays = m.pays,
            "affiliate plan movement recorded"
        ),
        Ok(None) => {}
        Err(e) => tracing::error!(
            tenant = %tenant_id, error = %e,
            "affiliate plan movement FAILED to record — a referred customer's upgrade may not be credited"
        ),
    }

    Ok((subscription_id, new_plan_slug))
}

/// What the plan-change notice actually did. The reason vocabulary is the fleet's (the sibling
/// apps' `PlanNotice`): `emailed` | `unchanged` | `no_recipient` | `withheld` | `mail_failed`,
/// with `detail` carrying the plain-English cause when a send was withheld.
pub(crate) struct PlanNotice {
    pub notified: bool,
    pub reason: &'static str,
    pub detail: Option<String>,
}

impl PlanNotice {
    fn plain(notified: bool, reason: &'static str) -> Self {
        Self {
            notified,
            reason,
            detail: None,
        }
    }
}

/// Tell the customer their workspace now sits on a different plan (2026-11-12).
///
/// WHY THIS EXISTS. Self-serve checkout needs a payment provider, and this installation holds no
/// `payment_providers` row (measured live 2026-11-12), so every paid seat is given BY HAND from the
/// operator console. That switch was silent: the tier changed and the customer's only clue was a
/// screen whose allowances had moved. A customer deserves the same confirmation a card payment
/// sends — which plan they are on, that nothing was charged, and where to see what it includes.
///
/// The mail goes through `email::send_template_email_for_tenant_outcome`, the app's one
/// transactional funnel, so it inherits the workspace's own branding and the fleet's
/// reserved-address gate (a probe/harness recipient is recorded `withheld` and never handed to a
/// relay — no extra check needed here). Best effort by design: the plan is already written, so a
/// mail failure is logged and never fails the assignment.
///
/// Answers a [`PlanNotice`] with reason `emailed` | `unchanged` | `no_recipient` | `withheld` |
/// `mail_failed`, so the operator's screen can say what happened instead of guessing.
///
/// READ WHAT THE FUNNEL DID, NOT MERELY WHETHER IT ERRORED (2026-11-22). A withheld notice is `Ok`
/// too: measured live on this binary, assigning a plan to a workspace whose address was on the
/// do-not-mail list answered `notified:true / emailed` while `email_send_log` held `withheld —
/// recipient is on the do-not-mail list … nothing was sent`. The operator was told a customer knew
/// about a plan change that was never queued.
pub(crate) async fn notify_plan_change(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    plan_id: Uuid,
    previous_slug: Option<&str>,
) -> PlanNotice {
    let plan: Option<(String, String)> =
        sqlx::query_as("SELECT slug, name FROM plans WHERE id = $1")
            .bind(plan_id)
            .fetch_optional(pool)
            .await
            .unwrap_or(None);
    let Some((slug, plan_name)) = plan else {
        return PlanNotice::plain(false, "unchanged");
    };
    // A second save of the same plan must not mail the customer again.
    if previous_slug == Some(slug.as_str()) {
        return PlanNotice::plain(false, "unchanged");
    }
    // The workspace's own admin is the person to tell: the tier change is about their allowances.
    // `role = 'admin'` is the PLATFORM OPERATOR, never a customer's recipient (2026-12-04): exclude
    // him so the operator's own workspace can never receive a customer's plan-change notice.
    let who: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT email, COALESCE(NULLIF(first_name, ''), NULLIF(name, '')) FROM users \
          WHERE tenant_id = $1 AND email <> '' AND is_active AND role IS DISTINCT FROM 'admin' \
          ORDER BY (role = 'company_admin') DESC, created_at ASC LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);
    let Some((email, name)) = who else {
        return PlanNotice::plain(false, "no_recipient");
    };
    let to = email.trim();
    if to.is_empty() {
        return PlanNotice::plain(false, "no_recipient");
    }
    let name = name.unwrap_or_default();
    let mut vars: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    vars.insert("name", name.as_str());
    vars.insert("plan_name", plan_name.as_str());
    vars.insert("email", to);
    match crate::email::send_template_email_for_tenant_outcome(
        pool,
        tenant_id,
        tenant_id,
        to,
        "plan_changed",
        &vars,
        None,
    )
    .await
    {
        Ok(crate::email::SendOutcome::Queued) => {
            tracing::info!(
                tenant = %tenant_id, plan = %plan_name,
                "plan change: the customer was told"
            );
            PlanNotice::plain(true, "emailed")
        }
        // The recipient is on the do-not-mail list (or is a reserved probe address): nothing was
        // handed to a relay, so the operator must not be told the customer knows.
        Ok(crate::email::SendOutcome::Withheld { code, reason }) => {
            tracing::info!(
                tenant = %tenant_id, plan = %plan_name, gate = %code, reason = %reason,
                "plan change: the notice was WITHHELD — the customer was NOT told"
            );
            // `reason` is already a sentence the operator can read ("recipient is on the
            // do-not-mail list (…)"), and the console supplies the "NOT emailed —" lead-in, so it
            // is passed through rather than wrapped a second time.
            PlanNotice {
                notified: false,
                reason: "withheld",
                detail: Some(reason),
            }
        }
        Err(e) => {
            tracing::warn!(
                tenant = %tenant_id, plan = %plan_name, error = %e,
                "plan change: the customer could not be told"
            );
            PlanNotice::plain(false, "mail_failed")
        }
    }
}

pub async fn admin_assign_plan(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let tenant_id = req
        .get("tenant_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::BadRequest("Valid tenant_id is required".into()))?;
    let plan_id = req
        .get("plan_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::BadRequest("Valid plan_id is required".into()))?;

    // Get the new plan slug before activating. The term is optional here: the Tenants screen's
    // picker sends none, and the plan-request fulfilment path sends the customer's own answer.
    let cycle = req.get("billing_cycle").and_then(|v| v.as_str());
    // WHAT THE WORKSPACE IS LEAVING — read before the swap, so the customer is only told about a
    // plan that actually moved (2026-11-12).
    let previous_slug = crate::plan_movement::current_plan(&state.pool, tenant_id)
        .await
        .map(|(slug, _)| slug);
    let (subscription_id, new_plan_slug) =
        set_active_plan(&state.pool, tenant_id, plan_id, cycle).await?;

    // Auto-apply the Sold tag to all leads in this tenant when the plan just activated is a PAID
    // one. The paid test is `plans.price > 0` inside the callee (kanban t_3641f326): the old
    // `matches!(slug, "pro" | "enterprise")` was a vocabulary only a from-zero install has, so on
    // live every upgrade skipped it.
    tag_logic::apply_sold_to_tenant_leads(&state.pool, tenant_id, plan_id).await?;

    // TELL THE CUSTOMER THEY WERE MOVED (2026-11-12). With no payment provider on this install the
    // operator's click IS the purchase, and it used to be silent. Best effort: the plan is written.
    let notice =
        notify_plan_change(&state.pool, tenant_id, plan_id, previous_slug.as_deref()).await;

    Ok(Json(json!({
        "message": "Plan assigned to tenant",
        "subscription_id": subscription_id,
        "plan_slug": new_plan_slug,
        "notified": notice.notified,
        "notify_reason": notice.reason,
        "notify_detail": notice.detail,
    })))
}

// ── Feature registry / entitlements (kanban t_35acff73, AF-5 "the top tier gets everything") ──
// The registry itself (`crate::feature_registry`) is the ONE list of gated keys; these three
// admin endpoints are what make its state readable and changeable FROM THE PANEL, so a plan
// change is a click for the owner instead of an engineering ticket.

fn kind_str(k: crate::feature_registry::Kind) -> &'static str {
    match k {
        crate::feature_registry::Kind::Boolean => "boolean",
        crate::feature_registry::Kind::Limit => "limit",
    }
}

/// `plan` may be a slug or a UUID — the panel has both in hand.
async fn resolve_plan_id(state: &AppState, key: &str) -> AppResult<Option<Uuid>> {
    if let Ok(id) = Uuid::parse_str(key) {
        return Ok(sqlx::query_scalar("SELECT id FROM plans WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?);
    }
    Ok(sqlx::query_scalar("SELECT id FROM plans WHERE slug = $1")
        .bind(key)
        .fetch_optional(&state.pool)
        .await?)
}

async fn plan_row_by_id(state: &AppState, id: Uuid) -> AppResult<Option<serde_json::Value>> {
    Ok(sqlx::query_scalar::<_, serde_json::Value>(
        "SELECT to_jsonb(p) FROM plans p WHERE p.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?)
}

/// The value the GATE will see for `(plan, spec)` — read back through the same resolver the panel
/// renders, so the answer to a write is the trade the app will actually enforce.
async fn effective_value(
    state: &AppState,
    plan_id: Uuid,
    s: &crate::feature_registry::Spec,
) -> AppResult<serde_json::Value> {
    let row = plan_row_by_id(state, plan_id)
        .await?
        .unwrap_or(serde_json::Value::Null);
    let fl: Option<Option<i32>> = sqlx::query_scalar(
        "SELECT limit_value FROM feature_limits WHERE plan_id = $1 AND feature_key = $2 ORDER BY created_at LIMIT 1",
    )
    .bind(plan_id)
    .bind(s.key)
    .fetch_optional(&state.pool)
    .await?;
    Ok(crate::feature_registry::resolved_value(
        s,
        &row,
        fl.flatten(),
    ))
}

/// GET /api/v1/admin/plans/registry
///
/// One row per registry key, one column per plan, plus the superset verdict: every key the gates
/// can read, what each plan resolves to, and whether any plan beats the top tier on any key.
pub async fn admin_plan_registry(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }

    let rows = crate::feature_registry::plan_rows(&state).await?;
    let limits = crate::feature_registry::feature_limit_rows(&state).await?;
    let top = crate::feature_registry::top_plan_id(&state).await?;

    // (plan_id, serialised plan row, {key: resolved value})
    let mut plans: Vec<(
        Uuid,
        serde_json::Value,
        serde_json::Map<String, serde_json::Value>,
    )> = Vec::new();
    for row in rows {
        let Some(pid) = row
            .get("id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        let mut values = serde_json::Map::new();
        for s in crate::feature_registry::SPECS {
            let fl = limits
                .iter()
                .find(|(p, k, _)| *p == pid && k == s.key)
                .map(|(_, _, v)| *v);
            values.insert(
                s.key.to_string(),
                crate::feature_registry::resolved_value(s, &row, fl),
            );
        }
        plans.push((pid, row, values));
    }

    let slug_of = |row: &serde_json::Value| {
        row.get("slug")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };

    let plans_json: Vec<serde_json::Value> = plans
        .iter()
        .map(|(pid, row, values)| {
            json!({
                "id": pid.to_string(),
                "slug": slug_of(row),
                "name": row.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                "price": row.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0),
                "is_top": Some(*pid) == top,
                "values": serde_json::Value::Object(values.clone()),
            })
        })
        .collect();

    // The property the directive is really about: no other plan may beat the top tier on any key.
    let mut violations: Vec<serde_json::Value> = Vec::new();
    let mut inert: Vec<serde_json::Value> = Vec::new();
    if let Some(top_pid) = top {
        if let Some((_, _, top_values)) = plans.iter().find(|(p, _, _)| *p == top_pid) {
            for s in crate::feature_registry::SPECS {
                let top_v = top_values
                    .get(s.key)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                if crate::feature_registry::is_inert(s, &top_v) {
                    inert.push(json!({
                        "key": s.key,
                        "label": s.label,
                        "kind": kind_str(s.kind),
                        "note": "not listed on this plan, so the plan sets no limit on it",
                    }));
                }
                let top_rank = crate::feature_registry::generosity(s, &top_v);
                for (_, row, values) in plans.iter().filter(|(p, _, _)| *p != top_pid) {
                    let other = values
                        .get(s.key)
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    let other_rank = crate::feature_registry::generosity(s, &other);
                    let beats = match (top_rank, other_rank) {
                        (None, Some(_)) => true,
                        (Some(t), Some(o)) => o > t,
                        _ => false,
                    };
                    if beats {
                        violations.push(json!({
                            "feature": s.key,
                            "top": top_v,
                            "beats_plan": slug_of(row),
                            "beats_value": other,
                        }));
                    }
                }
            }
        }
    }

    let top_json = plans
        .iter()
        .find(|(p, _, _)| Some(*p) == top)
        .map(|(pid, row, _)| {
            json!({
                "id": pid.to_string(),
                "slug": slug_of(row),
                "name": row.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                "price": row.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0),
            })
        })
        .unwrap_or(serde_json::Value::Null);

    let features_json: Vec<serde_json::Value> = crate::feature_registry::SPECS
        .iter()
        .map(|s| {
            json!({
                "key": s.key,
                "label": s.label,
                "kind": kind_str(s.kind),
                "unit": s.unit,
                "jsonb_key": s.jsonb_key,
                "column": s.column,
                "enforced_by": s.enforced_by,
                "read_by_gate": s.read_by_gate,
            })
        })
        .collect();

    // The RETIRED vocabulary (kanban t_090f3e00 / t_726416be): keys that no gate in this crate reads
    // any more. They are published so the console can say "retired — enforces nothing" rather than
    // showing a blank where the operator once set a number.
    let retired_json: Vec<serde_json::Value> = crate::feature_registry::RETIRED_KEYS
        .iter()
        .map(|(key, reason)| json!({ "key": key, "reason": reason }))
        .collect();

    Ok(Json(json!({
        "top_plan": top_json,
        "top_rule": "The top tier is the plan with the highest price (ties broken by name).",
        "features": features_json,
        "retired_keys": retired_json,
        "retired_keys_rule": "retired = no gate reads the key. The `feature_limits` rows for 086/088/090 are DELETED (nothing could honour them); `has_api` is a retired boolean whose `plans.has_api` COLUMN values are deliberately untouched (plan/billing data, a pricing call). The authored numbers survive in the migration headers and the admin guide.",
        "plans": plans_json,
        "superset_ok": violations.is_empty(),
        "superset_violations": violations,
        "inert_on_top": inert,
        "limit_semantics": "For a limit: -1 means unlimited, 0 turns the feature off, a number sets a cap, and a blank means no limit is set (the plan allows it).",
        "boolean_semantics": "For an on/off feature: ticked means allowed, unticked means not allowed. If the plan leaves it unset it falls back to the older account-wide switch, which is off unless someone turned it on.",
    })))
}

/// PUT /api/v1/admin/plans/entitlement
/// {"plan": "<slug|uuid>", "feature": "<registry key>", "value": <bool|int|null>}
pub async fn admin_set_entitlement(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let plan_key = req
        .get("plan")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::BadRequest("plan (slug or id) is required".into()))?;
    let feature_key = req
        .get("feature")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::BadRequest("feature is required".into()))?;
    let s = crate::feature_registry::spec(feature_key).ok_or_else(|| {
        AppError::BadRequest(format!(
            "unknown feature '{feature_key}' — it is not in the plan feature registry"
        ))
    })?;
    let plan_id = resolve_plan_id(&state, plan_key)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("no plan '{plan_key}'")))?;
    let value = req.get("value").cloned().unwrap_or(serde_json::Value::Null);

    match s.kind {
        crate::feature_registry::Kind::Boolean => {
            let on = value.as_bool().ok_or_else(|| {
                AppError::BadRequest("value must be true or false for a boolean feature".into())
            })?;
            crate::feature_registry::write_boolean(&state, plan_id, s, on).await?;
        }
        crate::feature_registry::Kind::Limit => {
            let v = if value.is_null() {
                None
            } else {
                Some(
                    value
                        .as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .ok_or_else(|| {
                            AppError::BadRequest(
                                "value must be an integer (or null to clear) for a limit feature"
                                    .into(),
                            )
                        })?,
                )
            };
            crate::feature_registry::write_limit(&state, plan_id, s.key, v).await?;
        }
    }

    let effective = effective_value(&state, plan_id, s).await?;
    Ok(Json(json!({
        "message": format!("{} set for this plan", s.label),
        "plan": plan_key,
        "feature": s.key,
        "kind": kind_str(s.kind),
        "effective": effective,
    })))
}

/// POST /api/v1/admin/plans/grant-top-tier — gap-filling, idempotent, safe to press after a key
/// or a plan is added. Existing limit caps are NEVER raised (an owner-set number stays), and
/// booleans not already granted are turned on in both stores.
pub async fn admin_grant_top_tier(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.is_admin {
        return Err(AppError::Forbidden("Admin access required".into()));
    }
    let Some(top) = crate::feature_registry::top_plan_id(&state).await? else {
        return Err(AppError::NotFound("no plans to grant".into()));
    };
    let row = plan_row_by_id(&state, top)
        .await?
        .unwrap_or(serde_json::Value::Null);
    let limits = crate::feature_registry::feature_limit_rows(&state).await?;

    let mut limits_filled: Vec<serde_json::Value> = Vec::new();
    let mut booleans_set: Vec<&str> = Vec::new();

    for s in crate::feature_registry::SPECS {
        match s.kind {
            crate::feature_registry::Kind::Limit => {
                if limits.iter().any(|(p, k, _)| *p == top && k == s.key) {
                    continue; // a cap the owner already set is never raised
                }
                // "One affiliate account per customer" is a uniform business rule (migration 069),
                // so unlimited is NOT its grant — 1 is what every plan carries.
                let v = if s.key == "max_affiliates" { 1 } else { -1 };
                crate::feature_registry::write_limit(&state, top, s.key, Some(v)).await?;
                limits_filled.push(json!({"key": s.key, "limit_value": v}));
            }
            crate::feature_registry::Kind::Boolean => {
                let fl: Option<i32> = None;
                if crate::feature_registry::resolved_value(s, &row, fl).as_bool() != Some(true) {
                    crate::feature_registry::write_boolean(&state, top, s, true).await?;
                    booleans_set.push(s.key);
                }
            }
        }
    }

    let after = plan_row_by_id(&state, top)
        .await?
        .unwrap_or(serde_json::Value::Null);
    Ok(Json(json!({
        "message": format!(
            "Top tier granted every registry feature ({} limit(s) filled, {} boolean(s) turned on)",
            limits_filled.len(),
            booleans_set.len()
        ),
        "plan": {
            "id": top.to_string(),
            "slug": after.get("slug").and_then(|v| v.as_str()).unwrap_or(""),
            "name": after.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        },
        "limits_filled": limits_filled,
        "booleans_set": booleans_set,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `features.card_types` blurb every plan carried, kept as the NEGATIVE case of the
    /// card-type value space (kanban t_cbd500ca: the key is RETIRED, migration 063).
    const RETIRED_PLAN_CARD_TYPES: &[&str] = &["bio-link", "digital-card", "mini-page"];

    /// Not one element of the retired blurb is a canonical card id, which is what "the value space
    /// stays single" means for this key: `bio-link`/`mini-page` are ALIASES that the card writes
    /// normalise (`canonical()` maps them to `bio_link`/`mini_page`), so a gate comparing the stored
    /// blurb verbatim against `CARD_TYPES` would match neither of them, and `digital-card` maps to
    /// nothing at all (this service cannot produce it).
    #[test]
    fn no_element_of_the_retired_blurb_is_a_canonical_card_id() {
        for raw in RETIRED_PLAN_CARD_TYPES {
            assert!(
                !crate::card_types::CARD_TYPES.contains(raw),
                "{raw} is a canonical card id after all - the retirement would then be wrong"
            );
            assert!(
                crate::card_types::canonical(raw) != Some(raw),
                "{raw} normalises to itself - it would be storable as a card type"
            );
        }
        assert_eq!(crate::card_types::canonical("digital-card"), None);
    }

    #[test]
    fn the_retired_key_is_refused_wherever_it_appears() {
        // the shape the four live rows had
        let err = reject_retired_feature_keys(&json!({
            "card_types": ["bio-link", "digital-card", "mini-page"],
            "premium_themes": true
        }))
        .expect_err("a features map carrying card_types must be refused");
        let msg = match err {
            AppError::BadRequest(m) => m,
            other => panic!("expected 400 BadRequest, got {other:?}"),
        };
        // the refusal names the canonical ids from their ONE declaration, not from prose
        for id in crate::card_types::CARD_TYPES {
            assert!(msg.contains(id), "refusal does not name {id}: {msg}");
        }
        assert!(msg.contains("card_types") && msg.contains("has_mini_funnels"));

        // the key counts even when it is null - it must not exist at all
        assert!(reject_retired_feature_keys(&json!({"card_types": null})).is_err());
        assert!(reject_retired_feature_keys(&json!({"card_types": []})).is_err());
    }

    #[test]
    fn every_other_features_map_and_shape_still_sails_through() {
        assert!(reject_retired_feature_keys(&json!({
            "description": "A free professional digital business card for networking",
            "custom_domain": false,
            "video_background": false,
            "premium_themes": true,
            "mini_funnels": true
        }))
        .is_ok());
        // a features value that is not an object has no such key; the guard owns only the key
        assert!(reject_retired_feature_keys(&json!(null)).is_ok());
        assert!(reject_retired_feature_keys(&json!({})).is_ok());
    }
}
