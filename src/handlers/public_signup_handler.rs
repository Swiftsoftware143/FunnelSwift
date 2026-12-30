use crate::error::{AppError, AppResult};
use crate::state::AppState;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::Utc;
use jsonwebtoken::{encode, EncodingKey, Header};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::auth::models::Claims;

/// Old card spellings that still mean a LIVE catalogue tier (cron 2026-10-25).
///
/// The $79 card shipped `?plan=agency-scale` until 2026-10-23 while the catalogue slug is
/// `agency`. Two edge layers were corrected — the `?plan=` rewrite in `sites/funnelswift.conf` and
/// `PLAN_ALIAS` in `www/funnelswift/signup.html` — but the door that WRITES the plan request did
/// not know the mapping, so any caller arriving without passing through those two (a replayed
/// marketing link aimed at the API host, an integration, a page added later) had its paid choice
/// dropped in silence. Measured live 2026-10-25: `plan=agency-scale` → `plan_request: null`,
/// `plan=agency` → request filed.
///
/// Anything unknown is returned unchanged, so an unrecognised slug still resolves to nothing and
/// the caller gets the warning below instead of a wrong tier.
pub(crate) fn legacy_plan_slug(slug: &str) -> &str {
    match slug {
        "agency-scale" => "agency",
        other => other,
    }
}

/// Is this pick a GENERIC name for the free tier rather than a paid ask?
///
/// Measured live 2026-11-18: the pricing page's free tile links to signup with `plan=free`, and
/// `free` is not a row in `plans` (this install's free tiers are `capture-free` / `kinetic-free`),
/// so the pick fell through to the "matches no plan row at all" arm — which filed a plan request
/// titled **Free** and mailed the operator **"A customer asked to buy Free"** for a visitor who was
/// simply signing up for the free tier. The visitor is seated on free either way, so there is
/// nothing to sell and nothing to queue; an unknown PAID-looking tier still files its request.
fn is_generic_free_pick(slug: &str) -> bool {
    matches!(
        slug.trim().to_ascii_lowercase().as_str(),
        "free" | "free-tier" | "free_plan" | "free-plan" | "freeplan" | "trial"
    )
}

/// Turn a catalogue slug into something an operator can read in the queue:
/// `kinetic-pro` -> `Kinetic Pro`, `agency_scale` -> `Agency Scale`.
///
/// Only used for a pick that matched NO plan row, so the queue can still show what the visitor
/// asked for. A slug that DOES resolve always carries the catalogue's own name.
fn humanise_plan_slug(slug: &str) -> String {
    let words: Vec<String> = slug
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        slug.to_string()
    } else {
        words.join(" ")
    }
}

/// File the PAID plan a signup named, and describe it for the caller.
///
/// ONE implementation for BOTH doors (cron 2026-10-29). The public page
/// (`POST /api/v1/auth/signup`) has recorded the chosen tier since 2026-10-21; the register door
/// (`POST /api/v1/auth/register`) read the slug only to pick the product SIDE and then dropped the
/// ask, so a caller saying `plan_slug: "kinetic-pro"` was seated on Kinetic Free and NOBODY — not
/// the operator's Plan Requests queue, not the customer — learned a paid tier had been asked for.
/// Measured live on that door: 201, no `plan_request` in the body, zero `plan_requests` rows, for
/// BOTH spellings (`plan` and `plan_slug`), while the same app's public door filed the request for
/// the identical ask.
///
/// Writes when the slug names a live PAID plan on this workspace's side (`price > 0`, the same
/// predicate `plan_resolver` uses) — and, since 2026-11-15, ALSO when the slug resolves to a paid
/// tier of the other product side or matches no plan row at all (recorded by name, flagged), so a
/// paid ask can never be dropped in silence. A real FREE pick files nothing: there is nothing to
/// sell. Never twice for the same open ask. A harness signup is
/// still recorded — the operator's QUEUE hides harness tenants at read time
/// (`plan_request_handler::admin_list`, `?include_probe=1`), so attribution stays in the data
/// while the list the operator reads stays clean.
pub async fn file_chosen_plan_request(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    requested_by: &str,
    requested_plan: &str,
    side: crate::plan_resolver::ProductSide,
    door: &str,
) -> AppResult<Option<Value>> {
    let normalised = requested_plan.trim().to_lowercase();
    let requested_slug = legacy_plan_slug(&normalised).to_string();
    if requested_slug.is_empty() {
        return Ok(None);
    }
    let side_word = match side {
        crate::plan_resolver::ProductSide::Capture => "main",
        crate::plan_resolver::ProductSide::Kinetic => "kinetic",
    };
    // A GENERIC FREE PICK IS NOT A PAID ASK (measured live 2026-11-18 — see `is_generic_free_pick`).
    // Nothing is filed and nobody is paged: this visitor is about to be seated on the free tier.
    if is_generic_free_pick(&requested_slug) {
        tracing::info!(
            requested_by = %requested_by,
            plan = %requested_slug,
            side = side_word,
            door = door,
            "signup: the caller picked the FREE tier, so no plan request is filed (nothing to sell)"
        );
        return Ok(None);
    }
    let target: Option<(String, String)> = sqlx::query_as(
        "SELECT slug, name FROM plans
          WHERE slug = $1 AND price > 0 AND side IN ($2, 'both')",
    )
    .bind(&requested_slug)
    .bind(side_word)
    .fetch_optional(pool)
    .await?;
    // THE ASK IS NEVER DROPPED (2026-11-15). A slug this install does not sell — an old pricing
    // link, a renamed tier, a typo'd campaign URL — used to end here with a log line that neither
    // the buyer nor the operator ever sees: measured live, `{"plan":"not-a-plan"}` answered 201
    // with `plan_request: null` and zero rows, so a visitor who said "I want to buy X" was seated
    // on free and nobody learned they had asked. The queue is the operator's ONLY record of a paid
    // intent, so an unrecognised slug is now recorded BY NAME and flagged, the same way the known
    // paid tier is; a real FREE tier still files nothing, because there is nothing to sell.
    let (slug, plan_name, note) = match target {
        Some((s, n)) => (
            s,
            n,
            "Chosen on the pricing page at signup. Checkout has no payment provider yet, so the \
             workspace starts on the free tier of the same product.",
        ),
        None => {
            let known: Option<(String, String, f64, String)> =
                sqlx::query_as("SELECT slug, name, price::float8, side FROM plans WHERE slug = $1")
                    .bind(&requested_slug)
                    .fetch_optional(pool)
                    .await?;
            match known {
                // A live PAID tier on the OTHER product side is still a paid ask: record it.
                Some((s, n, price, _)) if price > 0.0 => (
                    s,
                    n,
                    "Chosen on a pricing page for the other product. Recorded so the ask is not \
                     lost; the workspace was seated on the free tier of the page it signed up on.",
                ),
                // A real FREE tier names nothing to sell, so nothing is asked.
                Some(_) => return Ok(None),
                // No such tier at all: keep the WORD the visitor sent, so we can follow it up.
                None => {
                    let cleaned: String = requested_slug
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' '))
                        .take(60)
                        .collect();
                    let cleaned = cleaned.trim().to_string();
                    if cleaned.is_empty() {
                        return Ok(None);
                    }
                    tracing::warn!(
                        requested_by = %requested_by,
                        plan = %cleaned,
                        side = side_word,
                        door = door,
                        "signup: the tier this caller chose is not in the catalogue, so it is \
                         recorded by name instead of being dropped"
                    );
                    let human = humanise_plan_slug(&cleaned);
                    (
                        cleaned,
                        human,
                        "The plan this visitor chose at signup is not in this install's \
                         catalogue (a stale pricing link, a renamed tier, or a typo), so it could \
                         not be priced. Recorded by name so the ask still reaches us; the \
                         workspace was seated on the free tier.",
                    )
                }
            }
        }
    };
    let row = sqlx::query(
        "INSERT INTO plan_requests (tenant_id, user_id, requested_by, plan_slug, plan_name, note)
         SELECT $1, $2, $3, $4, $5, $6
          WHERE NOT EXISTS (
                SELECT 1 FROM plan_requests
                 WHERE tenant_id = $1 AND plan_slug = $4 AND status IN ('open','contacted'))
         RETURNING id, status, created_at::text AS created_at",
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(requested_by)
    .bind(&slug)
    .bind(&plan_name)
    .bind(note)
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };
    tracing::info!(
        requested_by = %requested_by,
        plan = %slug,
        door = door,
        "signup: the paid plan this caller chose is recorded as a plan request"
    );
    // ACKNOWLEDGE THE BUYER (2026-11-14). The in-app "Request this plan" door
    // (`plan_request_handler`) has always answered the customer with a receipt, but THIS shared
    // writer — the one both signup doors call, and the way most paid asks arrive — sent only the
    // operator alert. Measured live: a signup asking for `suite` filed the row, told the operator,
    // and left the buyer with nothing but the welcome mail, so the person who had just said "I want
    // to pay for Suite" had no confirmation their ask landed. One shared writer is exactly where a
    // side-effect belongs: wiring it here fixes every door that files a request.
    let filer_name: Option<String> = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    let greeting = filer_name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "there".to_string());
    // HOW TO PAY (2026-11-16): the signup door is the COMMON way a paid ask arrives, so the receipt
    // this door sends must carry the operator's own payment details too. Read through the pool the
    // caller already holds; empty means the feature is off and the mail is unchanged.
    let how_to_pay = crate::platform_settings::load(pool)
        .await
        .payment_instructions
        .unwrap_or_default();
    let request_id: Uuid = r.get("id");
    let receipt_sent = match crate::email::send_plan_request_received_email(
        pool,
        tenant_id,
        request_id,
        requested_by,
        &greeting,
        &plan_name,
        "",
        &how_to_pay,
    )
    .await
    {
        // `Ok(false)` = suppressed/withheld (reserved address): on record, nothing mailed.
        Ok(sent) => sent,
        Err(e) => {
            tracing::warn!(
                requested_by = %requested_by, plan = %slug, door = door,
                "signup: the plan-request receipt was not sent: {e}"
            );
            false
        }
    };
    // TELL THE OPERATOR (2026-11-09): the signup door is the COMMON way a paid ask arrives (a
    // visitor picks a plan on the pricing card and signs up), so an alert only on the in-app
    // "Request this plan" button would miss most of them. Best effort — the row is on record.
    if let Err(e) = crate::email::send_plan_request_operator_alert(
        pool,
        tenant_id,
        request_id,
        &plan_name,
        requested_by,
        "Chosen on the pricing page at signup.",
    )
    .await
    {
        tracing::warn!(
            requested_by = %requested_by, plan = %slug, door = door,
            "signup: the plan-request operator alert was not sent: {e}"
        );
    }
    Ok(Some(json!({
        "id": r.get::<Uuid, _>("id"),
        "plan_slug": slug,
        "plan_name": plan_name,
        "status": r.get::<String, _>("status"),
        "created_at": r.get::<String, _>("created_at"),
        // Whether the buyer was actually told their ask landed. The row is the record either way;
        // this flag is what lets the caller (and an operator reading the log) tell a delivered
        // acknowledgement from one the mail layer refused.
        "receipt_sent": receipt_sent,
    })))
}

/// Does this `?ref=` code exist? (kanban t_8101edb5, arm (b)).
///
/// The chosen namespace is `tenants.affiliate_code` — the code `kinetic_handler` renders into the
/// card badge `?ref=` URL and the code `affiliate_referral_handler` publishes as the share link.
/// The two legacy namespaces (`affiliates.id`, `affiliate_links.tracking_code`) are resolved too,
/// exactly as the reader does, so this verdict can never disagree with the reader's `resolved`.
/// Always returns one row (bare SELECT), NULLs when nothing matches.
const RESOLVE_SQL: &str = "\
SELECT (SELECT t.id   FROM tenants t WHERE t.affiliate_code = $1 ORDER BY t.created_at LIMIT 1) AS tenant_id,
       (SELECT t.name FROM tenants t WHERE t.affiliate_code = $1 ORDER BY t.created_at LIMIT 1) AS tenant_name,
       (SELECT af.name FROM affiliates af
         WHERE af.id = COALESCE((SELECT al.affiliate_id FROM affiliate_links al
                                  WHERE al.tracking_code = $1 LIMIT 1), $1)
         LIMIT 1) AS affiliate_name";

/// POST /api/v1/auth/signup — the PUBLIC signup, shared by BOTH products: the MAIN FunnelSwift page
/// (`funnelswift.net/signup.html`, `source: 'homepage' | 'affiliate_referral'`) and the Kinetic
/// Cards landing page (`funnelswift.net/kinetic`, `source: 'kinetic-landing'`). Creates tenant +
/// user and seats the FREE tier of the side the request names (capture for the main product,
/// kinetic for the landing page). A `plan` slug in the body is never trusted as the plan.
/// A first password the user is expected to replace. 16 characters of UUID-derived entropy from the
/// OS RNG — long enough that the emailed value is not the weak link, short enough to retype on a
/// phone. Never logged.
pub(crate) fn generate_initial_password() -> String {
    let mut out = String::with_capacity(16);
    while out.len() < 16 {
        out.push_str(&Uuid::new_v4().simple().to_string());
    }
    out.truncate(16);
    out
}

/// A field that is PRESENT but not a JSON string is REFUSED, never silently ignored.
///
/// This handler reads a `serde_json::Value`, so `payload["x"].as_str()` answers `None` for a
/// number, an array or an object exactly as it does for an ABSENT key — and every arm downstream
/// treats `None` as "the caller did not send it". Measured live 2026-10-31: `POST
/// /api/v1/auth/signup {"name":"Fz","email":"probe@example.invalid","password":12345678}` answered
/// **201 "Account created successfully"** and created the account with a MINTED password, so the
/// caller's password was discarded without a word; the same body against this app's own typed
/// `/api/v1/auth/register` door (and against all four siblings' register doors) is a 422
/// `password: that value is not valid for this form.` A field that silently does nothing is worse
/// than no field, so presence with the wrong type is the same 422 here, and nothing is written.
fn optional_str<'a>(payload: &'a Value, key: &str) -> AppResult<Option<&'a str>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(AppError::UnprocessableEntity(format!(
            "{key}: that value is not valid for this form."
        ))),
    }
}

pub async fn public_signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let Json(payload) = body.map_err(crate::error::json_rejection)?;
    let email = payload["email"].as_str().unwrap_or("").trim().to_string();
    let password = optional_str(&payload, "password")?
        .unwrap_or("")
        .to_string();
    let name = payload["name"].as_str().unwrap_or("").trim().to_string();
    // A plan slug in the body is never the plan itself — a public signup only ever starts on the
    // free tier, and WHICH free tier is resolved from `plans.price`/`plans.side` at the assignment
    // site below, never from a slug literal (kanban t_3641f326). The slug is still READ, for the two
    // things it legitimately decides: the product SIDE and the paid-plan REQUEST. It arrives under
    // two names — `plan` from the marketing pages and the embedded kinetic landing page, `plan_slug`
    // from anything written against the fleet's own API shape (this app's `POST /auth/register`
    // accepts both through a serde alias, and all four sibling apps' register doors take
    // `plan_slug`). Measured live 2026-10-29: `{"plan_slug":"kinetic-pro"}` was dropped on the
    // floor — the account was seated on CAPTURE free, the other product (max_forms 0), and no plan
    // request was filed, while the same body spelled `plan` filed the request. A field that only
    // one of the two callers can fill is a field that silently does nothing, so BOTH are read.
    let requested_plan = optional_str(&payload, "plan")?
        .or(optional_str(&payload, "plan_slug")?)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let source = payload["source"].as_str().unwrap_or("").to_string();
    // (b) VALIDATE THE WRITE — decided arm: STILL-RECORD-AND-FLAG (kanban t_8101edb5).
    //
    // A `?ref=` that resolves to nothing must NOT refuse the signup: the code is copied by hand,
    // shared in DMs and printed on cards, so a typo or a dead link is an ordinary event, and
    // refusing the signup to punish a bad link throws away the customer instead of the code.
    // Sanitising is enforced (trim, empty -> none, cap 100 = the width of `tenants.affiliate_code`);
    // the row is then recorded exactly as it always was, and the verdict is FLAGGED in three places
    // that outlive this request: the `referral.resolved` field below, the log line, and the
    // recomputed `resolved:false` on `GET /api/v1/affiliate-referrals`.
    let affiliate_code = optional_str(&payload, "affiliate_code")?
        .map(|s| s.trim().chars().take(100).collect::<String>())
        .filter(|s| !s.is_empty());

    // ── David's signup model (2026-09-29) ────────────────────────────────────────────────────────
    // The marketing form collects NAME + EMAIL only. The system generates the first password and
    // emails it; the user sets their own in their profile once they are in. A caller that still
    // supplies a password (existing API clients) is honoured and validated exactly as before, so
    // this widens the contract rather than replacing it.
    // ── THE DOOR CAN BE CLOSED (platform setting, 2026-11-04) ──────────────────────────────────
    // The admin console's System Settings screen promised a "Registration open" control for as long
    // as it has existed, and never had a backend behind it. It has one now:
    // `funnelswift_platform_settings.registration_open` in `system_settings`. Closed refuses BOTH
    // signup doors before any row, hash or mail is made — existing accounts are untouched, so
    // closing the door never locks a customer out. The refusal is buyer-first prose, not
    // operator-speak: this is the sentence a would-be customer reads.
    let platform = crate::platform_settings::load(&state.pool).await;
    if !platform.registration_open {
        tracing::warn!(
            email_domain = email.rsplit('@').next().unwrap_or(""),
            "signup REFUSED: registration is closed by the platform setting"
        );
        return Err(AppError::Forbidden(
            "We are not taking new signups at the moment. Your existing account still works — \
             please try again later, or contact us if you need a workspace today."
                .into(),
        ));
    }
    if email.is_empty() || name.is_empty() {
        return Err(AppError::BadRequest("Name and email are required".into()));
    }
    // Whether this door MINTED the password, as opposed to honouring one the caller supplied. Only
    // a minted credential can be one nobody has read, so only that arm arms the recovery door below.
    let password_was_minted = password.is_empty();
    let password = if password.is_empty() {
        generate_initial_password()
    } else {
        if password.len() < 8 {
            return Err(AppError::BadRequest(
                "Password must be at least 8 characters".into(),
            ));
        }
        password
    };
    // ── VALIDATE THE WRITE (kanban t_38017305) ─────────────────────────────────────────────────
    // The address is trim+lowercased and required to be syntactically an address BEFORE the
    // duplicate SELECT below and before anything is stored or emailed. This used to be
    // `!email.contains('@')`, so `bad@`, `@` or `a b@x` became a real login whose credentials mail
    // could never be delivered. `email` is rebound here, so every later use — the dup check, the
    // INSERT, `referral_tracking`, the JWT claims, the credentials mail and the response — carries
    // the normalised value. A non-address is a 422 `{"error":"email: …"}` and nothing is written.
    let email =
        crate::security::email_addr::normalize(&email).map_err(AppError::UnprocessableEntity)?;
    // ── VALIDATE THE WRITE ─────────────────────────────────────────────────────────────────────
    // `tenants.name` is derived as `"<name>'s Account"` and `tenants.slug` as `"<name>-<8 hex>"`,
    // and both columns are `varchar(255)` — so a 254-character name made the FIRST statement of the
    // signup transaction the one the database refused. Measured live 2026-10-16: 200 characters
    // created the account, 254 answered `500 {"error":"Database error"}` with no account and no hint
    // that the name was the cause (the form carries no `maxlength`, so a pasted paragraph is an
    // ordinary way to hit it). `name` is rebound here, so every later use — the workspace row, its
    // slug, `users.name`, the credentials mail and the response — carries the validated value. Too
    // long is a 422 and nothing is written.
    let name =
        crate::security::display_name::normalize(&name).map_err(AppError::UnprocessableEntity)?;
    // ── OPTIONAL WORKSPACE NAME (2026-10-18) ────────────────────────────────────────────────────
    // A client that also collects a business name (the mobile app's signup) may send `tenant_name`;
    // this door is the fleet's name+email-only door, so it must honour that field or the business
    // name a customer typed is silently thrown away. Absent or blank keeps the historical
    // derivation, so the web form's behaviour is byte-identical. Validated the same way `name` is,
    // because it lands in the same two `varchar(255)` columns.
    let workspace_name = optional_str(&payload, "tenant_name")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{name}'s Account"));
    crate::security::display_name::check_len(
        &workspace_name,
        crate::security::display_name::MAX_NAME_CHARS,
        "tenant_name",
    )
    .map_err(AppError::UnprocessableEntity)?;

    // Check for duplicate email
    // `lower(email)` so a row stored before normalisation existed still counts as the same address.
    let existing =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users WHERE lower(email) = $1")
            .bind(&email)
            .fetch_one(&state.pool)
            .await?;

    if existing > 0 {
        // One email = one account (David, 2026-12-06): refused with the fleet's shared sentence,
        // which names the way back in. Never a silent merge, never a bare status.
        return Err(crate::security::account_identity::taken());
    }

    // ── USERNAME CLAIMED AT SIGNUP (David, 2026-12-30) ─────────────────────────────────────────
    // The username IS the workspace's address: kntcrd.com/<username> is the account's home path and
    // every card nests under it (kntcrd.com/<username>/<slug>). Optional at the wire level so API
    // clients written before this keep working; the signup forms send it. Stored as the tenant's
    // `subdomain` setting through the SAME validator the settings screen uses, so the live check can
    // never promise a name the save would refuse. Taken/reserved is a 409 decided BEFORE any row,
    // hash or mail is made.
    let username: Option<String> = match optional_str(&payload, "username")?
        .or(optional_str(&payload, "subdomain")?)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(
            crate::handlers::kinetic_handler::normalize_subdomain(&state.pool, Uuid::nil(), raw)
                .await?,
        ),
        None => None,
    };

    // Hash password
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let password_hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
        .to_string();

    // Create tenant
    let tenant_id = Uuid::new_v4();
    let tenant_slug = format!(
        "{}-{}",
        crate::security::display_name::slugify(&workspace_name),
        Uuid::new_v4()
            .to_string()
            .chars()
            .take(8)
            .collect::<String>()
    );
    // Mark the tenant as harness-created: the `X-Swift-Harness` header when the caller sent one,
    // otherwise the recipient's own harness/reserved domain (`probe_harness::for_signup`, measured
    // 2026-10-17). The marker is NEVER read from `payload` — a body field would let a customer mark
    // their own tenant. A real customer's domain is on neither list => NULL, byte-identical row.
    let probe_harness = crate::probe_harness::for_signup(&headers, &email);
    // ONE transaction (measured defect, 2026-10-12 — the same class the `register` handler carried).
    // The workspace, its owner row and its default settings used to be three separate INSERTs on
    // three pooled connections: a signup that failed after the tenant INSERT left the workspace
    // behind while the caller got a 500, and repeated attempts filled the operator's tenant list
    // with empty "…'s Workspace" rows. Committing only once the account is complete means a failed
    // signup writes nothing at all.
    let mut tx = state.pool.begin().await?;
    // The workspace row records the person's address too (measured defect, 2026-11-25): this door
    // created `tenants.email = NULL` for every self-serve customer, so the operator's Tenants list
    // showed a blank contact address for real accounts while console-created rows carried one.
    sqlx::query(
        "INSERT INTO tenants (id, name, slug, probe_harness, email) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tenant_id)
    .bind(&workspace_name)
    .bind(&tenant_slug)
    .bind(&probe_harness)
    .bind(&email)
    .execute(&mut *tx)
    .await?;

    // Create user
    // `users_email_key` is the real guard: the duplicate SELECT above is only a fast path, so two
    // racing signups for one address both pass it. The loser must get the same 409 the pre-check
    // returns, not the 500 a raw `?` turned the unique violation into.
    let user_id = Uuid::new_v4();
    let user_insert = sqlx::query(
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role, source_of_entry) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(&name)
    .bind("user")
    // The affiliate application's "traffic source" reads this back (the same source the signup page
    // sent: 'homepage' | 'affiliate_referral' | 'kinetic-landing'). Absent, it stays NULL.
    .bind(if source.is_empty() {
        None
    } else {
        Some(source.as_str())
    })
    .execute(&mut *tx)
    .await;
    if let Err(e) = user_insert {
        tx.rollback().await.ok();
        if crate::security::account_identity::is_duplicate_email(&e) {
            return Err(crate::security::account_identity::taken());
        }
        return Err(AppError::Database(e));
    }

    // Create default lead stages
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1, $2, 'lead_stages', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(json!(["New", "Contacted", "Qualified", "Proposal", "Negotiation", "Closed Won", "Closed Lost"]))
    .execute(&mut *tx)
    .await?;

    // The username claimed at signup becomes the workspace's `subdomain` setting — the ONE value
    // the settings screen and the public home redirect both read (David, 2026-12-30).
    if let Some(ref uname) = username {
        let uname_insert = sqlx::query(
            "INSERT INTO tenant_settings (id, tenant_id, key, value, created_at, updated_at) \
             VALUES ($1, $2, 'subdomain', to_jsonb($3::text), NOW(), NOW())",
        )
        .bind(Uuid::new_v4())
        .bind(tenant_id)
        .bind(uname)
        .execute(&mut *tx)
        .await;
        if let Err(e) = uname_insert {
            tx.rollback().await.ok();
            if e.to_string().contains("tenant_settings_subdomain_unique") {
                return Err(AppError::Conflict(format!(
                    "'{uname}' was just claimed — pick another username"
                )));
            }
            return Err(AppError::Database(e));
        }
    }

    // The workspace, its owner and its settings now exist as ONE unit. Commit BEFORE the plan
    // assignment and the credentials mail — both are published outcomes, not account rows.
    //
    // The workspace's API key is part of the same unit (kanban t_7863696b): every account is
    // minted one at creation, sealed for later display, and the mint + its audit row commit or
    // roll back with the account. `mint_on` is the ONE writer both signup doors and the Settings
    // create/regenerate routes funnel through.
    crate::handlers::api_keys::mint_on(
        &mut tx,
        tenant_id,
        Some(user_id),
        &crate::handlers::api_keys::auto_provisioned_key_name(&workspace_name),
    )
    .await?;

    tx.commit().await?;

    // A NEW workspace whose address already owns a CoreSwift account connects itself, with no key
    // to paste (kanban t_b7ec3e0d): the same-email-owns-both case the owner named. Best effort — the
    // account is already committed, and a hub that is down changes nothing about the signup. A
    // single-app customer has no company row, so this is a no-op for them (and the console tells
    // them a CoreSwift account is the prerequisite, instead of showing a key box that leads nowhere).
    crate::coreswift::spawn_auto_connect(
        state.pool.clone(),
        tenant_id,
        state.internal_sync_key.clone(),
    );

    // Assign the free tier of THIS product (kanban t_3641f326).
    //
    // This used to be `let plan_slug = "kinetic-free"` + `SELECT id FROM plans WHERE slug = $1`
    // and `if let Some(pid) { … }` with no else arm, so a from-zero install (generic plans:
    // free/starter/pro/enterprise) completed the signup with NO `tenant_plan_subscriptions` row,
    // silently. `plans.price` and `plans.side` are both NOT NULL, so the resolver always finds
    // the install's free tier, and it reports which one: a WARN when this install has no free plan
    // for the kinetic side, an ERROR plus `plan_assignment.warning` when it has none at all.
    // WHICH SIDE is derived from the REQUEST — never hardcoded (measured and fixed 2026-10-12).
    //
    // `POST /api/v1/auth/signup` is the public signup for BOTH products: the Kinetic Cards landing
    // page (`funnelswift.net/kinetic`, which sends `source: 'kinetic-landing'` and `plan:
    // 'kinetic-free'`) AND the MAIN FunnelSwift signup page (`funnelswift.net/signup.html`, which
    // sends `source: 'homepage'` or `'affiliate_referral'` and `plan: 'free'`). Pinning the Kinetic
    // side here seated every homepage and affiliate signup on `kinetic-free`, whose `max_forms` and
    // `max_leads` are both 0 — so a customer who signed up for the funnel / lead-capture product
    // landed on a plan with ZERO leads and ZERO forms (the web-to-lead builder answered 402; the
    // affiliate-only carve-out in `web_to_lead_handler` hid the rest). The side now follows the
    // `source` marker the two pages already send, defaulting to the MAIN product this route's own
    // page serves.
    // ── THE OPERATOR'S DEFAULT SEAT (platform setting, 2026-11-04) ─────────────────────────────
    // `default_plan_slug` names an ACTIVE, price-0 plan the operator has chosen as where a NEW
    // workspace starts. It decides the SIDE, because that is the value `assign_free_plan` seats by;
    // so the setting's effect is "a homepage signup that names no plan of its own lands on the
    // Kinetic free tier" when `kinetic-free` is chosen, and on the capture tier when it is cleared.
    //
    // It applies ONLY when the caller named no plan: a visitor who picked a plan on /pricing has
    // told us what they want, and a platform default must never overrule a customer's own choice.
    // An unknown or since-retired slug is ignored (the update handler refuses to save one, but a
    // plan can be retired afterwards) — the page's own marker still decides, exactly as before.
    let default_side = if requested_plan.is_empty() {
        match platform.default_plan_slug.as_deref() {
            Some(slug) => {
                let row: Option<String> = sqlx::query_scalar(
                    "SELECT side::text FROM plans WHERE slug = $1 AND price = 0",
                )
                .bind(slug)
                .fetch_optional(&state.pool)
                .await?;
                match row.as_deref() {
                    Some("kinetic") => Some(crate::plan_resolver::ProductSide::Kinetic),
                    Some(_) => Some(crate::plan_resolver::ProductSide::Capture),
                    None => None,
                }
            }
            None => None,
        }
    } else {
        None
    };
    let side = default_side.unwrap_or_else(|| {
        if source == "kinetic-landing" || requested_plan.starts_with("kinetic") {
            crate::plan_resolver::ProductSide::Kinetic
        } else {
            crate::plan_resolver::ProductSide::Capture
        }
    });
    let plan = crate::plan_resolver::assign_free_plan(
        &state.pool,
        tenant_id,
        side,
        "POST /api/v1/auth/signup",
    )
    .await?;

    // ── THE PLAN THE VISITOR ACTUALLY CHOSE (2026-10-21; ONE writer since 2026-10-29) ──────────
    // A visitor who picks a PAID card on /pricing is seated on that side's FREE tier (there is no
    // payment provider yet), so the ask must not be dropped on the floor: it is recorded as a PLAN
    // REQUEST — the same row the dashboard's own Upgrade button files — and reaches the operator's
    // queue and the customer's "your request is with us" card immediately.
    //
    // Only when the slug names a PAID plan on THIS workspace's side: a missing/unknown slug, the
    // free tier itself, or a slug belonging to the other product writes nothing (`price > 0` is the
    // paid test, the same predicate `plan_resolver` uses), and the insert is guarded by "no open ask
    // for this workspace and plan" so a double-submit cannot duplicate. Harness signups ARE
    // recorded — the operator's QUEUE hides harness tenants at read time, so attribution stays in
    // the data while the list the operator reads stays clean.
    //
    // The lookup, the legacy-spelling alias and the dedupe guard live in ONE place,
    // `file_chosen_plan_request`, because the register door needs the identical behaviour (it used
    // to drop the ask entirely — measured live 2026-10-29).
    let plan_request = file_chosen_plan_request(
        &state.pool,
        tenant_id,
        user_id,
        &email,
        &requested_plan,
        side,
        "POST /api/v1/auth/signup",
    )
    .await?;

    // ── THE CREDENTIAL EMAIL ────────────────────────────────────────────────────────────────────
    // Sent after the user row and the plan subscription exist, so the login details are true by the
    // time they arrive. A failure here is LOGGED LOUDLY and never silently swallowed: the signup
    // still succeeds (the account is real), but the operator must be able to see that the password
    // never reached the customer — which is exactly why the old flow was invisible: it generated a
    // password and emailed nobody.
    //
    // ── PROBE / HARNESS ACCOUNTS NEVER SEND (kanban t_36b55ed2) ─────────────────────────────────
    // The fleet's probes mint accounts through THIS route, and the fleet's harness domains
    // (`swiftsoftware.dev` / `.net`) are routable: David was receiving the welcome mail of accounts
    // created by machinery, and every probe burned a delivery on the domain's reputation. Two
    // independent reasons suppress the send, so silencing a probe needs no address change anywhere:
    //   1. the request carried `X-Swift-Harness` — the tenant is harness-marked (attribution by data,
    //      the `harness-marker-at-creation` contract); or
    //   2. the recipient is on a fleet harness domain (`crate::security::probe_addr`) — the layer
    //      that also catches an ad-hoc probe that never learned to send the header.
    // The account itself is still created, with its generated password, exactly as before: a probe
    // that needs the token in the response keeps getting it. Only the mail is withheld. A REAL
    // customer (no header, a domain of their own) reaches the send below byte-identically to before.
    // ── WHY ARM 1 READS THE HEADER, NOT THE TENANT MARKER (measured live 2026-10-24) ───────────
    // `probe_harness` is now ALSO set for a disposable-inbox address (`maxxspace.com`, via
    // `probe_addr::attribution_domain`) so a probe workspace no longer appears in the operator's
    // tenant list as a customer. That is ATTRIBUTION, and it must not silence the mail: the
    // credential-delivery proof reads the generated password back out of that inbox, so the moment
    // this arm keyed on the marker the browser signup was recorded `withheld` instead of sending
    // (`email_send_log`: "signup credentials email (withheld)", 2026-10-24 22:53Z). Arm 1 therefore
    // asks the REQUEST whether it declared itself a harness (`X-Swift-Harness`), which is the
    // suppression decision; the derived marker stays attribution-only. Arm 2 is unchanged: a
    // fleet-harness DOMAIN still suppresses (its mail would reach nobody).
    let probe_send_reason = crate::probe_harness::from_headers(&headers)
        .map(|marker| format!("X-Swift-Harness: {marker}"))
        .or_else(|| {
            crate::security::probe_addr::harness_domain(&email)
                .map(|domain| format!("fleet harness domain {domain}"))
        });
    // The OUTCOME is reported to the caller (`credentials_emailed` in the response). The page used
    // to promise "Check your email — we've sent your login details" unconditionally, so a genuine
    // send failure (measured on this app 2026-10-24: `email_send_log` carries a real
    // `failed … STARTTLS is not supported on this server` row) left a customer with a live account
    // and a password nobody could ever receive, hunting an inbox that would stay empty. Precedent
    // copied, not invented: ADASwift's register has answered `credentials_emailed` since 2026-10-24.
    // A withheld probe address is `false` too — for that recipient the truth is also "nothing was
    // sent", and the page must not claim otherwise.
    // WAS IT WITHHELD (or did it fail)? The page needs the difference (kanban t_499119d2): a
    // reserved address is a deliberate NON-SEND, not a mail outage, and a banner that blames "the
    // mail service" for it is how a probe signup gets read as a broken credentials mail. `false` for
    // both arms would conflate them, so the reason travels as its own flag — spelled `withheld`, the
    // field name this app's other credential doors already answer (admin invite / add user).
    let withheld = probe_send_reason.is_some();
    let credentials_emailed = match probe_send_reason {
        Some(reason) => {
            tracing::info!(
                email = %email,
                reason = %reason,
                "signup: credentials email SUPPRESSED — probe/harness account. The account is real and \
                 the generated password was returned to the caller; no mail was sent."
            );
            // The credentials mail is the one a new customer needs first, so a withheld one must be
            // visible on the operator's line instead of leaving an older "accepted" send standing.
            crate::email::record_withheld(&state.pool, "signup credentials email", &email, &reason)
                .await;
            false
        }
        None => match crate::email::send_credentials_email(
            &state.pool,
            tenant_id,
            &email,
            &name,
            &password,
        )
        .await
        {
            Ok(()) => {
                tracing::info!(email = %email, "signup: login credentials emailed");
                true
            }
            Err(e) => {
                tracing::error!(
                    email = %email,
                    error = %e,
                    "signup: account created but the CREDENTIAL EMAIL FAILED — the customer has no password. \
                     Check Admin > Settings > Email Provider."
                );
                false
            }
        },
    };

    // The state the signup page and `POST /api/v1/auth/initial-password` key on: this door MINTED
    // the first password and the mail carrying it did not go out, so the customer holds an account
    // whose password nobody has ever read. Best-effort — the account is real either way, and the
    // recovery door is what makes that state fixable instead of terminal.
    if password_was_minted && !credentials_emailed {
        if let Err(e) = sqlx::query("UPDATE users SET password_undelivered = TRUE WHERE id = $1")
            .bind(user_id)
            .execute(&state.pool)
            .await
        {
            tracing::warn!("signup: could not mark the undelivered credential for {email}: {e}");
        }
    }

    // ── TELL THE OPERATOR A CUSTOMER ARRIVED (2026-11-09) ───────────────────────────────────────
    // The account, its tenant, its plan and its credentials mail are all done by now; nobody was
    // told. The plan-request and support-request arms already mail `operator_alert_email`, and a
    // new workspace is the one event the operator most wants to see. Best effort: the signup is
    // already committed, so a mail failure is logged and the 201 stands. A probe/harness request
    // is silent exactly like its credentials mail — machinery must never mail the operator.
    if !withheld {
        let seated_plan = plan
            .to_json()
            .get("plan_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Err(e) = crate::email::send_signup_operator_alert(
            &state.pool,
            tenant_id,
            &name,
            &email,
            &seated_plan,
            &source,
        )
        .await
        {
            tracing::warn!(email = %email, error = %e, "signup: operator alert was not sent");
        }
    }

    // Log source if provided
    if !source.is_empty() {
        tracing::info!(
            source = %source,
            email = %email,
            plan = ?plan.slug(),
            "Public signup completed"
        );
    }

    // Handle affiliate referral code. The code is resolved against the namespace the rest of the
    // app publishes; an unresolved code is recorded anyway and FLAGGED (arm (b), t_8101edb5) — see
    // `RESOLVE_SQL` and the comment where `affiliate_code` is parsed.
    let mut referral: Option<Value> = None;
    if let Some(ref_code) = affiliate_code {
        let row = sqlx::query(RESOLVE_SQL)
            .bind(&ref_code)
            .fetch_one(&state.pool)
            .await?;
        let owner_id: Option<Uuid> = row.try_get("tenant_id")?;
        let owner_name: Option<String> = row.try_get("tenant_name")?;
        let affiliate_name: Option<String> = row.try_get("affiliate_name")?;
        let resolved = owner_id.is_some() || affiliate_name.is_some();

        if !resolved {
            tracing::warn!(
                affiliate_code = %ref_code,
                signup_email = %email,
                "Unresolved affiliate code: signup recorded and flagged, not refused"
            );
        }

        let _ = sqlx::query(
            r#"INSERT INTO referral_tracking (id, referrer_code, referred_email, referred_tenant_id, created_at, tenant_id)
               VALUES ($1, $2, $3, $4, NOW(), $4)"#,
        )
        .bind(Uuid::new_v4())
        .bind(&ref_code)
        .bind(&email)
        .bind(tenant_id)
        .execute(&state.pool)
        .await;

        referral = Some(json!({
            "code": ref_code,
            "resolved": resolved,
            "referrer_tenant": owner_id.map(|id| json!({
                "tenant_id": id.to_string(),
                "name": owner_name.clone().unwrap_or_default(),
            })),
            "affiliate_name": affiliate_name,
        }));
    }

    // Mint the same session JWT the main register path returns. Without it the Kinetic
    // landing page had nothing to hand the app: it stored `undefined` as the token and
    // then redirected to /dashboard on the *marketing* host, which is a 404. The app runs
    // on its own origin, so the caller passes this token over as ?token= (exactly what
    // the main landing page's register flow does); the SPA stores it and strips the URL.
    let now = Utc::now().timestamp() as usize;
    let claims = Claims {
        sub: user_id.to_string(),
        tenant_id: tenant_id.to_string(),
        email: email.clone(),
        role: "user".into(),
        exp: now + 86400 * 30,
        iat: now,
        aud: Some("funnelswift-api".to_string()),
        iss: Some("funnelswift".to_string()),
        impersonating: None,
        wsid: None,
        // A session minted by a handler is a PERSON, never an API key.
        via_api_key: false,
        // Issued by the public signup door (kanban t_a14ad547).
        origin: Some("signup".to_string()),
    };

    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Account created successfully",
            // Did the login mail actually leave? `false` means the customer has an account and NO
            // password in their inbox (a send failure, or a probe address the sender withholds).
            // The page must say so instead of promising mail that never left.
            "credentials_emailed": credentials_emailed,
            // True when the sender REFUSED to attempt the send (reserved/harness address), so the
            // page can say "that address cannot receive mail" instead of claiming a mail outage.
            "withheld": withheld,
            "token": token,
            "username": username,
            "home_url": username.as_ref().map(|u| format!("https://kntcrd.com/{u}")),
            // The flat slug this response always carried (null only when the install has no free
            // plan at all) plus the structured assignment that can never be silent.
            "plan": plan.slug(),
            "plan_side": side.label(),
            "plan_assignment": plan.to_json(),
            "plan_request": plan_request,
            "referral": referral,
            "user": {
                "id": user_id,
                "email": email,
                "name": name,
                "role": "user",
                "tenant_id": tenant_id
            }
        })),
    ))
}

#[cfg(test)]
mod legacy_plan_slug_tests {
    use super::{is_generic_free_pick, legacy_plan_slug, optional_str};
    use serde_json::json;

    /// The spelling the $79 card shipped until 2026-10-23 must name the tier that card sold.
    #[test]
    fn the_retired_agency_spelling_still_names_agency() {
        assert_eq!(legacy_plan_slug("agency-scale"), "agency");
    }

    /// Every live slug passes through untouched — the alias must not rewrite the catalogue.
    #[test]
    fn live_slugs_are_unchanged() {
        for slug in [
            "capture-free",
            "capture-starter",
            "kinetic-free",
            "kinetic-pro",
            "suite",
            "agency",
        ] {
            assert_eq!(legacy_plan_slug(slug), slug);
        }
    }

    /// An unknown word stays unknown, so the handler's warning fires instead of a wrong tier
    /// being recorded.
    #[test]
    fn unknown_words_are_not_invented_into_a_tier() {
        assert_eq!(legacy_plan_slug("notaplan"), "notaplan");
        assert_eq!(legacy_plan_slug(""), "");
    }

    /// A wrong-typed field is a REFUSAL, not a silent "the caller did not send it" (measured live
    /// 2026-10-31: a numeric `password` created the account on a minted password and answered 201).
    #[test]
    fn a_present_field_of_the_wrong_type_is_refused() {
        let body = json!({"name": "Fz", "email": "probe@example.invalid", "password": 12345678});
        let err = optional_str(&body, "password").unwrap_err();
        assert!(
            matches!(err, crate::error::AppError::UnprocessableEntity(ref m) if m == "password: that value is not valid for this form."),
            "a numeric password must be a 422 naming the field, never Ok(None): {err:?}"
        );
        let body = json!({"plan": ["kinetic-pro"]});
        assert!(optional_str(&body, "plan").is_err());
    }

    /// A generic free pick files nothing, while a paid-looking slug still does — the two arms the
    /// signup doors depend on (measured live 2026-11-18: `plan=free` filed "Free" and paged the
    /// operator).
    #[test]
    fn a_generic_free_pick_is_not_a_paid_ask() {
        for word in [
            "free",
            " FREE ",
            "free-tier",
            "free_plan",
            "free-plan",
            "freeplan",
            "trial",
        ] {
            assert!(
                is_generic_free_pick(word),
                "{word:?} names the free tier, so it must file no request"
            );
        }
        for word in [
            "kinetic-pro",
            "capture-starter",
            "suite",
            "agency",
            "free-cards",
            "freestyle",
        ] {
            assert!(
                !is_generic_free_pick(word),
                "{word:?} is not a generic free word; its ask must still be recorded"
            );
        }
    }

    /// Absent and null stay "not sent", and a string is the value itself — the three arms the
    /// handler actually relies on.
    #[test]
    fn absent_null_and_string_keep_their_meaning() {
        let body = json!({"email": "probe@example.invalid", "tenant_name": null});
        assert_eq!(optional_str(&body, "password").unwrap(), None);
        assert_eq!(optional_str(&body, "tenant_name").unwrap(), None);
        assert_eq!(
            optional_str(&body, "email").unwrap(),
            Some("probe@example.invalid")
        );
    }
}
