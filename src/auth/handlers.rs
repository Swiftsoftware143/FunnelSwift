use crate::auth::middleware::AuthUser;
use crate::auth::models::*;
use crate::email::send_reset_email;
use crate::error::AppError;
use crate::error::AppResult;
use crate::features;
use crate::state::AppState;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use jsonwebtoken::{encode, EncodingKey, Header};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

/// Lazily-generated dummy Argon2 hash used to equalize login timing for unknown
/// email addresses (prevents account-enumeration timing attacks).
fn dummy_password_hash() -> &'static str {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DUMMY.get_or_init(|| {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(b"funnelswift-timing-equalizer", &salt)
            .map(|h| h.to_string())
            .unwrap_or_default()
    })
}

pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<RegisterRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    // ── THE DOOR CAN BE CLOSED (platform setting, 2026-11-04) ──────────────────────────────────
    // Same gate as `public_signup_handler::public_signup`: the console's "Registration open" control
    // governs BOTH public signup doors, and this is the one the mobile app posts to. Enforcing it on
    // only one door would leave a hole the operator believes is shut. Existing accounts are never
    // touched — login, reset and profile are all separate routes.
    let platform = crate::platform_settings::load(&state.pool).await;
    if !platform.registration_open {
        tracing::warn!("register REFUSED: registration is closed by the platform setting");
        return Err(AppError::Forbidden(
            "We are not taking new signups at the moment. Your existing account still works — \
             please try again later, or contact us if you need a workspace today."
                .into(),
        ));
    }
    // Check if email already exists
    // Normalise and validate the address BEFORE the first SELECT (kanban t_38017305): the value
    // that is checked for a duplicate is the exact value that gets stored, put into the JWT claims
    // and returned. This writer had NO guard at all, so `{"email":"bad"}` minted a real account
    // whose login was not an address — unreachable by any credentials mail. A non-address is a 422
    // `{"error":"email: …"}` and nothing is written.
    let email = crate::security::email_addr::normalize(&req.email)
        .map_err(AppError::UnprocessableEntity)?;
    // ── VALIDATE THE WRITE: name lengths ────────────────────────────────────────────────────────
    // `users.name` and `tenants.name`/`tenants.slug` are `varchar(255)` and this writer had no
    // length check, so a long name reached the INSERT and came back as a raw
    // `500 {"error":"Database error"}` inside the signup transaction: the account was rolled back
    // and the caller was told nothing useful. Measured live 2026-10-16 on the sibling public door
    // (254 characters = 500, 200 = created); the same class applies here. Refused BEFORE the first
    // write, as a 422 the console can read.
    crate::security::display_name::normalize(&req.name).map_err(AppError::UnprocessableEntity)?;
    // ── VALIDATE THE WRITE: password policy (measured live 2026-10-16) ─────────────────────────
    // This door is in `PUBLIC_ROUTES` (auth/route_policy.rs), so the caller is anonymous and the
    // `password` string is entirely theirs. With no policy it was hashed verbatim: measured live,
    // `POST /api/v1/auth/register` with `"password": ""` answered 201, and `POST /api/v1/auth/login`
    // with that same empty password on the account it had just minted answered 200 — a working
    // account whose login is the empty string. The four sibling apps either mint a temporary
    // password when the field is empty (and mail it) or refuse anything under 6 characters; this
    // door did neither. Apply the fleet rule here, before anything is hashed and before any row.
    // ── THE FLEET RULE: EMPTY MINTS, SUPPLIED IS CHECKED (cron 2026-10-27) ────────────────────
    // The paragraph above has described the fleet rule since 2026-10-16 — "The four sibling apps
    // either mint a temporary password when the field is empty (and mail it) or refuse anything
    // under 6 characters" — and then applied only the second half, so a caller posting the
    // documented NAME + EMAIL shape was refused 422 "Enter your password." while
    // POST /api/v1/auth/signup answered 201 the same second. The empty value is no longer a weak
    // password: it means "mint one", from the SAME generator and the SAME credentials mailer the
    // public door uses, so the two doors cannot drift. An empty-or-absent password can therefore
    // never become an empty-string credential again (the defect this block was written for).
    let minted_password = req.password.trim().is_empty();
    let password = if minted_password {
        crate::handlers::public_signup_handler::generate_initial_password()
    } else {
        req.password.clone()
    };
    if !minted_password && password.len() < 6 {
        return Err(AppError::UnprocessableEntity(
            "Password must be at least 6 characters".to_string(),
        ));
    }
    if let Some(tenant_name) = req.tenant_name.as_deref() {
        crate::security::display_name::check_len(
            tenant_name,
            crate::security::display_name::MAX_NAME_CHARS,
            "tenant_name",
        )
        .map_err(AppError::UnprocessableEntity)?;
    }

    // Check if email already exists. `lower(email)` so a row stored before normalisation existed
    // (mixed case) still counts as the same address.
    let existing =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users WHERE lower(email) = $1")
            .bind(&email)
            .fetch_one(&state.pool)
            .await?;

    if existing > 0 {
        // One email = one account (David, 2026-12-06). The sentence is shared with every other
        // account-creating door: it names the way back in instead of leaving the caller with a
        // bare 409 and no next step.
        return Err(crate::security::account_identity::taken());
    }

    // ── USERNAME CLAIMED AT SIGNUP (David, 2026-12-30) ──────────────────────────────────────────
    // kntcrd.com/<username> is the account's home path and every card nests under it. Optional on
    // the wire so older API clients keep working; the signup forms send it. The SAME validator the
    // settings save uses, with no tenant to exclude — a taken or reserved name is refused before
    // any row, hash or mail is made.
    let username: Option<String> = match req
        .username
        .as_deref()
        .map(str::trim)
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

    // Create tenant. ONE name drives BOTH columns (measured defect, 2026-10-17): this door defaulted
    // the workspace NAME to "My Workspace" and the SLUG prefix to "default", so every account minted
    // through it — the native app's fallback, an integration, a harness that does not send
    // `tenant_name` — landed in the operator's tenant list as an identical "My Workspace" row under a
    // `default-…` slug, indistinguishable from the next one. The PUBLIC signup
    // (`handlers::public_signup_handler`) has always derived "<name>'s Account" from the person's
    // own name; this door now does the same, and `display_name::normalize` above has already refused
    // an empty name, so the fallback only covers a whitespace-only `tenant_name`.
    let tenant_id = Uuid::new_v4();
    let workspace_name = req
        .tenant_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}'s Account", req.name.trim()));
    let tenant_slug = format!(
        "{}-{}",
        crate::security::display_name::slugify(&workspace_name),
        Uuid::new_v4().to_string().get(..8).unwrap_or("x")
    );
    // Mark the tenant as harness-created: the `X-Swift-Harness` header when the caller sent one,
    // otherwise the recipient's own harness/reserved domain (`probe_harness::for_signup`, measured
    // 2026-10-17 — see that fn for why the address arm exists). A real customer's domain is on
    // neither list, so this is NULL and the row is byte-identical to what it was before.
    let probe_harness = crate::probe_harness::for_signup(&headers, &email);
    // ONE transaction, begun before the first write and committed only once the account is
    // complete (measured defect, 2026-10-12). Each INSERT used its own pooled connection, so a
    // signup that failed after the tenant INSERT left the workspace behind while the caller got a
    // 500: eight concurrent registers with one address produced seven 500s and SEVEN orphan
    // tenants (zero users), which sit in the operator's tenant list as "My Workspace". A
    // transaction rolls the loser's workspace back, so the failure is a clean 409 and nothing is
    // written.
    let mut tx = state.pool.begin().await?;

    // `email` is the person's own address and it belongs on the workspace row too (measured
    // defect, 2026-11-25): every tenant this door created carried `tenants.email = NULL` while the
    // console-created ones carried it, so a real self-serve customer (`EMI Mold Removal Tulsa OK`,
    // live) had a blank contact address in the operator's Tenants list and nothing for the
    // owner-address fallbacks to read. The identity lives in `users`, and the workspace row now
    // records the same address in the same transaction.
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
    // `users_email_lower_key` (and the older case-sensitive `users_email_key`) is the real guard
    // against a duplicate address; the SELECT above is only a fast path and cannot make the check
    // atomic. Two racing signups for one address both pass it, so the loser must be told the truth
    // — the 409 the pre-check already returns — instead of the 500 a raw `?` turned the unique
    // violation into.
    let user_id = Uuid::new_v4();
    let user_insert = sqlx::query(
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(user_id)
    .bind(tenant_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(&req.name)
    .bind("user")
    .execute(&mut *tx)
    .await;
    if let Err(e) = user_insert {
        tx.rollback().await.ok();
        if crate::security::account_identity::is_duplicate_email(&e) {
            return Err(crate::security::account_identity::taken());
        }
        return Err(AppError::Database(e));
    }

    // API-key auto-mint was RETIRED here (kanban t_5a3c2d9c, decision t_538505de ARM b).
    // Signup used to hash a random `fs_…` value with Argon2id and INSERT it into `api_keys` as
    // 'Auto-generated'. That key authenticated nothing (key_hash was never SELECTed for comparison),
    // the register response returns {token,user} only and /me returned the 8-char prefix only, so no
    // caller ever received it. The credential surface (routes, handler, model, this mint) is gone,
    // and t_726416be dropped the `api_keys` TABLE itself (migration 090) together with the last
    // reader — the prefix-only `api_key` field this handler used to add to the /me response.

    // Create default settings for tenant
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1, $2, 'lead_stages', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(serde_json::json!(["New", "Contacted", "Qualified", "Proposal", "Negotiation", "Closed Won", "Closed Lost"]))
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

    // The workspace, its owner and its settings now exist as ONE unit. Commit before the plan
    // assignment, whose own failure path is already published in the response.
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

    // A workspace created here connects itself to CoreSwift when its address already owns the
    // matching company (kanban t_b7ec3e0d): the same hook every other creation door carries, so a
    // customer never has to paste a key to make lead sync work. Best effort by construction.
    crate::coreswift::spawn_auto_connect(
        state.pool.clone(),
        tenant_id,
        state.internal_sync_key.clone(),
    );

    // Auto-assign the free tier of THIS product (kanban t_3641f326).
    //
    // This used to be `let plan_slug = "capture-free"` + `SELECT id FROM plans WHERE slug = $1`
    // and `if let Some(pid) { … }` with no else arm — so on a from-zero install, whose plans are
    // 000001's generic free/starter/pro/enterprise, the lookup returned None and the signup
    // completed with NO `tenant_plan_subscriptions` row at all, silently. The resolver now binds
    // the free tier through `plans.price = 0` + `plans.side` (both NOT NULL) and reports what it
    // did: a warning in the log when this install has no free plan for this side, an ERROR and a
    // `plan_assignment.warning` in the response when it has no free plan at all.
    // WHICH SIDE is derived from the REQUEST — never hardcoded (measured live 2026-10-21).
    //
    // The pricing cards on funnelswift.net carry the slug the visitor picked into /signup.html
    // (`?plan=kinetic-pro`), and that page posts it back here as `plan`. This handler used to
    // ignore it and pin `ProductSide::Capture`, so a visitor who chose Kinetic Pro landed on a
    // Capture workspace whose dashboard reads "Cards not on this plan" — the exact defect the
    // page-side change was meant to remove, silently re-introduced on the server. Same predicate
    // the sibling public door (`handlers::public_signup_handler::public_signup`) already uses: a
    // slug starting `kinetic` is the Kinetic Cards product, anything else (including a missing
    // field) is the Capture product this route's own page serves.
    let side = match req.plan_slug.as_deref() {
        Some(p) if p.trim().to_lowercase().starts_with("kinetic") => {
            crate::plan_resolver::ProductSide::Kinetic
        }
        _ => crate::plan_resolver::ProductSide::Capture,
    };
    let plan = crate::plan_resolver::assign_free_plan(
        &state.pool,
        tenant_id,
        side,
        "POST /api/v1/auth/register",
    )
    .await?;

    // ── THE PLAN THE CALLER CHOSE ON THE PRICING PAGE ───────────────────────────────────────────
    // This door read `plan_slug` ONLY to pick the product side and then dropped the ask: measured
    // live 2026-10-29, `{"plan_slug":"kinetic-pro"}` and `{"plan":"kinetic-pro"}` both answered 201
    // with the account on Kinetic Free, no `plan_request` in the body and ZERO `plan_requests` rows
    // — while this app's public door filed the request for the identical ask. Integrations and the
    // native app's fallback use THIS route, so a caller who asked for a paid plan was seated on
    // free with nobody told. One shared writer now records it, exactly as the public page does.
    let plan_request = crate::handlers::public_signup_handler::file_chosen_plan_request(
        &state.pool,
        tenant_id,
        user_id,
        &email,
        req.plan_slug.as_deref().unwrap_or(""),
        side,
        "POST /api/v1/auth/register",
    )
    .await?;

    // Generate JWT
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
        // Issued here, so it may use the money/mail doors (kanban t_a14ad547).
        origin: Some("signup".to_string()),
    };

    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))?;

    // A minted password exists nowhere else, so it MUST reach the customer or the account is
    // unreachable. Same two suppression reasons as the public door (an `X-Swift-Harness` request, or
    // a fleet harness domain) — a probe account is still created and still gets its token, only the
    // mail is withheld. `credentials_emailed` tells the caller the truth either way, which is the
    // field the sibling apps' doors already answer (ADASwift 2026-10-24, public door here 2026-10-24).
    let credentials_emailed = if !minted_password {
        None
    } else {
        let suppressed = crate::probe_harness::from_headers(&headers)
            .map(|marker| format!("X-Swift-Harness: {marker}"))
            .or_else(|| {
                crate::security::probe_addr::harness_domain(&email)
                    .map(|domain| format!("fleet harness domain {domain}"))
            });
        Some(match suppressed {
            Some(reason) => {
                tracing::info!(
                    email = %email,
                    reason = %reason,
                    "register: credentials email SUPPRESSED — probe/harness account; the account is real"
                );
                crate::email::record_withheld(
                    &state.pool,
                    "signup credentials email",
                    &email,
                    &reason,
                )
                .await;
                false
            }
            None => match crate::email::send_credentials_email(
                &state.pool,
                tenant_id,
                &email,
                &req.name,
                &password,
            )
            .await
            {
                Ok(()) => {
                    tracing::info!(email = %email, "register: minted login credentials emailed");
                    true
                }
                Err(e) => {
                    tracing::error!(
                        email = %email,
                        error = %e,
                        "register: account created but the CREDENTIAL EMAIL FAILED — the caller has no password"
                    );
                    false
                }
            },
        })
    };

    // The state both the signup page and `POST /api/v1/auth/initial-password` key on: this door
    // MINTED the first password and the mail carrying it did not go out, so the customer holds an
    // account whose password nobody has ever read. Only the minted arm can set this — a caller who
    // brought their own password already knows it, whatever the welcome mail did. Best-effort: the
    // account is already minted, and refusing the signup here would be worse than the state it
    // describes (the door below is what makes that state recoverable).
    if minted_password && credentials_emailed == Some(false) {
        if let Err(e) = sqlx::query(
            "UPDATE users SET password_undelivered = TRUE WHERE id = $1 AND is_active = true",
        )
        .bind(user_id)
        .execute(&state.pool)
        .await
        {
            tracing::warn!("register: could not mark the undelivered credential for {email}: {e}");
        }
    }

    // ── TELL THE OPERATOR A CUSTOMER ARRIVED (2026-11-09) ───────────────────────────────────────
    // Same event as the public door's alert: an account, a tenant and a plan now exist and nobody
    // was told. Best effort — the rows are committed, so a mail failure is logged and the 201
    // stands. A probe/harness request stays silent for the same two reasons its credentials mail
    // does, so machinery can never mail the operator.
    let signup_is_probe = crate::probe_harness::from_headers(&headers).is_some()
        || crate::security::probe_addr::harness_domain(&email).is_some();
    if !signup_is_probe {
        let seated_plan = plan
            .to_json()
            .get("plan_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Err(e) = crate::email::send_signup_operator_alert(
            &state.pool,
            tenant_id,
            &req.name,
            &email,
            &seated_plan,
            "POST /api/v1/auth/register",
        )
        .await
        {
            tracing::warn!(email = %email, error = %e, "register: operator alert was not sent");
        }
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "token": token,
            // Which plan the new account landed on (kanban t_3641f326): `plan` stays the flat slug
            // this response's shape always carried (null only if the install has NO free plan at
            // all), `plan_assignment` is the structured form that can never be silent.
            "plan": plan.slug(),
            "plan_assignment": plan.to_json(),
            // What came of the tier the caller chose, in the shape the signup pages read
            // (`plan_request.plan_name`); `null` when no paid tier was named or none matched.
            "plan_request": plan_request,
            // `true` only when this door MINTED the password (the caller sent none) AND the mail
            // left; `null` when the caller supplied their own password, where no mail is owed.
            "credentials_emailed": credentials_emailed,
            "username": username,
            "home_url": username.as_ref().map(|u| format!("https://kntcrd.com/{u}")),
            "user": {
                "id": user_id,
                "email": email,
                "name": req.name,
                "role": "user",
                "tenant_id": tenant_id
            }
        })),
    ))
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<LoginRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<Json<serde_json::Value>> {
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    // ── THE FLEET SIGN-IN LOCKOUT (David, 2026-12-06) ───────────────────────────────────────────
    // Two keys, both checked before any password work: the ACCOUNT — `sha256(lower(trim(email)))`,
    // the bypass-proof arm because it does not depend on the caller's address — and the CLIENT
    // ADDRESS, the twin that stops one source guessing across many accounts. Five failures in
    // fifteen minutes on either key is a lock that backs off 15m → 30m → 1h → 2h → 4h. Both keys
    // are checked for an unknown address too, so the 429 is never an account-existence oracle.
    // See `crate::login_throttle`.
    let ip = crate::login_throttle::client_identity(&headers);
    let account_key =
        crate::login_throttle::account_key(crate::login_throttle::ACTION_LOGIN, &req.email);
    let ip_key = crate::login_throttle::ip_key(crate::login_throttle::ACTION_LOGIN, &ip);
    if let Err(wait) =
        crate::login_throttle::check_all(&state.login_throttle, &[&account_key, &ip_key])
    {
        // Read-only: a refusal never counts as a new failure and never extends the deadline.
        tracing::warn!(account = %crate::login_throttle::account_hash(&req.email), ip, wait, "sign-in refused: lockout in force");
        return Err(AppError::TooManyAttempts {
            retry_after_secs: wait,
        });
    }

    let user = sqlx::query_as::<_, User>(
        "SELECT * FROM users WHERE lower(email) = $1 AND is_active = true",
    )
    .bind(crate::security::email_addr::lookup_key(&req.email))
    .fetch_optional(&state.pool)
    .await?;

    // Always run an Argon2 verification (even for unknown emails) so response timing
    // does not reveal whether an account exists.
    let hash_to_check = match &user {
        Some(u) => u.password_hash.clone(),
        None => dummy_password_hash().to_string(),
    };
    // A stored hash that is not a usable PHC string is NOT a credential: no password can match
    // it, so the caller gets the same generic 401 a wrong password gets. It must never become a
    // 500 — that both announces that this row is broken and makes it a probe target. (The dummy
    // hash used for an unknown address is always parseable, so this arm is only ever a corrupt
    // real row.) Same rule WorkflowSwift's login already states for its placeholder rows.
    //
    // The Argon2 verify runs even for an unknown address, so response timing does not reveal
    // whether an account exists; a failure then counts against BOTH the account and the address.
    let verified = match PasswordHash::new(&hash_to_check) {
        Ok(parsed) => Argon2::default()
            .verify_password(req.password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    };
    let user = match (verified, user) {
        (true, Some(user)) => user,
        _ => {
            crate::login_throttle::count_failure(
                &state.login_throttle,
                &state.pool,
                crate::login_throttle::ACTION_LOGIN,
                Some(&account_key),
                &ip_key,
                Some(&req.email),
                &ip,
            )
            .await;
            return Err(AppError::Unauthorized("Invalid email or password".into()));
        }
    };

    // A CLOSED account (2026-11-13, migration 132). Checked here — after the Argon2 verification
    // above and after `user` is known — so this sentence can never become an account-existence
    // oracle: only a caller who proved the password is told the account is closed. The row, the
    // workspace and its figures are all kept for the operator; what is gone is every way back in
    // (`forgot_password` sends no link and `reset_password` refuses, so a reset cannot reopen it).
    if user.closed_at.is_some() {
        return Err(AppError::Forbidden(
            "This account was closed, so it can no longer be signed in to. Its data is still held for \
             the operator. Contact support if you want it reopened."
                .into(),
        ));
    }

    // A real sign-in clears the ACCOUNT's history, so a customer who mistyped a couple of times is
    // never carried toward a pause by attempts that are behind them. The ADDRESS bucket is NOT
    // cleared here on purpose: an attacker who owns any account could otherwise spend an address's
    // failures and then wipe them by signing in to their own account, which would defeat the
    // per-address twin. The address bucket decays on its own window instead.
    state.login_throttle.clear(&account_key);

    // tenants.status enforcement, part 1 of 4 (kanban t_af890bbf). A retired workspace cannot mint
    // a new session. Checked AFTER the Argon2 verification above — a WRONG password is still the
    // same 401 as always, so this refuses a correct password (403) without turning the endpoint
    // into an account-existence oracle. `role == "admin"` is exempt: see
    // `handlers::tenant_handler::workspace_access_allowed`.
    if !crate::handlers::tenant_handler::workspace_access_allowed(
        &state.pool,
        user.tenant_id,
        &user.role,
    )
    .await?
    {
        return Err(AppError::Forbidden(
            crate::auth::global_auth::WORKSPACE_INACTIVE.into(),
        ));
    }

    // Stamp the sign-in (migration 118). The operator's workspace people table is the only place
    // that can answer "did this customer ever actually get in?" — the credentials mail is the one
    // thing between a self-serve signup and a usable account, and without this stamp a workspace
    // whose welcome mail never arrived looks exactly like a quiet one. Best-effort on purpose: the
    // caller has already proved the password, so a failed stamp must never turn a good login into
    // an error — it only leaves the timestamp as it was.
    if let Err(e) = sqlx::query("UPDATE users SET last_login_at = NOW() WHERE id = $1")
        .bind(user.id)
        .execute(&state.pool)
        .await
    {
        tracing::warn!(user = %user.id, "sign-in not stamped: {e}");
    }

    // A sign-in that WORKED is proof the customer knows their password, whatever the signup mail
    // did — so the "choose your own first password" door closes here too. Best-effort, like the
    // stamp above: the caller has already proved the password and must never see an error for it.
    if let Err(e) = sqlx::query(
        "UPDATE users SET password_undelivered = FALSE WHERE id = $1 AND password_undelivered",
    )
    .bind(user.id)
    .execute(&state.pool)
    .await
    {
        tracing::warn!(user = %user.id, "initial-password latch not cleared on sign-in: {e}");
    }

    let now = Utc::now().timestamp() as usize;
    let claims = Claims {
        sub: user.id.to_string(),
        tenant_id: user.tenant_id.to_string(),
        email: user.email.clone(),
        role: user.role.clone(),
        exp: now + 86400 * 30,
        iat: now,
        aud: Some("funnelswift-api".to_string()),
        iss: Some("funnelswift".to_string()),
        impersonating: None,
        wsid: None,
        // A session minted by a handler is a PERSON, never an API key.
        via_api_key: false,
        // Issued by a real sign-in, so it may use the money/mail doors (kanban t_a14ad547).
        origin: Some("login".to_string()),
    };

    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))?;

    // THE SIGNUP DOOR DOES NOT PUSH A LEAD — and the dead code that pretended it might is gone
    // (kanban t_934b3a07). What sat here was a commented-out `coreswift_push::push_to_coreswift`
    // call using the global internal-sync key and the NEW TENANT's own id as the CoreSwift tenant.
    // It could never work: that helper no longer exists (its callee refused every call and was
    // deleted 2026-09-25), a tenant created one millisecond ago holds no CoreSwift BYOK key, and
    // FunnelSwift tenant ids are not CoreSwift tenant ids. The direct lead path this app DOES own
    // is per-workspace (src/coreswift.rs) and runs on the capture doors — funnel page, web-to-lead,
    // kinetic card, panel create, stage change and CSV import — never on signup. Leaving the
    // commented block in place is how the "nothing pushes automatically" gap survived a year of
    // reading this file, so it is deleted rather than kept.

    Ok(Json(json!({
        "token": token,
        "user": {
            "id": user.id,
            "email": user.email,
            "name": user.name,
            "role": user.role,
            "tenant_id": user.tenant_id
        }
    })))
}

/// `POST /api/v1/auth/initial-password` — `{password}`.
///
/// The recovery the signup page owes a customer whose credentials mail did not leave: they hold a
/// session (signup returns one) but no password, and "send yourself a reset code" travels the same
/// mail path that just failed. This sets the first password they will ever know, ONCE.
///
/// The gate is in the UPDATE, not in a claim: `AND password_undelivered` means an account whose mail
/// DID arrive (or which already used this door) matches no row and gets a 409 — the door can never
/// overwrite a password the customer already knows. `sessions_valid_from` is bumped with the same
/// statement, so any session minted before this choice stops being valid.
pub async fn set_initial_password(
    state: State<AppState>,
    auth: AuthUser,
    Json(req): Json<InitialPasswordRequest>,
) -> AppResult<Json<serde_json::Value>> {
    if req.password.len() < 8 {
        return Err(AppError::BadRequest(
            "Password must be at least 8 characters".into(),
        ));
    }
    let user_id = Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    let salt = SaltString::generate(&mut OsRng);
    let new_hash = Argon2::default()
        .hash_password(req.password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
        .to_string();
    // ONE clock reading for the revocation line AND the token minted below, so the caller's own
    // session is provably not "before" the line it just moved.
    let issued_at = Utc::now().timestamp();

    let updated = sqlx::query(
        "UPDATE users SET password_hash = $1, password_undelivered = FALSE, \
                sessions_valid_from = to_timestamp($3), updated_at = NOW() \
           WHERE id = $2 AND password_undelivered AND is_active = true",
    )
    .bind(&new_hash)
    .bind(user_id)
    .bind(issued_at as f64)
    .execute(&state.pool)
    .await?;

    if updated.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "A password has already been set for this account. Sign in with it, or send yourself a \
             reset code."
                .into(),
        ));
    }

    tracing::info!(user = %user_id, "initial password chosen by the signup session");
    // THE TAB THAT JUST CHOSE THE PASSWORD STAYS SIGNED IN (2026-11-06). The revocation line
    // above ends every session minted BEFORE it, and the signup session that called this door is
    // one of them: the 200 dropped the customer onto the sign-in screen immediately after they
    // set the first password they ever knew. Same fix, same reason as `change_password` below —
    // the boundary allows a session minted in the same second (`iat < valid_from`), the line and
    // the token are both derived from ONE clock reading, and the token goes back to the caller.
    let fresh = reissue_session(&state, user_id, issued_at, auth.via_api_key).await?;
    Ok(Json(json!({"status": "ok", "token": fresh})))
}

pub async fn me(state: State<AppState>, auth: AuthUser) -> Json<serde_json::Value> {
    // Get user's name, username, company and profile picture.
    //
    // `company` (migration 098) and `avatar_url` are the two fields the profile screen renders and
    // writes. Both live only on `users` — the picture's BYTES are in `user_avatars` and are read by
    // `get_avatar`, never here, so this row stays small.
    let user_info: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        // `email` is read from the ROW, not from the JWT claim (cron 2026-10-18). The claim is a
        // snapshot taken at sign-in, so a customer who had just CONFIRMED a change of sign-in
        // address saw the OLD address on their own profile until they signed in again — the one
        // screen they would go to in order to check. The address is the account's identity, so
        // this answer must come from the account.
        //
        // The avatar URL is published ONLY when the bytes behind it exist (measured 2026-11-20:
        // `users.avatar_url` held a pointer for an account whose `user_avatars` row was gone, so
        // every screen of admin.funnelswift.net fetched /api/v1/auth/avatar/<id> and painted a
        // broken image — a browser walk flagged 36/37 views on that one 404). The pointer is a
        // cache; `user_avatars` is the picture. A stale pointer now reads as "no picture", which
        // is the state the console can actually render (initials), never a 404.
        "SELECT u.name, u.username, u.company, \
                CASE WHEN a.user_id IS NULL THEN NULL ELSE u.avatar_url END AS avatar_url, \
                u.email \
           FROM users u LEFT JOIN user_avatars a ON a.user_id = u.id \
          WHERE u.id::text = $1",
    )
    .bind(&auth.user_id)
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);

    // The `api_key` field of this response was REMOVED (kanban t_726416be). It used to carry the
    // 8-char prefix of the caller's 'Auto-generated' `api_keys` row — the last reader of that table
    // once the credential surface went (t_538505de ARM b / t_5a3c2d9c). Migration 090 drops the
    // table, and no shipped surface ever read this field (box-wide grep: www-app, www-admin and
    // FunnelSwift-Mobile have zero references to `/me`'s `api_key`; the mobile client's `api_key`
    // comes from GET /incentiveswift/config, a different endpoint). Leaving the SELECT would have
    // turned every GET /me into a logged 42P01 with a permanently null field.

    // `available_products` was REMOVED here (kanban t_e0f9b86b). It was built as
    //   SELECT (row_to_json(t.*)::jsonb - 'api_key') AS p FROM target_software t ORDER BY t.name
    //   (that table was itself retired by migration 088 — kanban t_0aaf0bc5 — for holding 0 rows
    //   and dispatching nothing)
    // with no tenant filter, so every authenticated caller got EVERY tenant's routing targets
    // (name, webhook_url, portfolio_company_id, events, is_active). The field is deleted rather
    // than tenant-scoped because no shipped surface reads it (box-wide grep: www-app,
    // www-admin and FunnelSwift-Mobile have zero references) and the same rows are already
    // served, correctly scoped, by GET /target-software (WHERE tenant_id = $1). Deleting it
    // removes the leak with no loss of capability; use that endpoint for a tenant's targets.

    // Get current plan subscription
    let current_plan: Option<serde_json::Value> = sqlx::query_as::<_, (serde_json::Value,)>(
        r#"
            SELECT (row_to_json(p.*)::jsonb
                    || jsonb_build_object('billing_cycle',
                           COALESCE(tps.billing_cycle, p.billing_cycle)))::jsonb
            FROM plans p
            JOIN tenant_plan_subscriptions tps ON tps.plan_id = p.id
            WHERE tps.tenant_id::text = $1 AND tps.status = 'active'
            ORDER BY tps.start_date DESC
            LIMIT 1
        "#,
    )
    .bind(&auth.tenant_id)
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None)
    .map(|(r,)| r);

    // The workspace's actual TIER, as one display string. The console used to paint a raw role word
    // ("User"/"Admin") under the account name, which is where the tier belongs (David 2026-10-08):
    // a customer reads "Kinetic Free", not "User". `current_plan` is the plans row (jsonb) of the
    // active subscription.
    //
    // WHAT WAS WRONG (measured LIVE 2026-10-28): a workspace with NO active subscription answered
    // the literal string "Free". This install's catalogue contains no such tier — its price-0 rows
    // are "Capture Free" and "Kinetic Free" — so the console painted a level that exists in no row.
    // Measured: 7 of 13 workspaces were in that state. The app must not invent a level: with no
    // subscription the answer is `plan_name: null` plus `plan_assigned: false`, and the console says
    // "No plan assigned". What the gates DO enforce for that workspace is a real row, though
    // (`features::effective_plan` fails CLOSED to this install's price-0 tier, t_c5eedbd0), so the
    // same response publishes it as `plan_effective_name` + `plan_is_default` — the dashboard may
    // name the tier the workspace is held to, never claim a tier it does not hold. A workspace that
    // really is on a free tier still reads that tier's own catalogue name under `plan_name`.
    let plan_name: Option<String> = current_plan
        .as_ref()
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string);
    let plan_assigned = plan_name.is_some();
    // The plan's SLUG — the fleet's identifier for a tier. Every sibling app publishes it on its own
    // `/auth/me` (measured 2026-11-09: ADASwift `plan_slug: "free"`, IncentiveSwift a flat
    // `plan_name`, both alongside the display name), and the tag→free-account provisioning contract
    // names a plan by `source_app` + `plan_slug`. This route published only the display NAME, so a
    // client had to parse the whole `current_plan` jsonb to learn which tier the workspace holds.
    // Additive on purpose: `current_plan` stays exactly as it was, so no existing reader changes.
    let plan_slug: Option<String> = current_plan
        .as_ref()
        .and_then(|p| p.get("slug"))
        .and_then(|s| s.as_str())
        .map(str::to_string);

    // The level the GATES enforce when no plan row is assigned (`features::effective_plan`, the one
    // resolver every limit now reads). Without this the dashboard told a plan-less workspace "its
    // limits are not set" while every gate compared it against the install's free tier — the panel
    // and the gate disagreeing about the same workspace, which is the exact divergence features.rs
    // exists to prevent. `plan_is_default` marks the level as the install's fallback rather than a
    // plan the customer holds, so the console can say "no plan chosen yet — running on <name>" and
    // still never claim a paid tier was bought (missedcallrespondr's Tenants list publishes the same
    // pair — `plan_effective_name` + `plan_is_default` — for the operator's view of this state).
    let tenant_uuid = auth.tenant_id.parse::<Uuid>().ok();
    let (plan_effective_name, plan_is_default) = match (plan_assigned, tenant_uuid) {
        (true, _) | (false, None) => (None, false),
        (false, Some(tid)) => match crate::features::effective_plan_label(&state, tid).await {
            Ok(Some((name, defaulted))) => (Some(name), defaulted),
            // No price-0 plan on this install: nothing to name, so name nothing.
            _ => (None, false),
        },
    };

    // THE WORKSPACE'S OWN NAME AND ADDRESS (2026-11-10). Until now `/auth/me` described the PERSON
    // (name, company, picture) and the plan, and said nothing about the workspace the person is
    // signed in to — so the console could not show it and `PATCH /api/v1/workspace` (the rename door
    // added the same day) would have had no screen to live on. `tenant_name` is the display name the
    // owner can now change; `tenant_slug` is the workspace's public funnel address, read-only here on
    // purpose (renaming must never move a link). Both are the caller's OWN tenant, taken from the
    // session, never from the request.
    let workspace: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT name, slug FROM tenants WHERE id::text = $1")
            .bind(&auth.tenant_id)
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);

    // Owns the workspace? The SAME rule the team doors and `PATCH /api/v1/workspace` use (creator,
    // appointed company_admin, or the platform operator). Without it the console had to guess from
    // `role`, and FunnelSwift signup writes `role = "user"` for the very person who created the
    // workspace — so a role guess hides the rename control from the only person allowed to use it.
    let owns_workspace = match tenant_uuid {
        Some(tid) => crate::handlers::team_handler::is_workspace_owner(&state, &auth, tid)
            .await
            .unwrap_or(false),
        None => false,
    };

    Json(json!({
        "user_id": auth.user_id,
        "tenant_id": auth.tenant_id,
        "tenant_name": workspace
            .as_ref()
            .map(|(n, _)| n.clone())
            .unwrap_or_default(),
        "tenant_slug": workspace.as_ref().and_then(|(_, s)| s.clone()),
        "is_workspace_owner": owns_workspace,
        "email": user_info
            .as_ref()
            .and_then(|(_, _, _, _, e)| e.clone())
            .unwrap_or_else(|| auth.email.clone()),
        "name": user_info.as_ref().map(|(n, _, _, _, _)| n.clone()).unwrap_or_default(),
        "username": user_info.as_ref().and_then(|(_, u, _, _, _)| u.clone()).unwrap_or_default(),
        "company": user_info.as_ref().and_then(|(_, _, c, _, _)| c.clone()).unwrap_or_default(),
        "avatar_url": user_info.as_ref().and_then(|(_, _, _, a, _)| a.clone()).unwrap_or_default(),
        "role": auth.role,
        "is_admin": auth.is_admin,
        "impersonating": auth.impersonating,
        "current_plan": current_plan,
        "plan_name": plan_name,
        // The tier's slug, the same identifier the provisioning flow and every sibling app use
        // (null when this workspace holds no subscription — `plan_assigned` says which case it is).
        "plan_slug": plan_slug,
        // false => this workspace holds NO active subscription. The console says "No plan
        // assigned" instead of guessing a tier; the operator's Tenants list prints the same state,
        // and the operator fixes it with POST /api/v1/tenants/:id/plan.
        "plan_assigned": plan_assigned,
        // The tier this workspace is ACTUALLY held to, published only when that tier came from the
        // install's fallback (`plan_is_default`). A customer can then read "no plan chosen yet —
        // running on Capture Free" instead of being told its limits are unset while the gates are
        // enforcing them.
        "plan_effective_name": plan_effective_name,
        "plan_is_default": plan_is_default
    }))
}

#[derive(Deserialize)]
pub struct UpdateProfileRequest {
    pub name: Option<String>,
    pub username: Option<String>,
    /// The Company the profile screen collects. Nothing else in the product writes it (signup is
    /// NAME + EMAIL only), so this is its only writer.
    pub company: Option<String>,
}

pub async fn update_profile(
    state: State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateProfileRequest>,
) -> AppResult<Json<serde_json::Value>> {
    // A blank NAME would leave the console header and every "signed in as" line empty, so it is
    // refused rather than stored. Company may legitimately be cleared, so an empty value is written.
    if let Some(name) = req.name.as_deref() {
        if name.trim().is_empty() {
            return Err(AppError::BadRequest("Name cannot be empty".into()));
        }
    }

    // …and the storage limits (measured defect, 2026-10-16): `users.name`, `users.username` and
    // `users.company` are all `varchar(255)`, so a long value reached the UPDATE and answered
    // `500 {"error":"Internal server error"}` — the profile screen's own save failing after the user
    // typed. Refused before the write, as a 422 naming the field. Empty stays legal for
    // `username`/`company` (both are clearable), so only the length is checked for those.
    if let Some(name) = req.name.as_deref() {
        crate::security::display_name::normalize(name).map_err(AppError::UnprocessableEntity)?;
    }
    if let Some(username) = req.username.as_deref() {
        crate::security::display_name::check_len(username, 255, "username")
            .map_err(AppError::UnprocessableEntity)?;
    }
    if let Some(company) = req.company.as_deref() {
        crate::security::display_name::check_len(company, 255, "company")
            .map_err(AppError::UnprocessableEntity)?;
    }

    sqlx::query("UPDATE users SET name = COALESCE($1, name), username = COALESCE($2, username), company = COALESCE($3, company), updated_at = NOW() WHERE id::text = $4")
        .bind(req.name.as_deref().map(str::trim))
        .bind(req.username.as_deref().map(str::trim))
        .bind(req.company.as_deref().map(str::trim))
        .bind(&auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update profile: {e}")))?;

    Ok(Json(json!({"status": "ok"})))
}

// The image capability itself — the 2 MB cap, the magic-byte sniff, the multipart read and the
// stored-bytes response — lives in `crate::image_store` (kanban t_c06a32eb), the ONE
// accept/store/serve path, shared with the tenant email logo. This handler keeps only what is
// specific to a PROFILE PICTURE: whose picture it is, which table holds it, and the version-stamped
// URL written onto `users.avatar_url`.

/// `POST /api/v1/auth/avatar` — store the caller's own profile picture and return its URL.
///
/// Storage decision (kanban t_ff948669). The fleet's existing upload shape — IncentiveSwift's
/// `upload_file` — writes the file into a served webroot and stores the resulting URL. This app is
/// a bind-mounted container that exposes ONLY its release binary and `migrations/`: a file written
/// at run time lives inside the container and dies on the next `docker restart`, and no host webroot
/// could serve it either. The image is therefore held in `user_avatars` (one row per user, migration
/// 098) and streamed back by [`get_avatar`]. The multipart read, the size cap and the magic-byte
/// sniff are `crate::image_store`'s, shared with the tenant email logo (kanban t_c06a32eb).
pub async fn upload_avatar(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    request: Request,
) -> AppResult<Json<serde_json::Value>> {
    let user_id = Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    // The ONE shared image path (crate::image_store): a multipart form OR a raw image body, the
    // 2 MB cap, and the magic-byte sniff to PNG / JPEG / GIF / WebP.
    let (content_type, bytes) =
        crate::image_store::read_request_image(&state, &headers, request).await?;

    sqlx::query(
        r#"INSERT INTO user_avatars (user_id, content_type, bytes, updated_at, tenant_id)
           VALUES ($1, $2, $3, NOW(), (SELECT tenant_id FROM users WHERE id = $1))
           ON CONFLICT (user_id) DO UPDATE
             SET content_type = EXCLUDED.content_type,
                 bytes = EXCLUDED.bytes,
                 updated_at = NOW()"#,
    )
    .bind(user_id)
    .bind(content_type)
    .bind(&bytes)
    .execute(&state.pool)
    .await?;

    // A version stamp in the URL: the bytes behind an avatar change while the path stays the same,
    // and both the browser and the CDN cache by URL.
    let avatar_url = format!("/api/v1/auth/avatar/{user_id}?v={}", Utc::now().timestamp());
    sqlx::query("UPDATE users SET avatar_url = $1, updated_at = NOW() WHERE id = $2")
        .bind(&avatar_url)
        .bind(user_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({ "status": "ok", "avatar_url": avatar_url })))
}

/// `GET /api/v1/auth/avatar/:user_id` — stream a stored profile picture back.
///
/// Deliberately reachable with NO credential (see `auth::route_policy::PUBLIC_ROUTES`): an HTML
/// `<img src>` cannot carry the bearer token, and a profile picture is not a secret. The route can
/// only ever return the image one user uploaded — the id is an unguessable uuid, the stored
/// `content_type` was sniffed from the bytes at upload time, and a user with no picture answers 404
/// so the console falls back to its initial-letter placeholder.
pub async fn get_avatar(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
) -> AppResult<Response> {
    let uid = Uuid::parse_str(&user_id)
        .map_err(|_| AppError::NotFound("No such profile picture".into()))?;

    let row: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT content_type, bytes FROM user_avatars WHERE user_id = $1")
            .bind(uid)
            .fetch_optional(&state.pool)
            .await?;

    let (content_type, bytes) =
        row.ok_or_else(|| AppError::NotFound("No such profile picture".into()))?;

    // The shared response arm (crate::image_store): the sniffed type pinned, `nosniff`, and
    // caching that never invites a shared cache to keep one customer's picture.
    crate::image_store::image_response(content_type, bytes)
}

/// `DELETE /api/v1/auth/avatar` — remove the caller's OWN profile picture.
///
/// The upload twin only ever REPLACES the row (`ON CONFLICT (user_id) DO UPDATE`), so before this
/// route existed a picture could be swapped for another one but never taken down: an operator who
/// wanted their initials back had no way to ask, and the console could only offer "Upload picture".
/// The email-branding logo has had its own DELETE since it shipped, so this closes the same gap on
/// the profile.
///
/// It writes the SESSION's own user — there is no path id to spoof, the same rule `upload_avatar`
/// follows — and it is idempotent: `removed` reports whether a row was actually there, so calling it
/// on an account with no picture answers 200 rather than inventing a 404 for a state that is already
/// what the caller asked for. `avatar_url` comes back empty so the caller can repaint from the
/// response instead of re-reading `/auth/me`.
///
/// TWO rows carry the picture and both must be cleared in one transaction: the BYTES in
/// `user_avatars` (what `get_avatar` streams) and the POINTER on `users.avatar_url` (what `/auth/me`
/// hands the console, and what the profile screen keys the "Remove picture" control off). The upload
/// writes both; a delete that only removed the bytes left `/auth/me` still returning the URL, so the
/// console kept painting a picture that 404s — measured live before this transaction was added.
pub async fn delete_avatar(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let user_id = Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    let mut tx = state.pool.begin().await?;
    let removed = sqlx::query("DELETE FROM user_avatars WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    sqlx::query("UPDATE users SET avatar_url = NULL, updated_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(
        json!({"status": "ok", "removed": removed, "avatar_url": ""}),
    ))
}

/// Mint a session for the account that JUST moved its own `sessions_valid_from` line.
///
/// The boundary rule is `iat < valid_from` (src/auth/global_auth.rs::session_predates_password_change),
/// so a token whose `iat` EQUALS the line the account just wrote is a live session, while every
/// token minted before it is dead. Writing the line from `issued_at` (rather than the database's own
/// `NOW()`) and stamping the token with the same reading removes any dependence on the two clocks
/// agreeing, which is what makes "the tab you are using stays signed in" true rather than lucky.
///
/// The row is RE-READ rather than reusing the caller's claims: a token re-minted from a stale claim
/// would re-bless a role or tenant that has since been narrowed.
pub(crate) async fn reissue_session(
    state: &AppState,
    user_id: Uuid,
    issued_at: i64,
    // The provenance of the credential that asked for the re-mint (2026-11-24). A durable API key
    // must not come back as a person's session token: the erasure door refuses a key, and a
    // re-minted JWT that forgot where it came from would walk straight through that door.
    via_api_key: bool,
) -> AppResult<String> {
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::Unauthorized("User not found".into()))?;

    let claims = Claims {
        sub: user.id.to_string(),
        tenant_id: user.tenant_id.to_string(),
        email: user.email.clone(),
        role: user.role.clone(),
        exp: issued_at as usize + 86400 * 30,
        iat: issued_at as usize,
        aud: Some("funnelswift-api".to_string()),
        iss: Some("funnelswift".to_string()),
        impersonating: None,
        wsid: None,
        // Carried over, never reset: a key stays a key across a re-mint.
        via_api_key,
        // A re-mint by this app is still an issued session (kanban t_a14ad547).
        origin: Some(if via_api_key { "api_key" } else { "reissue" }.to_string()),
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))
}

pub async fn change_password(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<ChangePasswordRequest>,
) -> AppResult<Json<serde_json::Value>> {
    if req.new_password.len() < 8 {
        return Err(AppError::BadRequest(
            "New password must be at least 8 characters".into(),
        ));
    }

    let user_id = uuid::Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::Unauthorized("User not found".into()))?;

    // Verify current password
    use argon2::{Argon2, PasswordHash, PasswordVerifier};
    // A corrupt stored hash cannot verify ANY current password, so this is the ordinary
    // "current password is incorrect" refusal — never a 500 naming the internal reason.
    let parsed_hash = PasswordHash::new(&user.password_hash)
        .map_err(|_| AppError::Unauthorized("Current password is incorrect".into()))?;
    Argon2::default()
        .verify_password(req.current_password.as_bytes(), &parsed_hash)
        .map_err(|_| AppError::Unauthorized("Current password is incorrect".into()))?;

    // Hash new password
    use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let new_hash = argon2
        .hash_password(req.new_password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?
        .to_string();

    // SESSION REVOCATION (kanban t_80787a0f): a password change also ends every JWT minted
    // BEFORE it (`users.sessions_valid_from`), refused at the boundary read. Measured before this:
    // the same token kept answering 200 afterwards.
    //
    // AND THE CALLER'S OWN TAB KEEPS WORKING (measured live 2026-11-06). That revocation also
    // killed the session doing the change: this route answered 200 and the very next call with the
    // same bearer — `/auth/me`, `/leads` — answered 401 "This session is no longer valid. Please
    // sign in again.", so a customer who changed their password was thrown back to the sign-in
    // screen mid-task. The boundary deliberately allows a session minted in the SAME second as the
    // line (`iat < valid_from`), which is exactly why `logout_all` below re-mints; this route now
    // does the same from ONE clock reading (`to_timestamp($3)` == the token's `iat`), and returns
    // the token so the console can adopt it. IncentiveSwift, WorkflowSwift and missedcallrespondr
    // shipped this fix earlier; FunnelSwift was the odd one out.
    let issued_at = Utc::now().timestamp();
    sqlx::query(
        "UPDATE users SET password_hash = $1, sessions_valid_from = to_timestamp($3), \
                updated_at = NOW() \
           WHERE id = $2",
    )
    .bind(&new_hash)
    .bind(user.id)
    .bind(issued_at as f64)
    .execute(&state.pool)
    .await?;

    let token = reissue_session(&state, user.id, issued_at, auth.via_api_key).await?;

    Ok(Json(serde_json::json!({
        "message": "Password updated successfully",
        "token": token,
    })))
}

/// `POST /api/v1/auth/close-account` body — the owner's own decision to close their account.
#[derive(Debug, Deserialize)]
pub struct CloseAccountRequest {
    pub password: String,
    /// The word the console asks them to type. Judged HERE as well as in the browser, so a bare API
    /// call cannot close an account with one careless request.
    pub confirm: String,
}

/// `POST /api/v1/auth/close-account` — the signed-in owner closes their own account (2026-11-13).
///
/// Ported from IncentiveSwift, where a customer could already do this. Until now the only way out of
/// this app was asking support to DELETE the user row, and every foreign key from `users` to a
/// workspace's campaigns, leads and events CASCADEs — so a privacy request would have destroyed the
/// business's history as a side effect. A closure is therefore a STATE, never a delete:
///
///   * `closed_at` records the decision (migration 132), so the operator still sees the workspace,
///     its leads and its figures;
///   * `sessions_valid_from` is bumped in the SAME statement, so every token minted before the
///     closure is refused at its next request;
///   * every live API key for the workspace is revoked, because those are durable credentials that
///     the session line does not cover;
///   * `login`, `forgot_password` and `reset_password` refuse a closed account by name, so nothing
///     reopens it by accident.
///
/// The password is re-verified here exactly as a password change does: the bearer token proves who
/// is asking, but only the password proves the person holding the session is the owner.
/// Idempotent: closing an already-closed account answers the same `account_closed`.
pub async fn close_account(
    auth: AuthUser,
    State(state): State<AppState>,
    body: Result<Json<CloseAccountRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<Json<serde_json::Value>> {
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    if !req.confirm.trim().eq_ignore_ascii_case("CLOSE") {
        return Err(AppError::BadRequest(
            "Type CLOSE to confirm closing the account".into(),
        ));
    }

    let user_id = uuid::Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    if let Some(closed_at) = user.closed_at {
        return Ok(Json(json!({
            "status": "account_closed",
            "closed_at": closed_at,
        })));
    }

    // A platform operator account closes workspaces; it is not a customer, and losing it from a
    // dashboard button would take the console away from the person who runs the install.
    if user.role == "admin" || user.role == "super_admin" {
        return Err(AppError::Forbidden(
            "A platform operator account cannot be closed from this screen.".into(),
        ));
    }

    // A stored hash that is not a usable PHC string can verify no password at all: that is the
    // ordinary refusal, never a 500 naming the internal reason (same rule as `change_password`).
    let parsed_hash = PasswordHash::new(&user.password_hash)
        .map_err(|_| AppError::Unauthorized("Your password is incorrect".into()))?;
    Argon2::default()
        .verify_password(req.password.as_bytes(), &parsed_hash)
        .map_err(|_| AppError::Unauthorized("Your password is incorrect".into()))?;

    // ONE statement records the decision and moves the session line, so an account can never be
    // recorded closed while a token minted a moment earlier still works.
    //
    // The line is pushed ONE SECOND past the current second on purpose (kanban t_a7117d0c). The
    // boundary floors `sessions_valid_from` to a whole second and deliberately ALLOWS a credential
    // whose `iat` EQUALS it — that generosity keeps the tab that changed its own password signed
    // in, but on a CLOSURE it is a hole: a token minted in the same second as the close survived
    // it. Measured live 2026-11-13 BEFORE this fix (probe-closeacct-sec-fun-*): the close answered
    // 200, the row carried `sessions_valid_from` floored to the same second as the token's `iat`,
    // and that bearer still read `/api/v1/auth/me` 200. Nothing can be minted in the future and a
    // closed account cannot sign in at all, so moving the line forward a second revokes every
    // token in existence without a live session being handed a fresh one — the console drops its
    // own token and leaves for the sign-in screen.
    let closed_at: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "UPDATE users SET closed_at = NOW(), \
                sessions_valid_from = date_trunc('second', NOW()) + interval '1 second', \
                updated_at = NOW() \
          WHERE id = $1 AND closed_at IS NULL \
      RETURNING closed_at",
    )
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;
    // A second close racing this one changed no row; answer from the row that won.
    let closed_at = match closed_at {
        Some(t) => t,
        None => {
            sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
                "SELECT closed_at FROM users WHERE id = $1 AND closed_at IS NOT NULL",
            )
            .bind(user.id)
            .fetch_one(&state.pool)
            .await?
        }
    };

    // Durable credentials are NOT covered by the session line, so they are retired explicitly.
    // Best-effort by design: the closure above is already committed, and a customer's right to
    // close outranks an audit detail — a failure is logged, never turned into a failed close.
    match sqlx::query(
        "UPDATE api_keys SET revoked_at = NOW() WHERE tenant_id = $1 AND revoked_at IS NULL",
    )
    .bind(user.tenant_id)
    .execute(&state.pool)
    .await
    {
        Ok(r) => tracing::info!(
            user = %user.id,
            tenant = %user.tenant_id,
            revoked = r.rows_affected(),
            "account closed: session line moved and live API keys revoked"
        ),
        Err(e) => tracing::error!(
            error = %e,
            user = %user.id,
            tenant = %user.tenant_id,
            "account closed: the account is closed and its sessions are dead, but its API keys could \
             not be revoked"
        ),
    }

    // TELL SOMEONE (2026-11-16). A closure used to be silent in both directions: the owner got no
    // record of the decision, and the operator — whose business just lost a customer — was never
    // told, so a cancellation was indistinguishable from a quiet week. Both mails are best effort:
    // the closure above is already committed, and a mail failure must never turn it into an error.
    // The workspace name is read once, for both messages and nothing else.
    let customer_name = user.name.trim().to_string();
    let workspace: String = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(NULLIF(btrim(name), ''), '') FROM tenants WHERE id = $1",
    )
    .bind(user.tenant_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_default();
    if let Err(e) = crate::email::send_account_closed_confirmation(
        &state.pool,
        user.tenant_id,
        &user.email,
        &customer_name,
        &workspace,
    )
    .await
    {
        tracing::warn!(
            error = %e,
            user = %user.id,
            "account closed: the closure is recorded, but its confirmation mail did not go"
        );
    }
    if let Err(e) = crate::email::send_account_closed_operator_alert(
        &state.pool,
        &customer_name,
        &user.email,
        &workspace,
    )
    .await
    {
        tracing::warn!(
            error = %e,
            user = %user.id,
            "account closed: the closure is recorded, but the operator alert did not go"
        );
    }

    Ok(Json(json!({
        "status": "account_closed",
        "closed_at": closed_at,
        "message": "Your account is closed. Every session and API key on it has been ended.",
    })))
}

/// `POST /api/v1/auth/erase-data` body — the owner's own decision to destroy the workspace's data.
#[derive(Debug, Deserialize)]
pub struct EraseDataRequest {
    pub password: String,
    /// The literal word `DELETE`, judged HERE as well as in the browser (fleet standard §7): a
    /// bare POST that skips the dialog cannot skip the word.
    pub confirm: String,
}

/// `POST /api/v1/auth/erase-data` — the signed-in OWNER destroys this workspace's data
/// (2026-11-24, fleet standard §3-§7).
///
/// This is the other half of the exit door. `close_account` (migration 132) ends access and KEEPS
/// every row on purpose, so until now a customer's "delete my data" ask had to be done by hand in
/// Postgres. The standard makes it a product feature, with four locks that are all enforced here and
/// none of them in the browser:
///
///   * SESSION, never a key — `HUMAN_ONLY_ROUTES` refuses a durable API key at the boundary, and
///     `AuthUser::via_api_key` refuses it again below, so no agent holding a customer's key (the
///     fleet MCP server's normal credential) can destroy anything.
///   * The PASSWORD is re-verified exactly as a closure does: the token proves who is asking, the
///     password proves the person holding the session is the owner.
///   * The typed word `DELETE`, judged server-side.
///   * OWNER only — the workspace's creator / appointed `company_admin`
///     (`team_handler::is_workspace_owner`), so a teammate cannot wipe the company they work for.
///
/// And four accounts it refuses outright: a platform operator (`admin`/`super_admin`), an
/// impersonation session, the fleet's system tenant, and anything the portfolio registry owns
/// (David's own companies are kept by rule).
///
/// The purge itself is `funnelswift_erase_tenant` (migration 141), inside ONE transaction: billing
/// documents in `invoices` are DETACHED and kept (tax law), every other tenant row is deleted, the
/// tenant row goes last, and the function REFUSES to report success while any row still names the
/// workspace. Sessions and API keys need no separate step — their rows are part of the purge — but
/// the response says so, because the caller's own token is dead the moment this commits.
pub async fn erase_data(
    auth: AuthUser,
    State(state): State<AppState>,
    body: Result<Json<EraseDataRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<Json<serde_json::Value>> {
    // Defence in depth: the boundary already refuses a key on this route.
    if auth.via_api_key {
        return Err(AppError::Unauthorized(
            "This action needs a signed-in person. An API key cannot delete an account.".into(),
        ));
    }
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    if !req.confirm.trim().eq_ignore_ascii_case("DELETE") {
        return Err(AppError::BadRequest(
            "Type DELETE to confirm deleting the workspace and its data".into(),
        ));
    }

    let user_id = uuid::Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;
    let tenant_id = uuid::Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Unauthorized("Invalid tenant in token".into()))?;

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    // §3.6 — a platform operator account is not a customer, and the operator console must never be
    // able to destroy an install from a dashboard button.
    if user.role == "admin" || user.role == "super_admin" {
        return Err(AppError::Forbidden(
            "A platform operator account cannot be erased from this screen.".into(),
        ));
    }
    // An impersonation session is an OPERATOR wearing a customer's identity: it may look, never
    // destroy. (The operator's own account is refused above; this closes the other direction.)
    if auth.impersonating.is_some() {
        return Err(AppError::Forbidden(
            "An impersonation session cannot delete a customer's data.".into(),
        ));
    }

    // The fleet's system tenant and David's own portfolio companies are kept by rule.
    let (name, email, slug): (String, String, String) = sqlx::query_as(
        "SELECT COALESCE(name, ''), COALESCE(email, ''), COALESCE(slug, '') \
           FROM tenants WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Workspace not found".into()))?;
    if tenant_id == crate::system_tenant::system_tenant_id() {
        return Err(AppError::Forbidden(
            "This workspace belongs to the platform and cannot be deleted here.".into(),
        ));
    }
    if let Some(hit) = crate::handlers::tenant_handler::fixture_slug_hit(&slug) {
        return Err(AppError::Forbidden(format!(
            "This workspace is a fleet fixture and cannot be deleted here ({hit})."
        )));
    }
    if let Some(hit) =
        crate::handlers::tenant_handler::portfolio_hit(&state.pool, tenant_id, &name, &email, &slug)
            .await?
    {
        return Err(AppError::Forbidden(format!(
            "This workspace belongs to the platform owner's portfolio and cannot be deleted here ({hit})."
        )));
    }

    // OWNER only. The creator is the OLDEST active person in the tenant (`team_handler`), or an
    // appointed `company_admin`; a teammate cannot wipe the company they work for.
    if !crate::handlers::team_handler::is_workspace_owner(&state, &auth, tenant_id).await? {
        return Err(AppError::Forbidden(
            "Only the workspace owner can delete this workspace's data.".into(),
        ));
    }

    // A stored hash that is not a usable PHC string can verify no password at all: the ordinary
    // refusal, never a 500 naming the internal reason (same rule as `close_account`).
    let parsed_hash = PasswordHash::new(&user.password_hash)
        .map_err(|_| AppError::Unauthorized("Your password is incorrect".into()))?;
    Argon2::default()
        .verify_password(req.password.as_bytes(), &parsed_hash)
        .map_err(|_| AppError::Unauthorized("Your password is incorrect".into()))?;

    // ONE transaction: the purge, the kept-invoice detach and the audit row commit together or not
    // at all. `funnelswift_erase_tenant` raises rather than returning a partial result.
    //
    // SERVICE SCOPE (kanban t_d7a3b27f): the function detaches the kept invoices
    // (`invoices.tenant_id = NULL`), and a tenant-scoped WITH CHECK refuses an UPDATE that leaves
    // the caller's tenant. Everything that AUTHORISES the purge (password re-check, owner check,
    // platform/portfolio/fixture refusals) has already run above, in the caller's tenant scope.
    let outcome: serde_json::Value = crate::db::service_scope(async {
        let mut tx = state.pool.begin().await?;
        let outcome: serde_json::Value =
            sqlx::query_scalar("SELECT funnelswift_erase_tenant($1, $2)")
                .bind(tenant_id)
                .bind(user.id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        tenant = %tenant_id,
                        user = %user.id,
                        "erasure FAILED and was rolled back — nothing was deleted"
                    );
                    AppError::Internal(
                    "The workspace could not be erased, so nothing was deleted. Please try again."
                        .into(),
                )
                })?;
        tx.commit().await?;
        Ok::<serde_json::Value, AppError>(outcome)
    })
    .await?;

    tracing::info!(
        tenant = %tenant_id,
        user = %user.id,
        rows = outcome.get("rows_deleted").and_then(|v| v.as_i64()).unwrap_or(-1),
        invoices = outcome.get("invoices_retained").and_then(|v| v.as_i64()).unwrap_or(-1),
        "workspace ERASED at the owner's request: tenant rows deleted, invoices retained"
    );

    let rows = outcome.get("rows_deleted").cloned().unwrap_or(json!(0));
    let invoices = outcome
        .get("invoices_retained")
        .cloned()
        .unwrap_or(json!(0));
    Ok(Json(json!({
        "status": "erased",
        "rows_deleted": rows,
        "invoices_retained": invoices,
        "erased_at": Utc::now(),
        "message": "Your workspace and its data have been deleted. Invoices have been kept for tax \
                    records. Every session and API key on this account no longer works.",
    })))
}

/// The 429 for a RESET door: same shape as the sign-in refusal (status 429, `Retry-After`, the
/// minutes remaining in the body), with a sentence that fits the door. Telling someone on the
/// reset screen to "reset your password" would name the flow they are already in, so the sentence
/// stops at the wait — the cause ("too many attempts") and the cure (wait) are still both named.
fn reset_rate_limited(wait_secs: u64) -> AppError {
    let minutes = (wait_secs.div_ceil(60)).max(1);
    AppError::TooManyRequests {
        retry_after_secs: wait_secs,
        message: format!(
            "Too many attempts. Try again in {minutes} minute{}.",
            if minutes == 1 { "" } else { "s" }
        ),
    }
}

pub async fn forgot_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<ForgotPasswordRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<Json<serde_json::Value>> {
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    // ── RESET IS NOT A SIGN-IN BYPASS (David, 2026-12-06, item 6 of the standard) ──────────────
    // This door carries the same per-account + per-address pair in its OWN buckets, so hammering it
    // never clears a sign-in lock (different namespace), and an attacker cannot use it as an
    // unlimited mail cannon or as a way to keep trying addresses after sign-in refused them.
    let ip = crate::login_throttle::client_identity(&headers);
    let account_key =
        crate::login_throttle::account_key(crate::login_throttle::ACTION_FORGOT, &req.email);
    let ip_key = crate::login_throttle::ip_key(crate::login_throttle::ACTION_FORGOT, &ip);
    if let Err(wait) =
        crate::login_throttle::check_all(&state.login_throttle, &[&account_key, &ip_key])
    {
        tracing::warn!(ip, wait, "forgot-password refused: lockout in force");
        return Err(reset_rate_limited(wait));
    }
    // Every request through this door spends one attempt of both buckets, counted BEFORE the
    // lookup and whether or not the address exists: this door SENDS mail, so a request is the
    // abuse, and an existence-dependent counter would make the 429 an account oracle.
    crate::login_throttle::count_failure(
        &state.login_throttle,
        &state.pool,
        crate::login_throttle::ACTION_FORGOT,
        Some(&account_key),
        &ip_key,
        Some(&req.email),
        &ip,
    )
    .await;

    if let Some(user) = sqlx::query_as::<_, User>(
        "SELECT * FROM users WHERE lower(email) = $1 AND is_active = true",
    )
    .bind(crate::security::email_addr::lookup_key(&req.email))
    .fetch_optional(&state.pool)
    .await?
    {
        // tenants.status enforcement, part 2 of 4 (kanban t_af890bbf): a retired workspace cannot
        // obtain NEW credentials either. The response body below is byte-identical to the one at
        // the end of this function, so this adds no account-existence signal — the mail just is
        // not sent, and the user learns the workspace is retired at login.
        if !crate::handlers::tenant_handler::workspace_access_allowed(
            &state.pool,
            user.tenant_id,
            &user.role,
        )
        .await?
        {
            return Ok(Json(serde_json::json!({
                "message": "If the email exists, a password reset link has been sent"
            })));
        }

        // A CLOSED account must not receive a reset link (2026-11-13, migration 132): a reset would
        // mint a fresh credential on an account its owner closed, which is exactly the "reopen it by
        // accident" path the close handler is meant to shut. The body is byte-identical to the one
        // at the end of this function, so this adds no account-existence signal.
        if user.closed_at.is_some() {
            return Ok(Json(serde_json::json!({
                "message": "If the email exists, a password reset link has been sent"
            })));
        }

        let token = uuid::Uuid::new_v4().to_string();
        let expires_at = chrono::Utc::now() + chrono::Duration::hours(1);

        sqlx::query("UPDATE password_resets SET used = true WHERE user_id = $1 AND used = false")
            .bind(user.id)
            .execute(&state.pool)
            .await
            .ok();

        // The row holds the DIGEST, never the mailed value (2026-11-19): a DB read must not be a
        // replayable login. The link below keeps `token` as issued.
        sqlx::query("INSERT INTO password_resets (tenant_id, user_id, token, expires_at) VALUES ((SELECT tenant_id FROM users WHERE id = $1), $1, $2, $3)")
            .bind(user.id)
            .bind(crate::security::reset_token::hash(&token))
            .bind(expires_at)
            .execute(&state.pool)
            .await?;

        // A reserved / harness destination can only bounce (kanban t_e4d94bd9): Mailgun counts the
        // bounce against the sending domain's reputation, and the fleet's own probes call THIS route
        // with addresses like `probe-prof-…@example.invalid`. Withhold exactly what the signup path
        // withholds — the reset row is still written, only the mail that cannot arrive is skipped. A
        // real customer's address is unaffected.
        match crate::security::probe_addr::harness_domain(&user.email) {
            Some(domain) => {
                tracing::info!(
                    email = %user.email,
                    domain = %domain,
                    "forgot-password: reset email SUPPRESSED — reserved/harness address; a send could only bounce"
                );
                // Record the withheld attempt: without it the operator's "last email" line kept
                // showing an earlier, unrelated send, which reads as "the reset went out".
                crate::email::record_withheld(
                    &state.pool,
                    "password reset email",
                    &user.email,
                    &format!("'{domain}' is a fleet-harness / reserved address"),
                )
                .await;
            }
            None => {
                match send_reset_email(&state.pool, user.tenant_id, &user.email, &token, &user.name)
                    .await
                {
                    Ok(_) => tracing::info!("Password reset email sent to {}", user.email),
                    Err(e) => tracing::error!(
                        "Failed to send password reset email to {}: {}",
                        user.email,
                        e
                    ),
                }
            }
        }
        // Send password reset email via SMTP
    }

    Ok(Json(
        serde_json::json!({"message": "If the email exists, a password reset link has been sent"}),
    ))
}

pub async fn reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<ResetPasswordRequest>, axum::extract::rejection::JsonRejection>,
) -> AppResult<Json<serde_json::Value>> {
    let Json(req) = body.map_err(crate::error::json_rejection)?;
    // The same per-address lockout as sign-in, in this door's own bucket (item 6 of the standard).
    // Checked before the token lookup so a hammered door is refused even when the token is junk.
    let ip = crate::login_throttle::client_identity(&headers);
    let ip_key = crate::login_throttle::ip_key(crate::login_throttle::ACTION_RESET, &ip);
    if let Err(wait) = crate::login_throttle::check_all(&state.login_throttle, &[&ip_key]) {
        tracing::warn!(ip, wait, "reset-password refused: lockout in force");
        return Err(reset_rate_limited(wait));
    }
    if req.new_password.len() < 8 {
        crate::login_throttle::count_failure(
            &state.login_throttle,
            &state.pool,
            crate::login_throttle::ACTION_RESET,
            None,
            &ip_key,
            None,
            &ip,
        )
        .await;
        return Err(AppError::BadRequest(
            "New password must be at least 8 characters".into(),
        ));
    }

    let reset = sqlx::query(
        "SELECT id, user_id, expires_at FROM password_resets WHERE token = $1 AND used = false AND expires_at > NOW()",
    )
    // The column holds the digest (2026-11-19), so the presented value is hashed before the
    // lookup: the mailed raw token still matches, a stolen DB row does not.
    .bind(crate::security::reset_token::hash(&req.token))
    .fetch_optional(&state.pool)
    .await?;
    let Some(reset) = reset else {
        // An unusable token is a failed attempt on this door. The account is not known (the token
        // resolves to nothing), so only the address bucket can be spent — which is exactly the
        // bypass-proof arm for someone cycling junk tokens.
        crate::login_throttle::count_failure(
            &state.login_throttle,
            &state.pool,
            crate::login_throttle::ACTION_RESET,
            None,
            &ip_key,
            None,
            &ip,
        )
        .await;
        return Err(AppError::BadRequest(
            "Invalid or expired reset token".into(),
        ));
    };

    use sqlx::Row;
    let reset_id: uuid::Uuid = reset.get("id");
    let user_id: uuid::Uuid = reset.get("user_id");

    // tenants.status enforcement, part 3 of 4 (kanban t_af890bbf): completing a reset would write
    // a new credential into a retired workspace. Refused BEFORE the UPDATE below, so the one-shot
    // token is not consumed by a refusal.
    let owner = sqlx::query_as::<
        _,
        (
            uuid::Uuid,
            String,
            Option<chrono::DateTime<chrono::Utc>>,
            String,
        ),
    >("SELECT tenant_id, role, closed_at, email FROM users WHERE id = $1")
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::BadRequest("Invalid or expired reset token".into()))?;
    // The ACCOUNT half of item 6, now that the token has resolved to a person: a key that keeps
    // presenting tokens for one account, or keeps choosing a refused password, is locked here.
    let account_key =
        crate::login_throttle::account_key(crate::login_throttle::ACTION_RESET, &owner.3);
    if let Err(wait) = crate::login_throttle::check_all(&state.login_throttle, &[&account_key]) {
        tracing::warn!(ip, wait, "reset-password refused: account lockout in force");
        return Err(reset_rate_limited(wait));
    }
    if !crate::handlers::tenant_handler::workspace_access_allowed(&state.pool, owner.0, &owner.1)
        .await?
    {
        return Err(AppError::Forbidden(
            crate::auth::global_auth::WORKSPACE_INACTIVE.into(),
        ));
    }
    // A CLOSED account (2026-11-13, migration 132): a reset token minted BEFORE the closure could
    // otherwise write a fresh password into a closed account. Refused before the UPDATE below, so
    // the one-shot token is not consumed by a refusal — the same rule the workspace check follows.
    if owner.2.is_some() {
        return Err(AppError::Forbidden(
            "This account was closed, so its password cannot be reset. Contact support if you want it \
             reopened."
                .into(),
        ));
    }

    // Hash new password
    use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let new_hash = argon2
        .hash_password(req.new_password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {e}")))?;

    // SESSION REVOCATION (kanban t_80787a0f): a password change also ends every JWT minted
    // BEFORE it (`users.sessions_valid_from`), refused at the boundary read. Measured before this:
    // the same token kept answering 200 afterwards.
    sqlx::query(
        "UPDATE users SET password_hash = $1, sessions_valid_from = NOW(), updated_at = NOW() \
           WHERE id = $2",
    )
    .bind(new_hash.to_string())
    .bind(user_id)
    .execute(&state.pool)
    .await?;

    sqlx::query("UPDATE password_resets SET used = true WHERE id = $1")
        .bind(reset_id)
        .execute(&state.pool)
        .await?;

    // A completed reset proves control of the mailbox, so the account's SIGN-IN lock is cleared
    // (item 6 of the standard: a completed reset via a valid emailed token MAY clear it) along
    // with this door's own account bucket. Its owner can sign in at once with the password they
    // just chose. The ADDRESS buckets are left to decay — an IP is not proof of a person.
    state
        .login_throttle
        .clear(&crate::login_throttle::account_key(
            crate::login_throttle::ACTION_LOGIN,
            &owner.3,
        ));
    state.login_throttle.clear(&account_key);

    Ok(Json(
        serde_json::json!({"message": "Password has been reset successfully"}),
    ))
}

pub async fn get_usage(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: uuid::Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let usage = features::get_usage_json(&state, tenant_id).await;
    Ok(Json(usage))
}

// ── CHANGE OF SIGN-IN ADDRESS (cron 2026-10-18) ────────────────────────────────────────────────
//
// The profile screen told the customer "Your sign-in address cannot be changed here" and no route
// anywhere in the app could change `users.email`. Signup collects NAME + EMAIL only, so ONE typo
// produced an account that could never receive another message from us, with no way out.
//
// The change is PROVEN, not merely requested: the link goes to the NEW address, and only that
// mailbox can complete it. `users.email` moves at confirmation time, never at request time — so a
// mistyped new address cannot lock the customer out of their own account.
//
// A reserved/harness address (example.invalid and friends) is WITHHELD at source, exactly like
// signup and password reset: the pending row is still written so the flow stays exercisable, but no
// provider request is made and the panel records a `withheld` non-send.

#[derive(Debug, Deserialize)]
pub struct RequestEmailChangeRequest {
    pub new_email: String,
}

#[derive(Debug, Deserialize)]
pub struct ConfirmEmailChangeRequest {
    pub token: String,
}

pub async fn request_email_change(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<RequestEmailChangeRequest>,
) -> AppResult<Json<serde_json::Value>> {
    // Same single validator every other writer of `users.email` uses.
    let new_email = crate::security::email_addr::normalize(&req.new_email)
        .map_err(AppError::UnprocessableEntity)?;
    let user_id = Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let current = sqlx::query_as::<_, (String, String)>(
        "SELECT email, name FROM users WHERE id = $1 AND is_active = true",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::Unauthorized("User not found".into()))?;

    if current.0.eq_ignore_ascii_case(&new_email) {
        return Err(AppError::BadRequest(
            "That is already your sign-in address".into(),
        ));
    }

    // Uniqueness is checked here so a clash reads as a sentence, not a 500 from the column.
    let taken: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE lower(email) = $1 AND is_active = true AND id <> $2",
    )
    .bind(&new_email)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    if taken.is_some() {
        return Err(AppError::Conflict(
            "That address is already used by another account".into(),
        ));
    }

    // NOTHING IS WRITTEN FOR AN ADDRESS THAT CANNOT BE MAILED (measured live 2026-10-26).
    // This handler used to insert the pending row FIRST and notice the reserved/harness class
    // afterwards, so a reserved address (a probe, or a typo into `example.invalid`) RETIRED the
    // customer's genuine pending change (`used = true`) and left a live, 2-hour row nobody could
    // ever confirm — while the response said "Nothing has been changed". The sentence was right
    // and the code was wrong. Check the address BEFORE the retire/insert: same answer, no writes,
    // and the real request the customer already had stays confirmable.
    if let Some(domain) = crate::security::probe_addr::harness_domain(&new_email) {
        tracing::info!(
            email = %new_email,
            domain = %domain,
            "email-change: reserved/harness address refused before any write; nothing sent, nothing stored"
        );
        crate::email::record_withheld(
            &state.pool,
            "sign-in address change",
            &new_email,
            &format!("'{domain}' is a fleet-harness / reserved address"),
        )
        .await;
        return Ok(Json(json!({
            "status": "pending",
            "delivered": false,
            "new_email": new_email,
            "message": "This address is a reserved test address, so no mail was sent. Nothing has been changed."
        })));
    }

    let token = Uuid::new_v4().to_string();
    let expires_at = Utc::now() + chrono::Duration::hours(2);

    // One live request per user: retire the previous one before inserting.
    sqlx::query("UPDATE email_changes SET used = true WHERE user_id = $1 AND used = false")
        .bind(user_id)
        .execute(&state.pool)
        .await
        .ok();

    sqlx::query(
        "INSERT INTO email_changes (tenant_id, user_id, new_email, token, expires_at) VALUES ((SELECT tenant_id FROM users WHERE id = $1), $1, $2, $3, $4)",
    )
    .bind(user_id)
    .bind(&new_email)
    .bind(&token)
    .bind(expires_at)
    .execute(&state.pool)
    .await?;

    let link = format!("https://app.funnelswift.net/confirm-email-change.html?token={token}");

    // Every recipient that reaches this point is a real address: the reserved/harness class was
    // refused ABOVE, before the pending row existed, so this is the only send path left.
    {
        let mut vars: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        vars.insert("name", current.1.as_str());
        vars.insert("new_email", new_email.as_str());
        vars.insert("link", link.as_str());
        vars.insert("token", token.as_str());
        if let Err(e) = crate::email::send_template_email_for_tenant(
            &state.pool,
            tenant_id,
            tenant_id,
            &new_email,
            "email_change",
            &vars,
        )
        .await
        {
            tracing::error!(
                "Failed to send sign-in address confirmation to {}: {}",
                new_email,
                e
            );
            // No link reached the customer, so the pending row must not look usable.
            sqlx::query("UPDATE email_changes SET used = true WHERE token = $1")
                .bind(&token)
                .execute(&state.pool)
                .await
                .ok();
            return Err(AppError::UpstreamRefused(
                "We could not send the confirmation link, so nothing was changed. Try again in a moment."
                    .into(),
            ));
        }
    }

    Ok(Json(json!({
        "status": "pending",
        "delivered": true,
        "new_email": new_email,
        "message": "Check the new address for a confirmation link. Your sign-in email stays the same until you open it.",
    })))
}

/// `POST /api/v1/auth/email-change/confirm` — anonymous by necessity: the token IS the credential
/// the customer just received, and a link opened in a browser carries no session.
pub async fn confirm_email_change(
    State(state): State<AppState>,
    Json(req): Json<ConfirmEmailChangeRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let token = req.token.trim().to_string();
    if token.is_empty() {
        return Err(AppError::BadRequest(
            "The confirmation link is missing its code".into(),
        ));
    }

    let row = sqlx::query_as::<_, (Uuid, Uuid, String)>(
        "SELECT id, user_id, new_email FROM email_changes
         WHERE token = $1 AND used = false AND expires_at > NOW()",
    )
    .bind(&token)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| {
        AppError::BadRequest("That confirmation link is invalid or has expired".into())
    })?;

    // The address may have been taken between request and confirmation.
    let taken: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE lower(email) = $1 AND is_active = true AND id <> $2",
    )
    .bind(&row.2)
    .bind(row.1)
    .fetch_optional(&state.pool)
    .await?;
    if taken.is_some() {
        return Err(AppError::Conflict(
            "That address has since been used by another account, so nothing was changed".into(),
        ));
    }

    // The unique index on `lower(email)` is the arbiter (migration 157): the pre-check above
    // cannot see a writer that commits between it and this UPDATE, and an address that belongs to
    // a CLOSED or deactivated row is still that row's address. Either way this door answers with a
    // sentence and changes nothing — never a raw 500 from the column.
    let updated = sqlx::query_as::<_, (Uuid, String)>(
        "UPDATE users SET email = $1, email_verified = true, updated_at = NOW()
         WHERE id = $2 AND is_active = true
         RETURNING tenant_id, role",
    )
    .bind(&row.2)
    .bind(row.1)
    .fetch_optional(&state.pool)
    .await;
    let user = match updated {
        Ok(Some(user)) => user,
        Ok(None) => {
            return Err(AppError::BadRequest(
                "That account is no longer active".into(),
            ))
        }
        Err(e) if crate::security::account_identity::is_duplicate_email(&e) => {
            return Err(AppError::Conflict(
                "That address has since been used by another account, so nothing was changed"
                    .into(),
            ))
        }
        Err(e) => return Err(e.into()),
    };

    // tenants.status enforcement: a retired workspace cannot take a new credential either.
    if !crate::handlers::tenant_handler::workspace_access_allowed(&state.pool, user.0, &user.1)
        .await?
    {
        return Err(AppError::Forbidden(
            crate::auth::global_auth::WORKSPACE_INACTIVE.into(),
        ));
    }

    sqlx::query("UPDATE email_changes SET used = true WHERE id = $1")
        .bind(row.0)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({
        "status": "ok",
        "email": row.2,
        "message": "Your sign-in address has been changed. Use it the next time you sign in.",
    })))
}

/// `POST /api/v1/auth/logout-all` — end every OTHER signed-in device on this account.
///
/// The machinery already existed and nothing could reach it: a password change or reset bumps
/// `users.sessions_valid_from`, and the boundary read refuses any JWT minted before it (kanban
/// t_80787a0f). Measured 2026-11-01: no route and no console control would bump that column, so a
/// customer who thinks someone else is in their account had exactly one option — change the
/// password they already know — and a customer whose picture of the intruder is "an old phone I
/// sold" had none at all.
///
/// This is the missing verb. It bumps the same column and then mints a FRESH token in the same
/// second, so the device that pressed the button stays signed in (the boundary read deliberately
/// allows a session minted in the same second as the change) while every other JWT dies at its
/// next request. The new token is in the response because the caller's own old token is now dead
/// too — a 200 that left the caller signed out of the tab they were looking at would be a trap.
///
/// Idempotent: pressing it twice costs nothing, the second bump only moves the line forward.
pub async fn logout_all(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let user_id = Uuid::parse_str(&auth.user_id)
        .map_err(|_| AppError::Unauthorized("Invalid user ID".into()))?;

    // The row is read (not the claim) so the re-minted token carries the account's CURRENT role
    // and tenant: a claim that has since been narrowed must not be re-blessed by this route.
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::Unauthorized("User not found".into()))?;

    sqlx::query("UPDATE users SET sessions_valid_from = NOW(), updated_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&state.pool)
        .await?;

    let now = Utc::now().timestamp() as usize;
    let claims = Claims {
        sub: user.id.to_string(),
        tenant_id: user.tenant_id.to_string(),
        email: user.email.clone(),
        role: user.role.clone(),
        exp: now + 86400 * 30,
        iat: now,
        aud: Some("funnelswift-api".to_string()),
        iss: Some("funnelswift".to_string()),
        impersonating: None,
        wsid: None,
        // Carried over: a key that re-mints keeps the marker, so this route cannot launder a key
        // into a person's token (which the erasure door would then admit).
        via_api_key: auth.via_api_key,
        // Issued by this app for a real account action (kanban t_a14ad547).
        origin: Some("password_reset".to_string()),
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))?;

    Ok(Json(json!({
        "status": "ok",
        "message": "Every other device has been signed out. This one stays signed in.",
        "token": token,
    })))
}
