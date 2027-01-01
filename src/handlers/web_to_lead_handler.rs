use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::features;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateWebToLeadConfig {
    pub name: String,
    pub form_title: Option<String>,
    pub fields: Option<Vec<String>>,
    pub thank_you_message: Option<String>,
    pub redirect_url: Option<String>,
    /// The tag this form stamps onto every lead it captures. David's model: *"that lead form ... gets
    /// assigned to a tag when it's created"*. The column existed and this field did not, so a caller
    /// could send `tag_ids` all day and it was silently dropped on the floor.
    pub tag_ids: Option<Vec<Uuid>>,
    /// Presentation style (2026-12-15): how the snippet renders on the host page. `inline` (today's
    /// plain form), `age_gate` (full-screen 21+/DOB/geo overlay) or `slide_in` (bottom-corner card).
    pub presentation: Option<String>,
    /// Age-gate mode: `confirm` (21+ Yes/Exit), `dob` (MM/DD/YYYY computed client-side), `geo`
    /// (lightweight IP lookup switches 18+/21+). Only read when `presentation = "age_gate"`.
    pub gate_mode: Option<String>,
    /// Slide-in corner: `bottom_right` or `bottom_left`. Only read when `presentation = "slide_in"`.
    pub slide_position: Option<String>,
    /// Age-gate "Exit" target. An absolute http(s) URL only; empty falls back to a safe default.
    pub exit_url: Option<String>,
    /// Slide-in button label (2026-12-15). The headline (`form_title` → `__OFFER__`) is the offer;
    /// this is the button text. Blank falls back to "Get started".
    pub cta_text: Option<String>,
    /// Per-form legal override (2026-12-15). Empty = use the account default. The account default is
    /// ONE privacy+terms text in `tenant_settings` key `legal_text`; this field overrides it here.
    pub legal_text: Option<String>,
    /// Capture mode (2026-12-27): `form` (FunnelSwift renders its own form — the existing
    /// inline/age_gate/slide_in presentations) or `reader` (a snippet that reads an EXISTING form on
    /// the customer's page, auto-detects its fields and mirrors the submission to FunnelSwift). The
    /// tag binding and the web-to-lead door are identical for both.
    pub mode: Option<String>,
}

/// A CTA is a button label, not a paragraph — clipped tight so it cannot break the card's layout.
const CTA_TEXT_CHARS: usize = 120;
/// Legal text (privacy + terms) is free text and can run longer than a field label; this is the
/// ceiling the per-form override is clipped to before it lands in a snippet.
const LEGAL_TEXT_CHARS: usize = 4000;

/// Trim + lower-case a presentation option so the stored value and the snippet agree.
fn lower(raw: Option<&str>) -> Option<String> {
    raw.map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
}

/// Canonical presentation value. Anything unrecognised falls back to `inline` (today's plain form),
/// so a stored doc that predates this feature keeps rendering exactly as it did.
fn normalise_presentation(raw: Option<&str>) -> &'static str {
    match lower(raw).as_deref() {
        Some("age_gate") | Some("age gate") | Some("agegate") => "age_gate",
        Some("slide_in") | Some("slide in") | Some("slidein") | Some("slide-in") => "slide_in",
        _ => "inline",
    }
}

fn normalise_gate_mode(raw: Option<&str>) -> &'static str {
    match lower(raw).as_deref() {
        Some("dob") | Some("date of birth") | Some("birthday") => "dob",
        Some("geo") | Some("geo-aware") | Some("geoaware") | Some("18or21") => "geo",
        _ => "confirm",
    }
}

fn normalise_slide_position(raw: Option<&str>) -> &'static str {
    match lower(raw).as_deref() {
        Some("bottom_left") | Some("bottom-left") | Some("left") => "bottom_left",
        _ => "bottom_right",
    }
}

/// Canonical capture mode (2026-12-27). `reader` is the only non-form value; anything else
/// (including absent or unrecognised) means `form`, so a stored doc that predates this feature keeps
/// rendering exactly as it did.
fn normalise_mode(raw: Option<&str>) -> &'static str {
    match lower(raw).as_deref() {
        Some("reader") => "reader",
        _ => "form",
    }
}

pub async fn list_web_to_lead_configs(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // This SELECTed a form_title column that does not exist (and read a timestamptz into a
    // NaiveDateTime) then hid the failure behind `.unwrap_or_default()`, so the list came
    // back empty for every tenant no matter how many forms they had.
    // `tag_ids` is read here (2026-10-26): it is the form's ATTRIBUTION, and until the list
    // carried it the console could neither show which tag a live form stamps nor preselect it on
    // Edit — the operator had to remember an invisible binding.
    let rows: Vec<(
        Uuid,
        String,
        Value,
        bool,
        chrono::DateTime<chrono::Utc>,
        Option<Vec<Uuid>>,
    )> = sqlx::query_as(
        "SELECT id, name, COALESCE(field_mapping, '{}'::jsonb) AS field_mapping, is_active, created_at, tag_ids FROM web_to_lead_configs \
         WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, mapping, is_active, created_at, tag_ids)| {
            json!({
                "id": id.to_string(),
                "name": name,
                "form_title": mapping.get("form_title").cloned().unwrap_or(json!("")),
                "fields": mapping.get("fields").cloned().unwrap_or(json!([])),
                // The panel's own thank-you / redirect inputs (2026-10-26). They were accepted
                // by the editor and stored nowhere, so a saved form always said the default and
                // never redirected.
                "thank_you_message": mapping
                    .get("thank_you_message")
                    .cloned()
                    .unwrap_or(json!("")),
                "redirect_url": mapping
                    .get("redirect_url")
                    .cloned()
                    .unwrap_or(json!("")),
                "presentation": mapping
                    .get("presentation")
                    .cloned()
                    .unwrap_or(json!("inline")),
                "mode": mapping.get("mode").cloned().unwrap_or(json!("form")),
                "gate_mode": mapping.get("gate_mode").cloned().unwrap_or(json!("confirm")),
                "slide_position": mapping
                    .get("slide_position")
                    .cloned()
                    .unwrap_or(json!("bottom_right")),
                "exit_url": mapping.get("exit_url").cloned().unwrap_or(json!("")),
                "cta_text": mapping.get("cta_text").cloned().unwrap_or(json!("")),
                "legal_text": mapping.get("legal_text").cloned().unwrap_or(json!("")),
                "tag_ids": tag_ids
                    .unwrap_or_default()
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<String>>(),
                "is_active": is_active,
                "created_at": created_at,
            })
        })
        .collect();
    Ok(Json(json!(out)))
}
pub async fn create_web_to_lead_config(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateWebToLeadConfig>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let id = Uuid::new_v4();
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // `web_to_lead_configs.name` is `varchar(255)`; measured live 2026-10-17, a 300-character
    // name answered a raw 500 from the INSERT. Refused here, naming the field.
    crate::security::lead_fields::check(
        "name",
        Some(&payload.name),
        crate::security::lead_fields::TEXT_CHARS,
    )
    .map_err(AppError::UnprocessableEntity)?;
    // An affiliate is never blocked by the plan's form limit.
    //
    // Measured 2026-10-01: public signup puts every new customer on `kinetic-free`, whose
    // `max_forms` is 0 — and `enforce_feature_limit` reads 0 as "not available on your plan", not as
    // a quantity. So every new affiliate who tried to build the tag-bound form David's model is
    // built on got:
    //     {"error":"Web-to-lead forms is not available on your current plan.","status":402}
    // An affiliate who cannot build a form cannot hand one out, so the programme produced nothing at
    // all for anyone who signed up normally — the screen offered them products to promote and then
    // refused the only tool that could credit them. The form an affiliate hands out is not a plan
    // feature of theirs to buy; it is how the programme works, so it is carved out here rather than
    // by editing what every plan advertises.
    let is_affiliate: bool = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM affiliates WHERE tenant_id = $1 AND is_active = true)",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await?;
    if !is_affiliate {
        features::enforce_feature_limit(&state, tenant_id, "max_forms", "Web-to-lead forms")
            .await?;
    }
    let fields = payload
        .fields
        .unwrap_or_else(|| vec!["name".to_string(), "email".to_string()]);
    // `web_to_lead_configs` has no form_title/fields columns and mints its own uuid
    // public_key — the previous INSERT named two phantom columns and bound a String into
    // a uuid, so every create returned 500 and the product never worked once.
    // The two fields the panel has always offered and this INSERT always threw away (measured
    // 2026-10-26: created with both, read back neither). Trimmed and bounded, because they land
    // in a jsonb document and are echoed into the public snippet.
    let clip =
        |v: Option<&str>| -> String { v.map(str::trim).unwrap_or("").chars().take(500).collect() };
    // A real Exit redirect only for an absolute http(s) URL: the text is operator-supplied (the same
    // rule `redirect_url` gets). `javascript:`/`data:`/relative paths are cleared to the safe default.
    let exit_url_raw = payload.exit_url.as_deref().map(str::trim).unwrap_or("");
    let exit_url = if exit_url_raw.starts_with("http://") || exit_url_raw.starts_with("https://") {
        exit_url_raw.chars().take(500).collect::<String>()
    } else {
        String::new()
    };
    let field_mapping = json!({
        "form_title": payload.form_title.as_deref().unwrap_or("Get Started"),
        "fields": fields,
        "thank_you_message": clip(payload.thank_you_message.as_deref()),
        "redirect_url": clip(payload.redirect_url.as_deref()),
        "presentation": normalise_presentation(payload.presentation.as_deref()),
        "mode": normalise_mode(payload.mode.as_deref()),
        "gate_mode": normalise_gate_mode(payload.gate_mode.as_deref()),
        "slide_position": normalise_slide_position(payload.slide_position.as_deref()),
        "exit_url": exit_url,
        "cta_text": payload
            .cta_text
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .chars()
            .take(CTA_TEXT_CHARS)
            .collect::<String>(),
        "legal_text": payload
            .legal_text
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .chars()
            .take(LEGAL_TEXT_CHARS)
            .collect::<String>(),
    });
    let public_key: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO web_to_lead_configs (id, tenant_id, name, default_source, field_mapping, tag_ids) \
         VALUES ($1, $2, $3, 'Web Form', $4, $5) RETURNING public_key",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(&payload.name)
    .bind(&field_mapping)
    .bind(&payload.tag_ids)
    .fetch_one(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id.to_string(),
            "public_key": public_key.unwrap_or(id).to_string(),
        })),
    ))
}
pub async fn update_web_to_lead_config(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    // The same two columns on the edit path (`name`, `default_source`, both `varchar(255)`).
    for field in ["name", "default_source"] {
        crate::security::lead_fields::check(
            field,
            payload.get(field).and_then(|v| v.as_str()),
            crate::security::lead_fields::TEXT_CHARS,
        )
        .map_err(AppError::UnprocessableEntity)?;
    }
    // This handler used to return {"message":"Config updated"} without touching the
    // database — an edit in the app looked saved and reverted on the next fetch.
    let mut mapping = json!({});
    if let Some(title) = payload.get("form_title") {
        mapping["form_title"] = title.clone();
    }
    if let Some(fields) = payload.get("fields") {
        mapping["fields"] = fields.clone();
    }
    // Edit path for the same two fields (2026-10-26). `field_mapping || $6::jsonb` merges, so a
    // key the caller omits keeps its stored value; an explicit "" clears it.
    for key in ["thank_you_message", "redirect_url"] {
        if let Some(v) = payload.get(key).and_then(|v| v.as_str()) {
            mapping[key] = json!(v.trim().chars().take(500).collect::<String>());
        }
    }
    // Presentation style (2026-12-15). Normalised the same way as create, so a stray value can never
    // render a half-built snippet.
    if let Some(v) = payload.get("presentation").and_then(|v| v.as_str()) {
        mapping["presentation"] = json!(normalise_presentation(Some(v)));
    }
    // Capture mode (2026-12-27). Normalised like create so a stray value never renders a half-built
    // snippet; `mode` flips between the rendered form and the reader.
    if let Some(v) = payload.get("mode").and_then(|v| v.as_str()) {
        mapping["mode"] = json!(normalise_mode(Some(v)));
    }
    if let Some(v) = payload.get("gate_mode").and_then(|v| v.as_str()) {
        mapping["gate_mode"] = json!(normalise_gate_mode(Some(v)));
    }
    if let Some(v) = payload.get("slide_position").and_then(|v| v.as_str()) {
        mapping["slide_position"] = json!(normalise_slide_position(Some(v)));
    }
    if let Some(v) = payload.get("exit_url").and_then(|v| v.as_str()) {
        let v = v.trim();
        mapping["exit_url"] = if v.starts_with("http://") || v.starts_with("https://") {
            json!(v.chars().take(500).collect::<String>())
        } else {
            json!("")
        };
    }
    // CTA + legal override (2026-12-15). Same "explicit empty clears / omitted leaves it" contract
    // as thank_you_message above. `legal_text` is the ONE per-form override of the account default.
    if let Some(v) = payload.get("cta_text").and_then(|v| v.as_str()) {
        mapping["cta_text"] = json!(v.trim().chars().take(CTA_TEXT_CHARS).collect::<String>());
    }
    if let Some(v) = payload.get("legal_text").and_then(|v| v.as_str()) {
        mapping["legal_text"] = json!(v.trim().chars().take(LEGAL_TEXT_CHARS).collect::<String>());
    }
    let affected = sqlx::query(
        "UPDATE web_to_lead_configs SET \
           name = COALESCE($3, name), \
           is_active = COALESCE($4, is_active), \
           default_source = COALESCE($5, default_source), \
           field_mapping = field_mapping || $6::jsonb, \
           tag_ids = COALESCE($7, tag_ids), \
           updated_at = NOW() \
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(payload.get("name").and_then(|v| v.as_str()))
    .bind(payload.get("is_active").and_then(|v| v.as_bool()))
    .bind(payload.get("default_source").and_then(|v| v.as_str()))
    .bind(&mapping)
    // An empty array CLEARS the binding; sending nothing leaves it alone. Parsed from JSON so a
    // caller can rebind a form to a different tag without recreating it.
    .bind(payload.get("tag_ids").and_then(|v| v.as_array()).map(|a| {
        a.iter()
            .filter_map(|x| x.as_str())
            .filter_map(|x| Uuid::parse_str(x).ok())
            .collect::<Vec<Uuid>>()
    }))
    .execute(&state.pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound("Config not found".into()));
    }
    Ok(Json(json!({"message": "Config updated"})))
}
pub async fn delete_web_to_lead_config(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let result = sqlx::query("DELETE FROM web_to_lead_configs WHERE id = $1 AND tenant_id = $2")
        .bind(id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Config not found".into()));
    }
    Ok(Json(json!({"message": "Config deleted"})))
}
pub async fn get_web_to_lead_embed(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let row: Option<(Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT public_key, COALESCE(field_mapping, '{}'::jsonb) FROM web_to_lead_configs \
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let (public_key, mapping) = row.unwrap_or((None, json!({})));
    let public_key = public_key.ok_or_else(|| AppError::NotFound("Config not found".into()))?;
    // The snippet is the ONLY place a captured visitor is answered, so the form's own thank-you
    // text and redirect belong in it (2026-10-26). Both were stored nowhere before, and the
    // snippet hardcoded one sentence and never redirected.
    let thanks = mapping
        .get("thank_you_message")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let redirect = mapping
        .get("redirect_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let thanks_js = if thanks.is_empty() {
        "\"Thanks - we got your details.\"".to_string()
    } else {
        serde_json::to_string(thanks).unwrap_or_else(|_| "\"Thanks - we got your details.\"".into())
    };
    // A real redirect only for an absolute http(s) URL: the text is operator-supplied.
    let redirect_js = if redirect.starts_with("http://") || redirect.starts_with("https://") {
        let q = serde_json::to_string(redirect).unwrap_or_default();
        "setTimeout(function(){location.href=".to_string() + &q + ";},1200);"
    } else {
        String::new()
    };
    // Account-level legal default — now the LEGAL LIBRARY (fleet standard 2026-12-15), not the old
    // `tenant_settings` key `legal_text`. The ONE resolver reads the account's privacy policy (or
    // the pre-populated sample for a never-configured account) at RUNTIME. A per-form `legal_text`
    // in field_mapping still overrides it for that form only, handled inside build_embed_code.
    let legal_default: Option<String> = {
        let doc = crate::handlers::legal_library::resolve(
            &state.pool,
            tenant_id,
            "privacy_policy",
            None,
            None,
        )
        .await;
        if doc.body.trim().is_empty() {
            None
        } else {
            Some(doc.body)
        }
    };
    let embed_code = build_embed_code(
        &id,
        &public_key,
        &mapping,
        &thanks_js,
        &redirect_js,
        legal_default.as_deref(),
    );
    Ok(Json(json!({
        "embed_code": embed_code,
        "public_key": public_key.to_string(),
        "endpoint": "https://funnelswift.net/api/v1/web-to-lead",
    })))
}

const WTL_ENDPOINT: &str = "https://funnelswift.net/api/v1/web-to-lead";

/// The one submit routine every presentation shares. `PK`, `EP` and `THANKS` are in scope from the
/// wrapping IIFE; `__REDIRECT__` is a JS statement substituted by the caller (empty when none).
/// The lead posts ONLY to FunnelSwift's own web-to-lead door — never to a third party.
const SUBMIT_JS: &str = r#"function submit(form,msg){
  msg.textContent='Sending...';msg.style.color='#475569';
  var d={public_key:PK,form_ts:TS};
  if(form.name)d.name=form.name.value;
  if(form.email)d.email=form.email.value;
  if(form.phone)d.phone=form.phone.value;
  if(form.website)d.website=(form.website.value||'');
  if(form.sms_consent&&form.sms_consent.checked)d.sms_consent='yes';
  fetch(EP,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(d)})
  .then(function(r){return r.json().catch(function(){return{};}).then(function(j){
    if(!r.ok){
      var raw=j.error||('Error '+r.status);
      var addr=raw.indexOf('email:')===0||raw.indexOf('email ')===0||raw.toLowerCase().indexOf('domain must contain a dot')>=0;
      throw new Error(addr?'That email address does not look right — please check the part after the @, like name@example.com.':raw);
    }
    if(form.reset)form.reset();
    msg.style.color='#15803d';msg.textContent=THANKS;__REDIRECT__
  });})
  .catch(function(err){
    msg.style.color='#b91c1c';
    var m=String((err&&err.message)||'');
    msg.textContent=(/does not look right|real email address/.test(m))?m:('Sorry, that did not send: '+m);
  });
}
"#;

/// The lead form shared by every presentation. The hidden `website` input is the bot trap (a real
/// visitor never fills it; the server drops a submission that carries a value). `consent` adds the
/// TCPA/SMS consent checkbox the slide-in uses. `legal` (when `Some`) adds the muted privacy+terms
/// line at the bottom of the form and the pop-up modal it opens — never a separate page.
fn form_html(id: &str, consent: bool, legal: Option<&str>) -> String {
    let consent_html = if consent {
        r#"<label style="display:flex;align-items:flex-start;gap:8px;font-size:12px;color:#475569;margin:10px 0">
  <input type="checkbox" name="sms_consent" style="margin-top:2px">
  <span>I agree to receive text messages at this number. Consent is not required to purchase. Msg &amp; data rates may apply.</span>
</label>
"#
    } else {
        ""
    };
    // The privacy+terms line and its pop-up modal. Two links ("Privacy Policy", "Terms of Service")
    // both open the ONE legal text (the combined policy), so a consent box is never shown without a
    // privacy link. The text is user-supplied free text, so it is HTML-escaped and rendered with
    // `white-space:pre-wrap` to preserve the operator's line breaks.
    let (legal_line, legal_modal) = match legal {
        Some(text) => {
            let escaped = crate::templates::html_escape(text);
            let line = r##"<div style="font-size:11px;color:#94a3b8;margin-top:10px;text-align:center">By submitting, you agree to our <a href="#" id="__ID__-legal-privacy" style="color:#64748b;text-decoration:underline;cursor:pointer">Privacy Policy</a> and <a href="#" id="__ID__-legal-terms" style="color:#64748b;text-decoration:underline;cursor:pointer">Terms of Service</a>.</div>"##.to_string();
            let modal = format!(
                r#"<div id="__ID__-legal-modal" style="display:none;position:fixed;inset:0;z-index:2147483100;background:rgba(15,23,42,.6);align-items:center;justify-content:center;padding:16px"><div style="background:#fff;color:#111827;max-width:520px;width:100%;max-height:80vh;border-radius:12px;padding:22px 20px;box-shadow:0 20px 60px rgba(0,0,0,.4);display:flex;flex-direction:column;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif"><div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px"><div style="font-size:16px;font-weight:700">Privacy &amp; Terms</div><button id="__ID__-legal-close" aria-label="Close" style="border:0;background:transparent;font-size:22px;line-height:1;cursor:pointer;color:#94a3b8">&times;</button></div><div style="overflow:auto;font-size:13px;line-height:1.5;color:#334155;white-space:pre-wrap">{escaped}</div></div></div>"#,
                escaped = escaped,
            );
            (line, modal)
        }
        None => (String::new(), String::new()),
    };
    format!(
        r#"<form id="__ID__-form" novalidate>
  <input name="website" type="text" tabindex="-1" autocomplete="off" aria-hidden="true" style="position:absolute;left:-9999px;top:auto;width:1px;height:1px;overflow:hidden">
  <input name="name" autocomplete="given-name" placeholder="Name" required>
  <input name="email" type="email" autocomplete="email" placeholder="Email" required>
  <input name="phone" id="__ID__-phone" type="tel" inputmode="tel" autocomplete="tel" placeholder="Phone (optional)">
{consent}  <button type="submit">Send</button>
{legal_line}</form>
<p id="__ID__-msg" style="font:14px/1.4 system-ui,sans-serif;margin:6px 0"></p>
{legal_modal}"#,
        consent = consent_html,
        legal_line = legal_line,
        legal_modal = legal_modal,
    )
    .replace("__ID__", id)
}

/// The pop-up modal open/close wiring. Emitted as its own `<script>` block whenever a form carries a
/// legal text; it no-ops when the modal is absent, so one helper serves every presentation.
fn legal_script(id: &str) -> String {
    "<script>\n(function(){\nvar lm=document.getElementById('__ID__-legal-modal');\nif(lm){\nfunction openLegal(){lm.style.display='flex';}\nfunction closeLegal(){lm.style.display='none';}\nvar lp=document.getElementById('__ID__-legal-privacy'),lt=document.getElementById('__ID__-legal-terms'),lc=document.getElementById('__ID__-legal-close');\nif(lp)lp.addEventListener('click',function(e){e.preventDefault();openLegal();});\nif(lt)lt.addEventListener('click',function(e){e.preventDefault();openLegal();});\nif(lc)lc.addEventListener('click',closeLegal);\nlm.addEventListener('click',function(e){if(e.target===lm)closeLegal();});\ndocument.addEventListener('keydown',function(e){if(e.key==='Escape')closeLegal();});\n}\n})();\n</script>".replace("__ID__", id)
}

/// Wrap the shared submit routine + a variant's init into a self-contained IIFE, so two snippets on
/// one page never collide.
fn wrap_script(public_key: &str, thanks_js: &str, redirect_js: &str, init: &str) -> String {
    format!(
        "<script>\n(function(){{\nvar PK={pk},EP={ep},THANKS={thanks},TS=Date.now();\n{submit}\n{init}\n}})();\n</script>",
        pk = serde_json::to_string(public_key).unwrap_or_default(),
        ep = serde_json::to_string(WTL_ENDPOINT).unwrap_or_default(),
        thanks = thanks_js,
        submit = SUBMIT_JS,
        init = init,
    )
    .replace("__REDIRECT__", redirect_js)
}

fn inline_snippet(id: &str, public_key: &str, thanks_js: &str, redirect_js: &str) -> String {
    let html = format!(
        "<div id=\"fsw-wtl-__ID__\">\n{form}\n</div>\n",
        form = form_html(id, false, None)
    )
    .replace("__ID__", id);
    let init = r#"var form=document.getElementById('__ID__-form'),msg=document.getElementById('__ID__-msg');
if(form&&msg)form.addEventListener('submit',function(e){e.preventDefault();submit(form,msg);});"#
        .replace("__ID__", id);
    html + &wrap_script(public_key, thanks_js, redirect_js, &init)
}

// --- age-gate inner content (per mode) ---------------------------------------------------------

const CONFIRM_INNER: &str = r#"    <div style="font-size:21px;font-weight:800;margin-bottom:8px">You must be 21+ to enter</div>
    <p style="font-size:14px;color:#475569;margin:0 0 22px">Please confirm your age to continue.</p>
    <button id="__ID__-yes" style="display:block;width:100%;padding:12px;border:0;border-radius:999px;background:#111827;color:#fff;font-size:15px;font-weight:700;cursor:pointer;margin-bottom:10px">Yes, I'm 21+</button>"#;

const CONFIRM_PASS: &str = r#"var yes=document.getElementById('__ID__-yes');if(yes)yes.addEventListener('click',showForm);"#;

const GEO_INNER: &str = r#"    <div id="__ID__-gate-title" style="font-size:21px;font-weight:800;margin-bottom:8px">You must be 21+ to enter</div>
    <p style="font-size:14px;color:#475569;margin:0 0 22px">Please confirm your age to continue.</p>
    <button id="__ID__-yes" style="display:block;width:100%;padding:12px;border:0;border-radius:999px;background:#111827;color:#fff;font-size:15px;font-weight:700;cursor:pointer;margin-bottom:10px">Yes, I'm 21+</button>"#;

const GEO_PASS: &str = r#"var title=document.getElementById('__ID__-gate-title'),yes=document.getElementById('__ID__-yes');
if(yes)yes.addEventListener('click',showForm);
// Lightweight IP lookup switches 18+/21+ (fail strict at 21+). The lead still posts only to FunnelSwift.
fetch('https://api.country.is/',{mode:'cors'}).then(function(r){return r.json();}).then(function(j){
  var cc=String((j&&j.country)||'').toUpperCase();
  var age=(/^(US|AE|SA|ID|LK|KW|QA|BH|OM)$/.test(cc))?21:18;
  if(title)title.textContent='You must be '+age+'+ to enter';
  if(yes)yes.textContent="Yes, I'm "+age+'+';
}).catch(function(){});"#;

const DOB_INNER: &str = r#"    <div style="font-size:21px;font-weight:800;margin-bottom:8px">You must be 21+ to enter</div>
    <p style="font-size:14px;color:#475569;margin:0 0 18px">Enter your date of birth to continue.</p>
    <div style="display:flex;gap:8px;justify-content:center;margin-bottom:12px">
      <input id="__ID__-mm" inputmode="numeric" maxlength="2" placeholder="MM" aria-label="Month" style="width:64px;padding:11px;text-align:center;border:1px solid #cbd5e1;border-radius:8px;font-size:15px">
      <input id="__ID__-dd" inputmode="numeric" maxlength="2" placeholder="DD" aria-label="Day" style="width:64px;padding:11px;text-align:center;border:1px solid #cbd5e1;border-radius:8px;font-size:15px">
      <input id="__ID__-yyyy" inputmode="numeric" maxlength="4" placeholder="YYYY" aria-label="Year" style="width:84px;padding:11px;text-align:center;border:1px solid #cbd5e1;border-radius:8px;font-size:15px">
    </div>
    <p id="__ID__-dob-err" style="display:none;color:#b91c1c;font-size:13px;margin:0 0 10px"></p>
    <button id="__ID__-dob-go" style="display:block;width:100%;padding:12px;border:0;border-radius:999px;background:#111827;color:#fff;font-size:15px;font-weight:700;cursor:pointer;margin-bottom:10px">Continue</button>"#;

const DOB_PASS: &str = r#"var go=document.getElementById('__ID__-dob-go'),mm=document.getElementById('__ID__-mm'),dd=document.getElementById('__ID__-dd'),yyyy=document.getElementById('__ID__-yyyy'),derr=document.getElementById('__ID__-dob-err');
function computeAge(){
  var m=parseInt(mm.value,10),d=parseInt(dd.value,10),y=parseInt(yyyy.value,10);
  if(!m||!d||!y||y<1900||y>(new Date()).getFullYear()||m<1||m>12||d<1||d>31){derr.style.display='block';derr.textContent='Please enter a valid date (MM/DD/YYYY).';return false;}
  var t=new Date(),bd=new Date(y,m-1,d),age=t.getFullYear()-bd.getFullYear();
  var mo=t.getMonth()-bd.getMonth();if(mo<0||(mo===0&&t.getDate()<bd.getDate()))age--;
  if(age<21){derr.style.display='block';derr.textContent='You must be 21 or older to enter.';return false;}
  return true;
}
if(go)go.addEventListener('click',function(){if(computeAge())showForm();});"#;

fn age_gate_snippet(
    id: &str,
    public_key: &str,
    mode: &str,
    exit_url: &str,
    thanks_js: &str,
    redirect_js: &str,
    legal: Option<&str>,
) -> String {
    let exit = if exit_url.is_empty() {
        "https://www.google.com/"
    } else {
        exit_url
    };
    let exit_js = serde_json::to_string(exit).unwrap_or_default();

    let (inner, pass) = match mode {
        "dob" => (DOB_INNER, DOB_PASS),
        "geo" => (GEO_INNER, GEO_PASS),
        _ => (CONFIRM_INNER, CONFIRM_PASS),
    };

    let html = format!(
        "<div id=\"fsw-wtl-__ID__\">\n<div id=\"__ID__-gate\" style=\"display:none;position:fixed;inset:0;z-index:2147483000;background:rgba(15,23,42,.92);align-items:center;justify-content:center;padding:16px\">\n  <div style=\"background:#fff;color:#111827;max-width:420px;width:100%;border-radius:14px;padding:30px 26px;text-align:center;box-shadow:0 20px 60px rgba(0,0,0,.4)\">\n{inner}\n    <button id=\"__ID__-exit\" style=\"display:block;width:100%;padding:10px;border:0;background:transparent;color:#475569;font-size:13px;cursor:pointer;text-decoration:underline\">Exit</button>\n  </div>\n</div>\n<div id=\"__ID__-body\" style=\"display:none\">\n{form}\n</div>\n</div>\n",
        inner = inner.replace("__ID__", id),
        form = form_html(id, false, legal),
    )
    .replace("__ID__", id);

    let pass_js = pass.replace("__ID__", id);
    let init = r#"var gate=document.getElementById('__ID__-gate'),body=document.getElementById('__ID__-body');
var form=document.getElementById('__ID__-form'),msg=document.getElementById('__ID__-msg');
var isBot=/googlebot|bingbot|slurp|duckduckbot|baiduspider|yandex/i.test(navigator.userAgent||'');
function showForm(){gate.style.display='none';body.style.display='block';document.body.style.overflow='';}
function exitNow(){document.body.style.overflow='';window.location.href=__EXIT__;}
if(gate)gate.addEventListener('keydown',function(e){
  if(e.key==='Tab'){var els=gate.querySelectorAll('button,input,a[href]');if(!els.length)return;
    var first=els[0],last=els[els.length-1];
    if(e.shiftKey&&document.activeElement===first){e.preventDefault();last.focus();}
    else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first.focus();}}
});
var eb=document.getElementById('__ID__-exit');if(eb)eb.addEventListener('click',exitNow);
if(form&&msg)form.addEventListener('submit',function(e){e.preventDefault();submit(form,msg);});
if(isBot)return;
gate.style.display='flex';document.body.style.overflow='hidden';
__PASS__"#
        .replace("__ID__", id)
        .replace("__EXIT__", &exit_js)
        .replace("__PASS__", &pass_js);

    let legal_js = legal.map(|_| legal_script(id)).unwrap_or_default();
    html + &wrap_script(public_key, thanks_js, redirect_js, &init) + &legal_js
}

#[allow(clippy::too_many_arguments)]
fn slide_in_snippet(
    id: &str,
    public_key: &str,
    position: &str,
    form_title: &str,
    cta_text: &str,
    thanks_js: &str,
    redirect_js: &str,
    legal: Option<&str>,
) -> String {
    let pos = if position == "bottom_left" {
        "left:16px;bottom:16px"
    } else {
        "right:16px;bottom:16px"
    };
    let offer = crate::templates::html_escape(form_title);
    // The CTA is the button label (a separate input from the headline); blank falls back to
    // "Get started" so a stored form that predates the field keeps rendering exactly as it did.
    let cta = crate::templates::html_escape(if cta_text.trim().is_empty() {
        "Get started"
    } else {
        cta_text
    });
    let html = format!(
        "<div id=\"fsw-wtl-__ID__-card\" style=\"display:none;position:fixed;__POS__;z-index:2147483000;width:320px;max-width:calc(100vw - 24px);background:#fff;color:#111827;border-radius:14px;box-shadow:0 12px 40px rgba(0,0,0,.25);padding:20px;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif\">\n  <button id=\"__ID__-close\" aria-label=\"Close\" style=\"position:absolute;top:10px;right:12px;border:0;background:transparent;font-size:22px;line-height:1;cursor:pointer;color:#94a3b8\">&times;</button>\n  <div id=\"__ID__-step1\">\n    <div style=\"font-size:16px;font-weight:700;margin-bottom:6px\">__OFFER__</div>\n    <p style=\"font-size:13px;color:#475569;margin:0 0 14px\">Enter your details and we'll be in touch — no spam, ever.</p>\n    <button id=\"__ID__-cta\" style=\"width:100%;padding:12px;border:0;border-radius:999px;background:#111827;color:#fff;font-size:14px;font-weight:700;cursor:pointer\">__CTA__</button>\n  </div>\n  <div id=\"__ID__-step2\" style=\"display:none\">\n{form}\n  </div>\n</div>\n",
        form = form_html(id, true, legal)
    )
    .replace("__ID__", id)
    .replace("__POS__", pos)
    .replace("__OFFER__", &offer)
    .replace("__CTA__", &cta);

    let init = r#"var card=document.getElementById('fsw-wtl-__ID__-card'),shown=false;
function show(){if(shown)return;shown=true;card.style.display='block';}
var ph=document.getElementById('__ID__-phone');
if(ph){ph.addEventListener('input',function(){var d=ph.value.replace(/\D/g,'').slice(0,10),o='';if(d.length>6)o='('+d.slice(0,3)+') '+d.slice(3,6)+'-'+d.slice(6);else if(d.length>3)o='('+d.slice(0,3)+') '+d.slice(3);else o=d;ph.value=o;});}
var cta=document.getElementById('__ID__-cta');
if(cta)cta.addEventListener('click',function(){document.getElementById('__ID__-step1').style.display='none';document.getElementById('__ID__-step2').style.display='block';});
var cl=document.getElementById('__ID__-close');
if(cl)cl.addEventListener('click',function(){card.style.display='none';shown=true;});
var form=document.getElementById('__ID__-form'),msg=document.getElementById('__ID__-msg');
if(form&&msg)form.addEventListener('submit',function(e){e.preventDefault();submit(form,msg);});
window.addEventListener('scroll',function(){var h=document.documentElement;if((h.scrollTop+window.innerHeight)>=h.scrollHeight*0.5)show();});
document.addEventListener('mouseout',function(e){if(e.clientY<=0)show();});
setTimeout(show,20000);"#
        .replace("__ID__", id);

    html + &wrap_script(public_key, thanks_js, redirect_js, &init)
}

/// The READER snippet (2026-12-27): no form is rendered — the script reads an EXISTING form on the
/// host page (or a formless email-input group) and mirrors its submission to FunnelSwift's own
/// web-to-lead door. Field roles are auto-detected from `type`/`autocomplete`/`name`/`id`/label
/// (email, name, phone, company, website), mapped to the canonical lead fields, and any unmapped
/// field is kept under its own label as a custom field. The host form is never modified (capture-phase
/// listeners, no `preventDefault`), and the lead carries the config's tag exactly as a rendered form
/// does. Success is silent (the host form owns its own thank-you); only a refused capture surfaces a
/// small toast.
const READER_JS: &str = r#"function norm(s){return String(s||'').toLowerCase().replace(/[^a-z0-9]+/g,' ').trim();}
var SYN={email:['email','e mail','email address','work email','your email','newsletter','subscribe','enter your email'],first_name:['name','first name','firstname','given name','fname','full name','fullname','your name'],last_name:['last name','lastname','surname','family name','lname'],phone:['phone','phone number','mobile','cell','cell phone','telephone','tel','phone no'],business_name:['company','company name','business','business name','organisation','organization','employer'],website:['website','business domain','business website','website url','company website','web address','url']};
var KEY={email:'email',first_name:'first_name',last_name:'last_name',phone:'phone',business_name:'company',website:'business domain'};
function labelText(el){if(el.labels&&el.labels.length){return el.labels[0].textContent||'';}var w=el.closest?el.closest('label'):null;return w?(w.textContent||''):'';}
function fieldKind(el){
  var tag=String(el.tagName||'').toLowerCase();
  if(tag!=='input'&&tag!=='select'&&tag!=='textarea')return null;
  var type=String(el.getAttribute('type')||(tag==='textarea'?'textarea':(tag==='select'?'select':'text'))).toLowerCase();
  if(type==='hidden'||type==='submit'||type==='button'||type==='reset'||type==='image'||type==='password'||type==='file'||type==='checkbox'||type==='radio')return null;
  if(type==='email')return 'email';
  if(type==='tel')return 'phone';
  if(type==='url')return 'website';
  var ac=String(el.getAttribute('autocomplete')||'').toLowerCase();
  var ACM={email:'email',tel:'phone','given-name':'first_name','family-name':'last_name',name:'first_name',organization:'business_name',url:'website'};
  if(ac&&ACM[ac])return ACM[ac];
  var cands=[el.name||'',el.id||'',el.getAttribute('placeholder')||'',labelText(el)];
  for(var i=0;i<cands.length;i++){
    var n=norm(cands[i]);if(!n)continue;
    for(var k in SYN){var arr=SYN[k];for(var j=0;j<arr.length;j++){if(n===arr[j])return k;}}
  }
  return null;
}
function cleanKey(s){
  var n=norm(s).replace(/\s+/g,'_');
  if(!n||n==='public_key'||n==='email'||n==='first_name'||n==='last_name'||n==='phone'||n==='company'||n==='business_domain')return '';
  return n;
}
function collect(root){
  var d={public_key:PK,form_ts:TS};var has=false;
  var els=root.querySelectorAll('input,select,textarea');
  for(var i=0;i<els.length;i++){
    var el=els[i];var k=fieldKind(el);if(k===null)continue;
    var v=String(el.value===undefined?'':el.value).trim();if(!v)continue;
    if(KEY[k]){var key=KEY[k];if(!d[key]){d[key]=v;has=true;}}
    else{var ck=cleanKey(labelText(el)||el.name||el.id||el.getAttribute('placeholder')||'');if(ck&&!d[ck])d[ck]=v;}
  }
  return {d:d,has:has};
}
function toast(msg){
  var t=document.createElement('div');t.setAttribute('data-fsw-reader','1');
  t.style.cssText='position:fixed;left:50%;bottom:18px;transform:translateX(-50%);z-index:2147483600;background:#7f1d1d;color:#fff;font:13px/1.4 system-ui,sans-serif;padding:9px 14px;border-radius:8px;box-shadow:0 8px 24px rgba(0,0,0,.25);max-width:90vw';
  t.textContent=msg;document.body.appendChild(t);
  setTimeout(function(){if(t.parentNode)t.parentNode.removeChild(t);},5000);
}
function send(d){
  fetch(EP,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(d),keepalive:true})
  .then(function(r){return r.json().catch(function(){return{};}).then(function(j){
    if(!r.ok){
      var raw=j.error||('Error '+r.status);
      var addr=raw.indexOf('email:')===0||raw.indexOf('email ')===0||String(raw).toLowerCase().indexOf('domain must contain a dot')>=0;
      toast(addr?'That email address does not look right — please check the part after the @, like name@example.com.':raw);
    }
  });}).catch(function(){});
}
function captureFrom(root){var c=collect(root);if(c.has)send(c.d);}
document.addEventListener('submit',function(e){var f=e.target;if(!f||String(f.tagName).toLowerCase()!=='form')return;captureFrom(f);},true);
document.addEventListener('click',function(e){
  var t=e.target;if(!t||!t.closest)return;
  var btn=t.closest('button,input[type=submit],input[type=button],input[type=image],[role=button]');
  if(!btn)return;
  if(btn.closest&&btn.closest('form'))return;
  var el=null,node=btn;
  for(var up=0;up<5&&node;up++){
    if(node.querySelector)el=node.querySelector('input[type=email]')||node.querySelector('input[name*=email],input[id*=email]');
    if(el)break;node=node.parentElement;
  }
  if(!el)return;
  var root=el;
  while(root&&root.parentElement&&!root.parentElement.contains(btn))root=root.parentElement;
  captureFrom(root.parentElement||document.body);
},true);
"#;

/// Render the READER mode as a self-contained `<script>` (no markup — the reader injects nothing into
/// the host page's own form). `PK` and `EP` are inlined exactly as the form snippets do.
fn reader_snippet(id: &str, public_key: &str) -> String {
    format!(
        "<script data-fsw-reader=\"{id}\">\n(function(){{var PK={pk},EP={ep},TS=Date.now();\n{js}\n}})();\n</script>",
        id = id,
        pk = serde_json::to_string(public_key).unwrap_or_default(),
        ep = serde_json::to_string(WTL_ENDPOINT).unwrap_or_default(),
        js = READER_JS,
    )
}

/// Build the full self-contained snippet for the stored presentation. The architecture rule is
/// fixed: the snippet posts ONLY to FunnelSwift's own web-to-lead door (no third-party webhook).
fn build_embed_code(
    id: &Uuid,
    public_key: &Uuid,
    mapping: &Value,
    thanks_js: &str,
    redirect_js: &str,
    legal_default: Option<&str>,
) -> String {
    let id = id.to_string();
    let pk = public_key.to_string();
    // Capture mode (2026-12-27): `reader` does NOT render FunnelSwift's own form — it reads an
    // existing form on the host page and mirrors its submission. Everything else is the form path.
    if normalise_mode(mapping.get("mode").and_then(|v| v.as_str())) == "reader" {
        return reader_snippet(&id, &pk);
    }
    let presentation = normalise_presentation(mapping.get("presentation").and_then(|v| v.as_str()));
    // The effective legal text: a per-form `legal_text` overrides the account default; neither (or a
    // blank override that falls through to a blank default) renders no privacy/terms line at all.
    let legal: Option<&str> = mapping
        .get("legal_text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(legal_default.map(str::trim).filter(|s| !s.is_empty()));
    match presentation {
        "age_gate" => {
            let mode = normalise_gate_mode(mapping.get("gate_mode").and_then(|v| v.as_str()));
            let exit_url = mapping
                .get("exit_url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            age_gate_snippet(&id, &pk, mode, exit_url, thanks_js, redirect_js, legal)
        }
        "slide_in" => {
            let position =
                normalise_slide_position(mapping.get("slide_position").and_then(|v| v.as_str()));
            let form_title = mapping
                .get("form_title")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Get Started");
            let cta_text = mapping
                .get("cta_text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            slide_in_snippet(
                &id,
                &pk,
                position,
                form_title,
                cta_text,
                thanks_js,
                redirect_js,
                legal,
            )
        }
        _ => inline_snippet(&id, &pk, thanks_js, redirect_js),
    }
}
pub async fn handle_web_to_lead(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    // BOT GUARD (kanban t_78dcb220): per-IP per-door rate limit — 5 submissions an hour. The
    // embed lives on customers' own sites, so no Turnstile widget here: trap + timer + limit.
    if let Err(retry_after) = crate::form_guard::allow("web_to_lead", &headers) {
        return Err(crate::form_guard::limit_error(retry_after));
    }
    // Resolve the tenant from the config's public_key — never hardcode or trust a body tenant_id.
    let public_key = payload["public_key"].as_str().unwrap_or("");
    // public_key is a uuid column: binding the raw string made Postgres fail with
    // "operator does not exist: uuid = text", so no form submission ever captured a lead.
    let public_key = Uuid::parse_str(public_key)
        .map_err(|_| AppError::BadRequest("Invalid public_key".into()))?;
    let tenant_id: Option<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM web_to_lead_configs WHERE public_key = $1")
            .bind(public_key)
            .fetch_optional(&state.pool)
            .await?;
    let tenant_id = tenant_id.ok_or_else(|| AppError::BadRequest("Unknown public_key".into()))?;
    // A BOT THAT FILLS THE HIDDEN FIELD IS NOT A VISITOR (2026-12-15). The snippet renders one
    // off-screen `website` input (the same trap the funnel/kinetic doors use); a scripted filler sets
    // it. Dropped with the SAME 201 a real visitor gets — a bot told it failed simply retries — but
    // nothing is written. Checked BEFORE validation, because a bot's other fields are not worth
    // interpreting.
    if let Some(trap) = payload.get("website").and_then(|v| v.as_str()) {
        if !trap.trim().is_empty() {
            tracing::info!(
                public_key = %public_key,
                "web-to-lead submission DROPPED — the hidden bot-trap field was filled"
            );
            return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
        }
    }
    // SUBMIT TIMER (kanban t_78dcb220): `form_ts` is stamped when the snippet renders. Absent
    // passes (older snippets); younger than 3 s or older than 2 h answers the ordinary success
    // shape and stores nothing.
    if !crate::form_guard::form_ts_ok(
        crate::form_guard::ts_from_json(payload.get("form_ts")).as_deref(),
    ) {
        tracing::info!(
            public_key = %public_key,
            "web-to-lead submission DROPPED — the submit timer was missing a human fill time"
        );
        return Ok((StatusCode::CREATED, Json(json!({ "status": "ok" }))));
    }
    // CONTRACT CONSTANT (2026-12-07): harvest the posted body through `security::lead_capture`.
    // A bad email/phone is refused with the fleet's sentence (422) while the visitor is on the
    // page, and every unmapped posted key is kept in `leads.custom_fields` under its own label —
    // never dropped. `public_key` is this door's own key and `website` is its bot trap — both skipped.
    let payload_obj = payload.as_object().cloned().unwrap_or_default();
    let harvested =
        crate::security::lead_capture::harvest(&payload_obj, &["public_key", "website"])
            .map_err(|(_, sentence)| AppError::UnprocessableEntity(sentence))?;
    let lead_name = match (harvested.first_name, harvested.last_name) {
        (Some(first), Some(last)) => format!("{first} {last}"),
        (Some(first), None) => first,
        (None, _) => String::new(),
    };
    let lead_email = harvested.email;
    // DISPOSABLE EMAIL (kanban t_78dcb220): a throwaway inbox now lands HELD in the Spam view
    // (see the spam score below) instead of a 422 — the visitor gets the ordinary success shape
    // and the owner finds it under Spam. The fleet's own probe domains are never blocked.
    let lead_phone = harvested.phone;
    let lead_company = harvested.business_name;
    let lead_website = harvested.website;
    let lead_custom_fields = harvested.custom_fields;
    // ── THE FORM IS THE ATTRIBUTION (David, 2026-10-01) ─────────────────────────────────────────
    // David: *"that lead form that snippet of code or lead form gets assigned to a tag when it's
    // created so that way they can connect it to their own personal landing page"* and *"they are
    // permanently assigned to that affiliate no cookies or anything"*.
    //
    // MEASURED BEFORE THIS: the config already HAD a `tag_ids` column and nothing ever read it. This
    // handler looked up the tenant and inserted the lead — that was all. So an affiliate could build a
    // form, embed it on their own landing page, and every lead it captured arrived UNTAGGED, with no
    // affiliate behind it and invisible to every affiliate view. The single step that makes the whole
    // model work did nothing at all.
    let cfg: Option<(Option<Vec<Uuid>>, Option<String>, Option<bool>)> = sqlx::query_as(
        "SELECT tag_ids, default_source, is_active FROM web_to_lead_configs WHERE public_key = $1",
    )
    .bind(public_key)
    .fetch_optional(&state.pool)
    .await?;
    let (tag_ids, default_source, is_active) = cfg.unwrap_or((None, None, None));
    if is_active == Some(false) {
        // An inactive form was still capturing leads.
        return Err(AppError::BadRequest("This form is switched off".into()));
    }
    // The plan's lead ceiling binds THIS door too, not only the panel's create (`lead_handler`).
    // Measured live 2026-10-17 before this line: a tenant on `capture-free` (max_leads 100) holding
    // 100 leads answered `POST /api/v1/web-to-lead` **201** and wrote a 101st row, so leaving it
    // ungated made the paid ceiling decorative. Same helper, same key — but the READER of this
    // refusal is the customer's own prospect, who must never be told about the workspace's plan.
    // `enforce_public_lead_limit` answers a neutral sentence (503) instead of the owner's 402
    // upsell; the panel's create keeps the upsell.
    features::enforce_public_lead_limit(&state, tenant_id, "max_leads").await?;
    let tag_ids: Vec<Uuid> = tag_ids.unwrap_or_default();

    // The affiliate anchor. One affiliate per customer (migration 069 makes that unique), so a tenant
    // resolves to at most one. Their USER id is what matters: `attribute_affiliate_on_tags` reads
    // `leads.created_by`, so a lead whose created_by is NULL can never be credited no matter how it
    // was tagged.
    let anchor: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, user_id FROM affiliates WHERE tenant_id = $1 AND is_active = true LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let affiliate_user: Option<Uuid> = anchor.as_ref().and_then(|(_, u)| *u);

    // Stamp the tag NAMES onto the lead — that is the shape `leads.tags` uses (a JSON array of names,
    // measured in lead_handler::assign_lead_tags) — and keep the IDS for the credit below.
    let tag_names: Vec<String> = if tag_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT name FROM tags WHERE id = ANY($1) ORDER BY name")
            .bind(&tag_ids)
            .fetch_all(&state.pool)
            .await?
    };
    let tags_json = serde_json::Value::Array(
        tag_names
            .iter()
            .map(|n| serde_json::Value::String(n.clone()))
            .collect(),
    );

    // A lead captured through an affiliate's form IS an affiliate lead — that is what the admin's
    // Affiliate Leads view reads (`source = 'affiliate'`). A direct capture keeps the form's own
    // default source and has no affiliate behind it, so it shows as unattributed / "system".
    let source = if affiliate_user.is_some() {
        "affiliate".to_string()
    } else {
        default_source
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "web".to_string())
    };

    // SPAM HOLD (kanban t_78dcb220): 2+ links, a throwaway email domain or repeated text saves
    // the lead FLAGGED for the Spam view — no alert, no webhook, no activity entry, no CoreSwift sync.
    let spam = {
        let mut texts: Vec<String> = vec![lead_name.clone()];
        if let Some(w) = lead_website.as_deref() {
            texts.push(w.to_string());
        }
        if let Some(c) = lead_company.as_deref() {
            texts.push(c.to_string());
        }
        for (k, v) in &lead_custom_fields {
            if matches!(
                k.as_str(),
                "utm_source"
                    | "utm_medium"
                    | "utm_campaign"
                    | "utm_content"
                    | "utm_term"
                    | "referrer_url"
            ) {
                continue;
            }
            if let Some(t) = v.as_str() {
                texts.push(t.to_string());
            }
        }
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        crate::form_guard::spam_reason(&refs, lead_email.as_deref())
    };
    let held = spam.is_some();

    let id = Uuid::new_v4();
    // F-B (2026-12-07): the lead and its CRM hand-off commit TOGETHER. The old flow inserted the
    // lead here and POSTed from a detached task, so a process that died between the two left the
    // lead in FunnelSwift with nothing anywhere saying its CRM contact was missing. The outbox row
    // is now written in this same transaction, and the sweeper is the only sender.
    let outbox_lead = crate::coreswift::LeadPayload {
        email: lead_email.clone(),
        phone: lead_phone.clone(),
        name: (!lead_name.is_empty()).then(|| lead_name.clone()),
        company: lead_company.clone(),
        tags: tag_names.clone(),
        source: Some("web_to_lead".to_string()),
        fields: lead_custom_fields.clone(),
        ..Default::default()
    };
    let outbox = if held {
        crate::coreswift::LeadEvent::Skipped("spam held")
    } else {
        crate::coreswift::lead_event(&state.pool, tenant_id, &outbox_lead).await
    };
    if let crate::coreswift::LeadEvent::Skipped(reason) = &outbox {
        if !held {
            crate::coreswift::record_sync(&state.pool, Some(id), "skipped", Some(reason)).await;
        }
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO leads (id, tenant_id, name, email, phone, company, website, source, status, created_by, tags, custom_fields, spam_held, spam_reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'new', $9, $10, $11, $12, $13)",
    )
    .bind(id)
    .bind(tenant_id)
    // A stranger filled this form: an over-long company or a pasted phone must not lose the lead
    // with a raw 500, so each value is cut to what its column holds instead of being refused
    // (`security::lead_fields::fit`). Measured live 2026-10-17: the 255/50 columns were
    // unguarded, so `POST /api/v1/leads` with a 300-character name answered 500.
    .bind(crate::security::lead_fields::fit(
        &lead_name,
        crate::security::lead_fields::TEXT_CHARS,
    ))
    .bind(crate::security::lead_fields::fit_opt(
        lead_email.as_deref(),
        crate::security::lead_fields::TEXT_CHARS,
    ))
    .bind(crate::security::lead_fields::fit_opt(
        lead_phone.as_deref(),
        crate::security::lead_fields::PHONE_CHARS,
    ))
    .bind(crate::security::lead_fields::fit_opt(
        lead_company.as_deref(),
        crate::security::lead_fields::TEXT_CHARS,
    ))
    .bind(crate::security::lead_fields::fit_opt(
        lead_website.as_deref(),
        crate::security::lead_fields::WEBSITE_CHARS,
    ))
    .bind(&source)
    .bind(affiliate_user)
    .bind(&tags_json)
    .bind(serde_json::Value::Object(lead_custom_fields))
    .bind(held)
    .bind(&spam)
    .execute(&mut *tx)
    .await?;
    // The row and the lead commit together (F-B). A queue failure is logged inside `enqueue_in_tx`
    // and leaves the capture intact rather than losing the lead over CRM plumbing.
    if let crate::coreswift::LeadEvent::Body { body, note } = &outbox {
        crate::coreswift::enqueue_in_tx(
            &mut tx,
            tenant_id,
            "lead",
            "lead.captured",
            Some(id),
            body,
            note.as_deref(),
        )
        .await;
    }
    tx.commit().await?;
    if held {
        // HELD (kanban t_78dcb220): stored, flagged, nothing else — no affiliate attribution, no
        // webhook, no activity entry, no CoreSwift hand-off.
        tracing::info!(
            tenant = %tenant_id,
            reason = spam.as_deref().unwrap_or(""),
            "web-to-lead submission HELD as spam"
        );
        return Ok((
            StatusCode::CREATED,
            Json(json!({
                "id": id.to_string(),
                "message": "Lead captured",
                "source": source,
                "tags": tag_names,
                "attributed_to_affiliate": false,
            })),
        ));
    }

    // THE KEYSTONE STEP: stamping the tag is what CREDITS the affiliate. Without this call the tag
    // would be pure decoration — the lead would carry it and no commission would ever exist.
    if !tag_ids.is_empty() {
        if let Err(e) =
            crate::tag_logic::attribute_affiliate_on_tags(&state.pool, id, &tag_ids).await
        {
            // The lead is already stored, so a failed credit must be loud rather than losing the lead.
            tracing::error!(
                lead_id = %id,
                error = %e,
                "web-to-lead: tag stored but affiliate attribution FAILED — this lead credits nobody"
            );
        }
    }

    // Outbound webhook delivery (kanban t_431faa99): `lead.created` fires the moment the lead row
    // exists, for every ACTIVE webhook in this workspace registered for `lead.created`.
    // Fire-and-forget on purpose — the visitor's submission is already stored and must not wait on
    // a third party that may be slow or gone.
    crate::webhooks::spawn(
        state.pool.clone(),
        tenant_id,
        crate::webhooks::LEAD_CREATED,
        crate::webhooks::lead_created(
            id,
            (!lead_name.is_empty()).then_some(lead_name.as_str()),
            lead_email.as_deref(),
            lead_phone.as_deref(),
            lead_company.as_deref(),
            Some(&source),
            &tag_names,
        ),
    );

    // Activity feed (best-effort): a web-to-lead post is a captured lead, so it appears on the
    // dashboard's Recent Activity with the door it arrived through. An affiliate-submitted form has
    // no signed-in user either, so the actor names the door rather than inventing a user id.
    crate::activity::lead_created(
        &state.pool,
        tenant_id,
        if affiliate_user.is_some() {
            "affiliate"
        } else {
            crate::activity::PUBLIC_ACTOR
        },
        id,
        lead_name.as_str(),
        Some(&source),
    )
    .await;

    // INBOUND CoreSwift push (fleet standard 2026-09-20 §R2): every captured opt-in must be able
    // to land in CoreSwift as a contact. The hand-off was queued in the SAME transaction as the
    // lead above (F-B), so this path never POSTs: the sweeper delivers it on the contract ladder.
    // A workspace whose switch is off (absent = off) has no row and nothing is sent.
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id.to_string(),
            "message": "Lead captured",
            "source": source,
            "tags": tag_names,
            "attributed_to_affiliate": affiliate_user.is_some() && !tag_ids.is_empty(),
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping(presentation: &str, extra: &[(&str, &str)]) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("presentation".into(), json!(presentation));
        m.insert("form_title".into(), json!("Get the guide"));
        for (k, v) in extra {
            m.insert((*k).into(), json!(*v));
        }
        Value::Object(m)
    }

    #[test]
    fn embed_builds_every_presentation_and_posts_only_to_funnelswift() {
        let id = Uuid::new_v4();
        let pk = Uuid::new_v4();
        let thanks = "\"Thanks\"".to_string();
        let redirect = String::new();

        let inline = build_embed_code(&id, &pk, &mapping("inline", &[]), &thanks, &redirect, None);
        assert!(inline.contains("https://funnelswift.net/api/v1/web-to-lead"));
        assert!(inline.contains("fetch(EP,{method:'POST'"));
        assert!(
            inline.contains("name=\"website\""),
            "honeypot is in the form"
        );
        assert!(!inline.contains("api.country.is"));

        let confirm = build_embed_code(
            &id,
            &pk,
            &mapping("age_gate", &[("gate_mode", "confirm")]),
            &thanks,
            &redirect,
            None,
        );
        assert!(confirm.contains("You must be 21+ to enter"));
        assert!(confirm.contains("googlebot"), "SEO bot is whitelisted");
        assert!(confirm.contains("name=\"website\""));

        let dob = build_embed_code(
            &id,
            &pk,
            &mapping("age_gate", &[("gate_mode", "dob")]),
            &thanks,
            &redirect,
            None,
        );
        assert!(
            dob.contains("computeAge"),
            "DOB variant computes age client-side"
        );
        assert!(dob.contains("name=\"website\""));

        let geo = build_embed_code(
            &id,
            &pk,
            &mapping("age_gate", &[("gate_mode", "geo")]),
            &thanks,
            &redirect,
            None,
        );
        assert!(
            geo.contains("api.country.is"),
            "geo variant does the IP lookup"
        );

        let slide = build_embed_code(
            &id,
            &pk,
            &mapping("slide_in", &[("slide_position", "bottom_left")]),
            &thanks,
            &redirect,
            None,
        );
        assert!(
            slide.contains("sms_consent"),
            "TCPA consent checkbox is present"
        );
        assert!(slide.contains("20000"), "20s idle trigger");
        assert!(slide.contains("scrollHeight"), "50% scroll trigger");
        assert!(
            slide.contains("left:16px;bottom:16px"),
            "position is honoured"
        );
        // The slide-in card container is named `fsw-wtl-<id>-card`, and its show/close handler must
        // reference THAT id (a prefix mismatch leaves `card` null and the trigger dead).
        assert!(
            slide.contains(&format!("fsw-wtl-{id}-card")),
            "card container id present"
        );
        assert!(
            slide.contains(&format!("getElementById('fsw-wtl-{id}-card')")),
            "card is referenced by its real id"
        );

        // The lead posts only to FunnelSwift's own door: exactly one POST, and no third-party hook.
        for code in [&inline, &confirm, &dob, &geo, &slide] {
            assert_eq!(
                code.matches("method:'POST'").count(),
                1,
                "one POST in: {code}"
            );
            assert!(!code.contains("webhook"), "no webhook in: {code}");
            assert!(!code.contains("zapier"), "no zapier in: {code}");
            assert!(!code.contains("hooks.slack"), "no slack in: {code}");
            assert!(code.contains("name=\"website\""), "honeypot in: {code}");
        }
    }

    #[test]
    fn reader_mode_renders_a_detecting_snippet_and_no_form() {
        let id = Uuid::new_v4();
        let pk = Uuid::new_v4();
        let thanks = "\"Thanks\"".to_string();
        let redirect = String::new();
        let mut m = serde_json::Map::new();
        m.insert("mode".into(), json!("reader"));
        m.insert("presentation".into(), json!("inline")); // ignored when mode=reader
        let code = build_embed_code(&id, &pk, &Value::Object(m), &thanks, &redirect, None);

        // The reader injects NO markup of its own — it never renders a form.
        assert!(!code.contains("<form"), "reader renders no form");
        // It posts only to FunnelSwift's own door, and keeps the request alive through a page nav.
        assert!(code.contains("https://funnelswift.net/api/v1/web-to-lead"));
        assert_eq!(
            code.matches("method:'POST'").count(),
            1,
            "one POST in: {code}"
        );
        assert!(
            code.contains("keepalive"),
            "survives the host form's own navigation"
        );
        // Auto-detection: type, autocomplete and label synonyms are all present.
        assert!(code.contains("type==='email'"));
        assert!(code.contains("'email address'"));
        assert!(code.contains("'given-name'"));
        assert!(code.contains("'first_name'"));
        // The reserved `website` bot-trap is NEVER posted as `website` — the reader maps it to the
        // non-reserved key `business domain` so a real business-domain field is not dropped.
        assert!(
            code.contains("website:'business domain'"),
            "website maps to the non-reserved key"
        );
        // No third-party hooks, no IP lookup.
        assert!(!code.contains("webhook"));
        assert!(!code.contains("zapier"));
        assert!(!code.contains("hooks.slack"));
        assert!(!code.contains("api.country.is"));

        // A form-mode mapping still renders the form (mode default is `form`).
        let form = build_embed_code(&id, &pk, &mapping("inline", &[]), &thanks, &redirect, None);
        assert!(form.contains("<form"), "form mode renders the form");
    }

    #[test]
    fn normalise_mode_defaults_to_form() {
        assert_eq!(normalise_mode(Some("reader")), "reader");
        assert_eq!(normalise_mode(Some("READER")), "reader");
        assert_eq!(normalise_mode(Some("form")), "form");
        assert_eq!(normalise_mode(None), "form");
        assert_eq!(normalise_mode(Some("")), "form");
        assert_eq!(normalise_mode(Some("banana")), "form");
    }

    #[test]
    fn cta_label_and_legal_modal_respect_override_then_default() {
        let id = Uuid::new_v4();
        let pk = Uuid::new_v4();
        let thanks = "\"Thanks\"".to_string();
        let redirect = String::new();

        // (1) A custom CTA replaces the hardcoded "Get started" button.
        let slide = build_embed_code(
            &id,
            &pk,
            &mapping("slide_in", &[("cta_text", "Get my 15% code")]),
            &thanks,
            &redirect,
            None,
        );
        assert!(slide.contains("Get my 15% code"), "custom CTA rendered");
        assert!(!slide.contains("Get started"), "hardcoded CTA replaced");

        // (2) The per-form override beats the account default (slide-in).
        let overridden = build_embed_code(
            &id,
            &pk,
            &mapping("slide_in", &[("legal_text", "FORM LEGAL OVERRIDE")]),
            &thanks,
            &redirect,
            Some("ACCOUNT DEFAULT LEGAL"),
        );
        assert!(overridden.contains("FORM LEGAL OVERRIDE"));
        assert!(!overridden.contains("ACCOUNT DEFAULT LEGAL"));
        assert!(
            overridden.contains("-legal-modal"),
            "slide-in renders the pop-up modal"
        );
        assert!(
            overridden.contains("Privacy Policy"),
            "privacy link present"
        );
        assert!(
            overridden.contains("Terms of Service"),
            "terms link present"
        );

        // (3) The age-gate also carries the legal line + modal, falling back to the default.
        let age_gate = build_embed_code(
            &id,
            &pk,
            &mapping("age_gate", &[("gate_mode", "confirm")]),
            &thanks,
            &redirect,
            Some("ACCOUNT DEFAULT LEGAL"),
        );
        assert!(age_gate.contains("ACCOUNT DEFAULT LEGAL"));
        assert!(
            age_gate.contains("-legal-modal"),
            "age-gate renders the modal"
        );

        // (4) Neither a default nor an override renders no legal line at all.
        let none = build_embed_code(
            &id,
            &pk,
            &mapping("slide_in", &[]),
            &thanks,
            &redirect,
            None,
        );
        assert!(!none.contains("-legal-modal"));
        assert!(!none.contains("Privacy Policy"));
        assert!(!none.contains("Terms of Service"));
    }
}
