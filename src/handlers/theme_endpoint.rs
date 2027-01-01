use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use uuid::Uuid;

/// `tier` for a catalogue id: `"free"` or `"premium"`.
type TierFn = fn(&str) -> &'static str;

/// Add `tier` + `locked` to every entry of a catalogue response, in place.
///
/// Every item is always returned — free users SEE the whole catalogue; premium
/// items simply carry `"locked": true` so the UI can badge them. `locked` can
/// only ever be true for a premium entry when the caller's plan does not grant
/// `premium_themes`. The existing payload keys are left untouched.
fn annotate_catalogue(
    items: &mut Value,
    premium_granted: bool,
    tier_of: TierFn,
    allowed: Option<&[String]>,
) {
    let Some(arr) = items.as_array_mut() else {
        return;
    };
    for item in arr.iter_mut() {
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let tier = tier_of(&id);
        // The plan's own whitelist (`plans.allowed_template_ids`) locks an entry the plan does not
        // include, exactly as the create/update gate refuses it — so the picker and the gate tell
        // one story. `None` (SQL NULL) restricts nothing.
        let outside_whitelist = allowed
            .map(|list| !list.iter().any(|a| a == &id))
            .unwrap_or(false);
        let locked = outside_whitelist || (tier == "premium" && !premium_granted);
        if let Some(obj) = item.as_object_mut() {
            obj.insert("tier".to_string(), json!(tier));
            obj.insert("locked".to_string(), json!(locked));
        }
        // Every `layout_blocks` entry carries `renders`: whether the public card's renderer
        // (`card_blocks::renders_type`) can draw it. The catalogue is a LOOK preview and has always
        // mixed block names from many design vocabularies; without this flag an API client cannot
        // tell a block the card draws from one it silently drops (kanban t_fc4d9e05 — a builder
        // copied this vocabulary onto a live card and every link block vanished).
        if let Some(blocks) = item.get_mut("layout_blocks").and_then(|v| v.as_array_mut()) {
            for block in blocks.iter_mut() {
                let ty = block
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                if let Some(b) = block.as_object_mut() {
                    b.insert(
                        "renders".to_string(),
                        json!(crate::card_blocks::renders_type(&ty)),
                    );
                }
            }
        }
    }
}

/// GET /api/v1/kinetic/themes — the full theme catalogue for the caller's plan.
///
/// The route already sits on the globally authenticated router
/// (`auth::global_auth::require_auth`), so a required `AuthUser` extractor is
/// used to compute `locked` from the caller's own plan.
pub async fn list_themes(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let granted = crate::features::premium_themes_granted(&state, tenant_id).await?;
    let mut items = json!([
        {
            "id": "cyber_dark",
            "name": "Cyber Dark",
            "primary": "#a855f7",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1e1b4b 50%, #311042 100%)",
            "colors": {
                "background": "linear-gradient(135deg, #0f172a 0%, #1e1b4b 50%, #311042 100%)",
                "card_bg": "rgba(255, 255, 255, 0.05)",
                "backdrop_filter": "blur(16px) saturate(180%)",
                "border": "1px solid rgba(168, 85, 247, 0.25)",
                "accent_glow": "0 0 25px rgba(168, 85, 247, 0.4)",
                "text": "#ffffff", "text_secondary": "#c4b5fd",
                "button_bg": "rgba(168, 85, 247, 0.25)", "button_text": "#ffffff",
                "card_shadow": "0 8px 32px rgba(0, 0, 0, 0.4), 0 0 0 1px rgba(168, 85, 247, 0.15)"
            }
        },
        {
            "id": "sunset_kinetic",
            "name": "Sunset Kinetic",
            "primary": "#ff4b2b",
            "gradient": "linear-gradient(45deg, #ff416c 0%, #ff4b2b 100%)",
            "colors": {
                "background": "linear-gradient(45deg, #180325 0%, #4a0e2e 50%, #7c1d23 100%)",
                "card_bg": "rgba(0, 0, 0, 0.2)",
                "backdrop_filter": "blur(12px)",
                "border": "1px solid rgba(255, 115, 92, 0.25)",
                "accent_glow": "0 10px 30px rgba(255, 75, 43, 0.5)",
                "text": "#ffffff", "text_secondary": "#ffe4e6",
                "button_bg": "rgba(255, 75, 43, 0.3)", "button_text": "#ffffff",
                "card_shadow": "0 8px 32px rgba(255, 75, 43, 0.25)"
            }
        },
        {
            "id": "emerald_glass",
            "name": "Emerald Glass",
            "primary": "#10b981",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "colors": {
                "background": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
                "card_bg": "rgba(6, 78, 59, 0.3)",
                "backdrop_filter": "blur(20px)",
                "border": "1px solid rgba(52, 211, 153, 0.25)",
                "accent_glow": "0 0 20px rgba(16, 185, 129, 0.35)",
                "text": "#ecfdf5", "text_secondary": "#a7f3d0",
                "button_bg": "rgba(16, 185, 129, 0.25)", "button_text": "#ecfdf5",
                "card_shadow": "0 8px 32px rgba(0, 0, 0, 0.3)"
            }
        },
        {
            "id": "midnight",
            "name": "Midnight",
            "primary": "#6366f1",
            "gradient": "linear-gradient(135deg, #1e1b4b, #312e81, #4c1d95)",
            "colors": {
                "background": "linear-gradient(135deg, #1e1b4b, #312e81, #4c1d95)",
                "card_bg": "rgba(255, 255, 255, 0.06)",
                "backdrop_filter": "blur(14px)",
                "border": "1px solid rgba(99, 102, 241, 0.2)",
                "accent_glow": "0 0 20px rgba(99, 102, 241, 0.35)",
                "text": "#ffffff", "text_secondary": "#c7d2fe",
                "button_bg": "rgba(99, 102, 241, 0.25)", "button_text": "#ffffff",
                "card_shadow": "0 8px 32px rgba(0, 0, 0, 0.35)"
            }
        },
        {
            "id": "ocean",
            "name": "Ocean",
            "primary": "#0ea5e9",
            "gradient": "linear-gradient(135deg, #0c4a6e, #0369a1, #0284c7)",
            "colors": {
                "background": "linear-gradient(135deg, #0c4a6e, #0369a1, #0284c7)",
                "card_bg": "rgba(14, 165, 233, 0.08)",
                "backdrop_filter": "blur(14px)",
                "border": "1px solid rgba(14, 165, 233, 0.2)",
                "accent_glow": "0 0 20px rgba(14, 165, 233, 0.3)",
                "text": "#ffffff", "text_secondary": "#bae6fd",
                "button_bg": "rgba(14, 165, 233, 0.25)", "button_text": "#ffffff",
                "card_shadow": "0 8px 32px rgba(0, 0, 0, 0.3)"
            }
        },
        {
            "id": "rose",
            "name": "Rose",
            "primary": "#ec4899",
            "gradient": "linear-gradient(135deg, #4c0519, #831843, #be185d)",
            "colors": {
                "background": "linear-gradient(135deg, #4c0519, #831843, #be185d)",
                "card_bg": "rgba(236, 72, 153, 0.08)",
                "backdrop_filter": "blur(14px)",
                "border": "1px solid rgba(236, 72, 153, 0.2)",
                "accent_glow": "0 0 20px rgba(236, 72, 153, 0.3)",
                "text": "#fce7f3", "text_secondary": "#fbcfe8",
                "button_bg": "rgba(236, 72, 153, 0.25)", "button_text": "#ffffff",
                "card_shadow": "0 8px 32px rgba(0, 0, 0, 0.3)"
            }
        },
        {
            "id": "gold_premium",
            "name": "Gold Premium",
            "primary": "#d97706",
            "gradient": "linear-gradient(135deg, #0f172a, #1c1105, #451a03)",
            "colors": {
                "background": "linear-gradient(135deg, #0f172a, #1c1105, #451a03)",
                "card_bg": "rgba(217, 119, 6, 0.08)",
                "backdrop_filter": "blur(14px)",
                "border": "1px solid rgba(245, 158, 11, 0.3)",
                "accent_glow": "0 0 30px rgba(245, 158, 11, 0.4)",
                "text": "#fffbeb", "text_secondary": "#fde68a",
                "button_bg": "linear-gradient(135deg, #d97706, #f59e0b)", "button_text": "#1c1105",
                "card_shadow": "0 8px 32px rgba(0,0,0,0.4)"
            }
        },
        {
            "id": "ghost_white",
            "name": "Ghost White",
            "primary": "#ffffff",
            "gradient": "linear-gradient(135deg, #f8fafc, #e2e8f0, #cbd5e1)",
            "colors": {
                "background": "linear-gradient(135deg, #ffffff, #f8fafc, #f1f5f9)",
                "card_bg": "rgba(255, 255, 255, 0.7)",
                "backdrop_filter": "blur(12px)",
                "border": "1px solid rgba(0, 0, 0, 0.08)",
                "accent_glow": "0 0 20px rgba(99, 102, 241, 0.2)",
                "text": "#0f172a", "text_secondary": "#475569",
                "button_bg": "#0f172a", "button_text": "#ffffff",
                "card_shadow": "0 4px 16px rgba(0, 0, 0, 0.06)"
            }
        }
    ]);
    annotate_catalogue(&mut items, granted, crate::features::theme_tier, None);
    Ok(Json(items))
}

/// GET /api/v1/kinetic/templates — the full template catalogue for the caller's plan.
pub async fn list_templates(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    let granted = crate::features::premium_themes_granted(&state, tenant_id).await?;
    let mut items = json!([
        // ==========================================
        // ARCHETYPE: DIGITAL BUSINESS CARD (5)
        // ==========================================
        {
            "id": "biz_executive",
            "name": "Executive",
            "type": "business_card",
            "category": "business_card",
            "niche": "C-Suite",
            "icon": "EX",
            "description": "Large centered avatar with dual-ring glow, prominent job title, 2×2 contact grid, glass bio snippet, LinkedIn+X row",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at 50% 25%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Executive Profile"},
                {"type":"title_block","headline":"CEO & Founder","subtitle":"@ SwiftSoftware"},
                {"type":"action_grid_2x2","items":[
                    {"icon":"📞","label":"Direct Line","action":"tel:"},
                    {"icon":"📅","label":"Schedule","action":"cal:"},
                    {"icon":"📧","label":"InMail","action":"mailto:"},
                    {"icon":"💼","label":"Portfolio","action":"link:"}
                ]},
                {"type":"glass_bio","content":"Building the next generation of multi-tenant SaaS platforms."},
                {"type":"social_strip","platforms":["linkedin","twitter"]}
            ]
        },
        {
            "id": "biz_creative",
            "name": "Creative Pro",
            "type": "business_card",
            "category": "business_card",
            "niche": "Design/Art",
            "icon": "CP",
            "description": "Split layout: colorful avatar left, title + tagline right, 3-column skill badges, portfolio link grid, Instagram+Dribbble",
            "preview_colors": ["#831843", "#ec4899", "#fce7f3"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 50%, #a21caf 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"profile_split","avatar":"left","headline":"Creative Director","tagline":"Visual Storyteller"},
                {"type":"skill_badges","items":["Branding","UI/UX","Motion","3D","Illustration"]},
                {"type":"portfolio_grid","columns":3,"items":[
                    {"label":"Behance","icon":"🎨"},
                    {"label":"Dribbble","icon":"🏀"},
                    {"label":"Vimeo","icon":"🎬"}
                ]},
                {"type":"social_strip","platforms":["instagram","dribbble","behance"]}
            ]
        },
        {
            "id": "biz_realestate",
            "name": "Real Estate Agent",
            "type": "business_card",
            "category": "business_card",
            "niche": "Real Estate",
            "icon": "RE",
            "description": "Professional photo + agency badge at top, large 'Schedule a Tour' CTA button, property count stat, office location map link, Zillow+Realtor links",
            "preview_colors": ["#0c1929", "#0ea5e9", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0369a1 50%, #0c1929 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"avatar","style":"rounded_square","size":"large","catchphrase":"Your Neighborhood Expert"},
                {"type":"stat_badge","value":"150+","label":"Homes Sold"},
                {"type":"cta_button_large","label":"Schedule a Tour","icon":"🏠","action":"cal:"},
                {"type":"location_card","address":"Serving Greater Metro Area","google_maps":true},
                {"type":"action_row_3","items":[
                    {"icon":"📞","label":"Call"},
                    {"icon":"📱","label":"Text"},
                    {"icon":"📧","label":"Email"}
                ]}
            ]
        },
        {
            "id": "biz_medical",
            "name": "Medical Practice",
            "type": "business_card",
            "category": "business_card",
            "niche": "Healthcare",
            "icon": "MD",
            "description": "Credentials-first layout with certification badges, condition badges, 'Book Appointment' primary CTA, insurance accepted strip, office hours block",
            "preview_colors": ["#022c22", "#10b981", "#ecfdf5"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"credentials_header","name":"Dr. Sarah Chen","title":"Board-Certified Dermatologist","badges":["MD","FAAD"]},
                {"type":"specialty_tags","items":["Cosmetic","Medical","Surgical","Pediatric"]},
                {"type":"cta_button_large","label":"Book Appointment","icon":"📅","action":"cal:"},
                {"type":"office_info","hours":"Mon-Fri 8am-6pm","phone":"(555) 123-4567"},
                {"type":"trust_strip","items":["🏥 Board Certified","💳 Most Insurance","⭐ 4.9 · 200+ Reviews"]}
            ]
        },
        {
            "id": "biz_startup",
            "name": "Tech Founder",
            "type": "business_card",
            "category": "business_card",
            "niche": "Startup",
            "icon": "TF",
            "description": "Minimalist: animated logo mark, 'Currently Building' tag, product link buttons (App Store, Web, GitHub), investor deck link, Twitter+LinkedIn+GitHub row",
            "preview_colors": ["#0f172a", "#6366f1", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #4c1d95 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"logo_mark","shape":"hexagon","initial":"S","catchphrase":"Building in Stealth"},
                {"type":"title_block","headline":"Developer & Founder","subtitle":"SaaS · AI · Automation"},
                {"type":"project_links","items":[
                    {"label":"Product Hunt","icon":"🚀","url":"https://"},
                    {"label":"GitHub","icon":"💻","url":"https://"},
                    {"label":"Pitch Deck","icon":"📊","url":"https://"}
                ]},
                {"type":"stat_row","items":[
                    {"value":"$2.4M","label":"Raised"},
                    {"value":"15k+","label":"Users"},
                    {"value":"42","label":"Team"}
                ]},
                {"type":"social_strip","platforms":["twitter","linkedin","github"]}
            ]
        },

        // ==========================================
        // ARCHETYPE: BIO LINK PAGE (5)
        // ==========================================
        {
            "id": "bio_creator",
            "name": "Content Creator",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "YouTuber/Streamer",
            "icon": "YT",
            "description": "Centered avatar with engagement ring, subscriber count pill, latest video embed slot, 5 stacked icon+label buttons, 'Join Community' CTA, all social platforms",
            "preview_colors": ["#1c1105", "#f59e0b", "#ffffff"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #451a03 0%, #78350f 50%, #1c1105 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"avatar","style":"circle_ring","size":"medium","catchphrase":"@YourChannel"},
                {"type":"follower_pill","count":"245K","platform":"YouTube"},
                {"type":"featured_media","media_type":"video","title":"🎬 Latest Upload","subtitle":"Why I Switched Tech Stacks"},
                {"type":"stacked_links","style":"icon_left","items":[
                    {"label":"Watch on YouTube","icon":"▶️","url":"#"},
                    {"label":"Join Discord","icon":"💬","url":"#"},
                    {"label":"Merch Store","icon":"👕","url":"#"},
                    {"label":"Sponsorships","icon":"🤝","url":"#"},
                    {"label":"Free Resources","icon":"📚","url":"#"}
                ]},
                {"type":"social_row","platforms":["youtube","twitter","instagram","tiktok","discord"]}
            ]
        },
        {
            "id": "bio_musician",
            "name": "Musician / Artist",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Music",
            "icon": "MU",
            "description": "Full-bleed album art background, artist name + genre tag, embedded music player slot, streaming platform grid (Spotify, Apple Music, SoundCloud), tour dates link, merch link",
            "preview_colors": ["#4c0519", "#ec4899", "#fce7f3"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 40%, #1a0510 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"hero_bg","image_slot":true,"overlay":"gradient"},
                {"type":"artist_header","name":"LUNA","genre":"Alt-Pop · Electronic"},
                {"type":"music_player","track":"New Release","album":"Midnight Sessions"},
                {"type":"streaming_grid","columns":4,"items":[
                    {"label":"Spotify","icon":"🟢"},
                    {"label":"Apple","icon":"🍎"},
                    {"label":"SoundCloud","icon":"☁️"},
                    {"label":"YouTube","icon":"▶️"}
                ]},
                {"type":"action_stack","items":[
                    {"label":"🎫 Tour Dates","url":"#"},
                    {"label":"👕 Official Merch","url":"#"},
                    {"label":"📸 Behind the Scenes","url":"#"}
                ]}
            ]
        },
        {
            "id": "bio_coach",
            "name": "Coach / Consultant",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Coaching",
            "icon": "CO",
            "description": "Trust-building header with credentials + photo, 'Book a Free Discovery Call' prominent CTA, testimonial rotator slot, 3 service tier link cards, Calendly embed link, newsletter signup",
            "preview_colors": ["#0f172a", "#6366f1", "#ffffff"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #1e1b4b 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Transform Your Life"},
                {"type":"title_block","headline":"Executive Coach","subtitle":"ICF Certified · 10+ Years"},
                {"type":"cta_button_large","label":"Book Free Discovery Call","icon":"📅","action":"cal:"},
                {"type":"service_cards","items":[
                    {"title":"1:1 Coaching","desc":"Personalized sessions","price":"From $250"},
                    {"title":"Group Program","desc":"Cohort-based 8 weeks","price":"From $997"},
                    {"title":"Keynote Speaking","desc":"Events & workshops","price":"Custom"}
                ]},
                {"type":"testimonial_slot","quote":"\"Changed the trajectory of my career\" — Forbes 30U30"},
                {"type":"social_strip","platforms":["linkedin","twitter","instagram"]}
            ]
        },
        {
            "id": "bio_shop",
            "name": "Online Store",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "eCommerce",
            "icon": "SH",
            "description": "Store logo at top, 'New Arrivals' featured product grid (3 products with images), discount code pill, category navigation links, cart/bookmark count badge, social proof strip",
            "preview_colors": ["#f8fafc", "#0f172a", "#ffffff"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #ffffff 0%, #f8fafc 50%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"store_header","logo_slot":true,"tagline":"Curated Lifestyle Goods"},
                {"type":"promo_pill","text":"🚚 Free Shipping Over $50"},
                {"type":"product_grid","columns":2,"items":[
                    {"label":"Ceramic Vase","price":"$38","badge":"NEW"},
                    {"label":"Linen Set","price":"$89","badge":"BEST"},
                    {"label":"Candle Trio","price":"$42","badge":"SALE"},
                    {"label":"Wall Art","price":"$64","badge":"ART"}
                ]},
                {"type":"stacked_links","style":"full_width","items":[
                    {"label":"🛍️ Shop All Products","url":"#"},
                    {"label":"⭐ Best Sellers","url":"#"},
                    {"label":"🎁 Gift Cards","url":"#"},
                    {"label":"📦 Track Order","url":"#"}
                ]},
                {"type":"trust_strip","items":["⭐ 4.8 · 2,500+ Reviews","🔒 Secure Checkout","📦 Easy Returns"]}
            ]
        },
        {
            "id": "bio_author",
            "name": "Author / Writer",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Writing",
            "icon": "AU",
            "description": "Book cover showcase (floating 3D tilt card), author bio excerpt, 'Latest Book' purchase link grid (Amazon, Barnes, local), newsletter subscribe form, podcast appearance links, socials",
            "preview_colors": ["#0f172a", "#d97706", "#fffbeb"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #451a03 50%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"book_showcase","cover_slot":true,"badge":"#1 Bestseller","title":"The Growth Playbook"},
                {"type":"bio_snippet","text":"Bestselling author of 3 books on product strategy and growth."},
                {"type":"purchase_grid","columns":3,"items":[
                    {"label":"Amazon","icon":"📦"},
                    {"label":"Barnes","icon":"📚"},
                    {"label":"Local","icon":"🏪"}
                ]},
                {"type":"email_capture","headline":"Get Chapter 1 Free","button":"Send It To Me"},
                {"type":"featured_links","items":[
                    {"label":"🎙️ Recent Podcast","url":"#"},
                    {"label":"✍️ Latest Article","url":"#"},
                    {"label":"📖 Reading List","url":"#"}
                ]},
                {"type":"social_strip","platforms":["twitter","linkedin","goodreads"]}
            ]
        },

        // ==========================================
        // ARCHETYPE: MICRO PAGE (5)
        // ==========================================
        {
            "id": "page_saas",
            "name": "SaaS Product",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "SaaS",
            "icon": "SA",
            "description": "Product logo + tagline hero, animated feature highlight grid (4 cards), pricing table (3 tiers), enterprise CTA, integration logos strip, testimonial carousel slot",
            "preview_colors": ["#1e1b4b", "#6366f1", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #4c1d95 50%, #1e1b4b 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"hero","headline":"Automate Your Entire Workflow","subtitle":"The no-code platform that connects all your tools. Launch automations in minutes.","cta_primary":"Start Free Trial","cta_secondary":"See How It Works"},
                {"type":"feature_grid","columns":2,"items":[
                    {"icon":"⚡","title":"Instant Sync","desc":"Real-time data flow between apps"},
                    {"icon":"🧩","title":"500+ Integrations","desc":"Connect every tool you use"},
                    {"icon":"🤖","title":"AI Copilot","desc":"Smart suggestions as you build"},
                    {"icon":"📊","title":"Live Analytics","desc":"See what's working in real time"}
                ]},
                {"type":"pricing_table","tiers":[
                    {"name":"Starter","price":"$29","features":["1,000 actions","5 workflows","Email support"]},
                    {"name":"Pro","price":"$99","features":["10,000 actions","Unlimited workflows","Priority support","AI features"]},
                    {"name":"Enterprise","price":"Custom","features":["Unlimited everything","SSO","Dedicated support","SLA"]}
                ]},
                {"type":"integration_strip","logos":["slack","github","jira","stripe","hubspot","salesforce"]},
                {"type":"trust_bar","text":"Trusted by 15,000+ teams · SOC 2 Type II · 99.99% uptime"}
            ]
        },
        {
            "id": "page_event",
            "name": "Event / Conference",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Events",
            "icon": "EV",
            "description": "Date+location header bar with countdown, keynote speaker photo grid (3 columns), schedule timeline (collapsible days), sponsor logo strip, 'Get Tickets' sticky CTA, venue map link",
            "preview_colors": ["#451a03", "#f59e0b", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #451a03 0%, #78350f 50%, #1c1105 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"event_header","date":"October 15-17, 2026","location":"San Francisco, CA","countdown":true},
                {"type":"cta_button_large","label":"Get Your Tickets","icon":"🎟️","action":"link:"},
                {"type":"speaker_grid","columns":3,"headline":"Featured Speakers","items":[
                    {"name":"Jane Smith","title":"CEO, TechCorp"},
                    {"name":"Mark Rivera","title":"VP Product, CloudCo"},
                    {"name":"Priya Patel","title":"CTO, DataFlow"},
                    {"name":"James Chen","title":"Founder, AI Labs"},
                    {"name":"Lisa Park","title":"Head of Design, UXCo"},
                    {"name":"Tom Wright","title":"Partner, VC Fund"}
                ]},
                {"type":"schedule_timeline","days":[{"day":"Day 1","events":["10am Keynote","1pm Workshops","5pm Networking"]},{"day":"Day 2","events":["9am Panels","2pm Demos","6pm Afterparty"]}]},
                {"type":"sponsor_strip","tiers":["Platinum","Gold","Silver"]}
            ]
        },
        {
            "id": "page_restaurant",
            "name": "Restaurant",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Food",
            "icon": "RS",
            "description": "Hero food photo carousel, cuisine type tags, 'Reserve a Table' + 'Order Online' dual CTA, hours block (today highlighted), menu highlight grid with photos, location+map embed, review rating badge",
            "preview_colors": ["#1c1105", "#d97706", "#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #451a03 0%, #1c1105 50%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hero_media","media_type":"carousel","images":3},
                {"type":"restaurant_header","name":"The Ember Room","cuisine":["Modern American","Craft Cocktails"],"rating":"4.8 ★ (340 reviews)"},
                {"type":"cta_row_dual", "cta_primary":"Reserve a Table","cta_secondary":"Order Online"},
                {"type":"hours_block","today":"Today: 5pm-11pm","week":[{"day":"Mon-Thu","hours":"5pm-10pm"},{"day":"Fri-Sat","hours":"5pm-11pm"},{"day":"Sun","hours":"11am-3pm"}]},
                {"type":"menu_highlights","columns":2,"items":[
                    {"name":"Truffle Pasta","price":"$28","img":true},
                    {"name":"Wagyu Burger","price":"$34","img":true},
                    {"name":"Scallops","price":"$32","img":true},
                    {"name":"Tiramisu","price":"$16","img":true}
                ]},
                {"type":"location_block","address":"42 Main St, Downtown","map_slot":true}
            ]
        },
        {
            "id": "page_agency",
            "name": "Agency Portfolio",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Agency",
            "icon": "AG",
            "description": "Bold value prop hero, client logo wall (auto-scrolling), case study cards (3 featured), services list with icons, 'Start a Project' inquiry form, team photo strip, office locations",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at 50% 30%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hero","headline":"We Build Digital Products That Scale","subtitle":"A full-service design & development studio for ambitious startups and enterprises.","cta_primary":"Start a Project","cta_secondary":"View Our Work"},
                {"type":"client_logos","style":"scrolling","clients":["Nike","Spotify","Airbnb","Stripe","Coinbase","Notion"]},
                {"type":"case_studies","headline":"Selected Work","items":[
                    {"title":"FinTech App Redesign","tags":["UX","Mobile","FinTech"],"result":"+240% engagement"},
                    {"title":"E-Commerce Platform","tags":["Web","Full-Stack"],"result":"$12M in first year"},
                    {"title":"AI Dashboard","tags":["AI","Data Viz"],"result":"Used by 50k analysts"}
                ]},
                {"type":"services_grid","items":[
                    {"icon":"🎨","title":"Brand & Design"},
                    {"icon":"💻","title":"Web Development"},
                    {"icon":"📱","title":"Mobile Apps"},
                    {"icon":"🤖","title":"AI & Automation"},
                    {"icon":"📈","title":"Growth Marketing"},
                    {"icon":"🔧","title":"DevOps & Infra"}
                ]},
                {"type":"cta_button_large","label":"Let's Work Together","icon":"✉️","action":"mailto:"}
            ]
        },
        {
            "id": "page_course",
            "name": "Online Course",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Education",
            "icon": "ED",
            "description": "Course title + instructor badge hero, curriculum accordion (module list), student testimonial rotator, 'What You'll Learn' bullet grid, pricing card with payment plan, 'Enroll Now' CTA, student count badge",
            "preview_colors": ["#022c22", "#10b981", "#ecfdf5"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"hero","headline":"Master Product Strategy","subtitle":"A 6-week cohort-based course. Learn frameworks used at top tech companies.","badge":"🏆 4,200+ Students Enrolled"},
                {"type":"instructor_card","name":"David Park","title":"Ex-Google PM, 3x Founder","avatar":true},
                {"type":"learning_outcomes","headline":"What You'll Learn","items":[
                    "Craft compelling product visions",
                    "Run effective user research sprints",
                    "Build data-driven roadmaps",
                    "Lead cross-functional teams",
                    "Ace PM interviews at FAANG"
                ]},
                {"type":"curriculum","modules":[
                    {"title":"Module 1: Foundations","lessons":4},
                    {"title":"Module 2: Discovery","lessons":5},
                    {"title":"Module 3: Strategy","lessons":6},
                    {"title":"Module 4: Execution","lessons":5},
                    {"title":"Module 5: Growth","lessons":4},
                    {"title":"Module 6: Leadership","lessons":3}
                ]},
                {"type":"pricing_card","price":"$1,497","installments":"3 x $499","includes":["Live sessions","Slack community","1:1 coaching","Certificate"]},
                {"type":"cta_button_large","label":"Enroll Now — Seats Filling","icon":"🚀","action":"link:"},
                {"type":"testimonial_slot","quote":"\"Best career investment I've ever made. Landed a PM role at Stripe.\" — Sarah L."}
            ]
        },

        // ==========================================
        // ARCHETYPE: MICRO PAGE — OFFER STYLE (5)
        // ==========================================
        {
            "id": "funnel_lead_magnet",
            "name": "Freebie Lead Magnet",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Lead Gen",
            "icon": "LM",
            "description": "Mockup image of the freebie (eBook/checklist preview), value bullets with checkmarks, compact email+name form, 'Download Instantly' CTA, privacy reassurance line, 'What's Inside' preview row",
            "preview_colors": ["#0f172a", "#6366f1", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #1e1b4b 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"media_preview","media_type":"image","label":"eBook Cover Mockup"},
                {"type":"value_props","headline":"The Ultimate Growth Playbook","bullets":[
                    "✅ 47-page actionable strategy guide",
                    "✅ 12 ready-to-use templates",
                    "✅ Case studies from $0 to $10M ARR",
                    "✅ Lifetime access + future updates"
                ]},
                {"type":"lead_form","fields":["name","email"],"button":"Send Me The Free Guide","button_style":"pulse"},
                {"type":"trust_line","text":"🔒 No spam. Unsubscribe anytime. Used by 35,000+ founders."}
            ]
        },
        {
            "id": "funnel_webinar",
            "name": "Webinar Registration",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Webinars",
            "icon": "WB",
            "description": "Live countdown timer to event, host photo + credentials, 3 key takeaways as icon cards, compact registration form (name+email), 'Save My Seat' CTA, calendar add link, 'Limited to 500 spots' urgency",
            "preview_colors": ["#451a03", "#f59e0b", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #451a03 0%, #78350f 50%, #1c1105 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"countdown_timer","target_date":"2026-08-15T14:00:00Z","label":"Live Masterclass Starts In"},
                {"type":"host_card","name":"Maria Gonzalez","title":"Growth Lead @ Notion","avatar":true},
                {"type":"takeaway_cards","headline":"You'll Walk Away With","items":[
                    {"icon":"📊","text":"A repeatable growth framework"},
                    {"icon":"🛠️","text":"The exact tools we use daily"},
                    {"icon":"📋","text":"30-day action plan template"}
                ]},
                {"type":"lead_form","fields":["name","email","company"],"button":"Save My Spot — It's Free","button_style":"pulse"},
                {"type":"urgency_badge","text":"⚠️ Only 87 spots remaining · Live on Aug 15"},
                {"type":"calendar_link","platform":"google","url":"https://"}
            ]
        },
        {
            "id": "funnel_flash_sale",
            "name": "Flash Sale / Offer",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "eCommerce",
            "icon": "FS",
            "description": "Strikethrough original price + bold sale price, animated countdown timer, product image gallery (swipeable), size/variant selector, 'Buy Now' big CTA, stock scarcity indicator, payment icons trust row",
            "preview_colors": ["#4c0519", "#ec4899", "#fce7f3"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 50%, #1a0510 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"countdown_timer","target_date":"2026-08-01T23:59:00Z","label":"Sale Ends In","style":"urgent"},
                {"type":"offer_header","original_price":"$199","sale_price":"$49","discount":"75% OFF","headline":"Premium Annual Plan"},
                {"type":"product_gallery","images":3,"swipeable":true},
                {"type":"variant_selector","options":["Monthly","Annual (Save 75%)","Lifetime"]},
                {"type":"cta_button_large","label":"Buy Now — $49","icon":"⚡","action":"checkout:","style":"pulse"},
                {"type":"scarcity_bar","text":"🔥 Only 124 left at this price · 47 people viewing"},
                {"type":"payment_strip","icons":["visa","mastercard","amex","paypal","applepay"]}
            ]
        },
        {
            "id": "funnel_waitlist",
            "name": "Product Waitlist",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Launch",
            "icon": "WL",
            "description": "Product teaser image/animation, 'Coming Q4 2026' badge, early access benefit bullets, email-only form (super low friction), 'Join the Waitlist' CTA, referral counter ('You're #X in line'), social share buttons, founding member perks list",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at 50% 30%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"teaser_image","label":"Product Preview","animated":true},
                {"type":"coming_soon_badge","text":"Launching Q4 2026 · Be First in Line"},
                {"type":"headline","text":"The Future of Team Collaboration","subtitle":"A workspace that thinks with you. Powered by AI."},
                {"type":"perk_list","headline":"Founding Member Perks","items":[
                    "🎖️ Lifetime discount (50% off forever)",
                    "🔮 Early access to beta features",
                    "💬 Private Slack with the founders",
                    "🎁 Swag pack shipped to your door"
                ]},
                {"type":"lead_form","fields":["email"],"button":"Join 8,400+ on the Waitlist","button_style":"pulse"},
                {"type":"referral_counter","text":"You'll be #8,421 in line"},
                {"type":"social_share","platforms":["twitter","linkedin","facebook"],"message":"I just joined the waitlist for @ProductName! 🚀"}
            ]
        },
        {
            "id": "funnel_survey",
            "name": "Quiz / Assessment",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Engagement",
            "icon": "QZ",
            "description": "Quiz title with curiosity hook, progress bar (Step 1 of 5), first question preview (multiple choice), 'Start the Quiz' big CTA, 'Takes 2 minutes' time badge, result preview teaser ('Get your personalized report'), trust badges",
            "preview_colors": ["#0c1929", "#0ea5e9", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #0c4a6e, #0369a1, #0284c7)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"quiz_header","headline":"What's Your Leadership Style?","subtitle":"Discover your unique leadership archetype in 2 minutes.","difficulty":"5 questions · 2 min"},
                {"type":"progress_bar","current":0,"total":5},
                {"type":"question_preview","text":"When facing a team conflict, you typically:","options":["Mediate between parties","Make a quick decision","Gather more data","Delegate to a lead"]},
                {"type":"cta_button_large","label":"Start the Free Assessment","icon":"🧠","action":"start_quiz:","style":"pulse"},
                {"type":"result_teaser","headline":"Your Personalized Report Includes:","items":["Your leadership archetype","Strengths breakdown","Growth opportunities","Team communication guide"]},
                {"type":"trust_strip","items":["🏆 50,000+ assessments taken","📊 Research-backed","🔒 Results private"]}
            ]
        },

        // ==========================================
        // ARCHETYPE: MICRO PAGE — HERO STYLE (5)
        // ==========================================
        {
            "id": "hero_brand",
            "name": "Brand Launch",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Brand",
            "icon": "BR",
            "description": "Full-screen gradient + animated logo reveal, brand tagline, 'Coming Soon' with launch date, email capture for early access, social media follow row, press kit download link",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at 50% 30%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hero","headline":"A New Era of Productivity","subtitle":"We're reimagining how teams work together.","cta_primary":"Get Early Access","cta_secondary":"Learn More","logo_slot":true},
                {"type":"email_capture","headline":"Be the first to know","button":"Notify Me"},
                {"type":"countdown_timer","target_date":"2026-09-01T00:00:00Z","label":"Launching In"},
                {"type":"social_row","platforms":["twitter","linkedin","instagram","youtube"]}
            ]
        },
        {
            "id": "hero_app",
            "name": "App Download",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Mobile App",
            "icon": "AP",
            "description": "Phone mockup (center, angled), app name + rating stars, feature bullet points (left), 'Download on App Store' + 'Get on Google Play' dual store badges, QR code for instant download, '4.9 ★ · 2M+ Downloads' social proof",
            "preview_colors": ["#0f172a", "#6366f1", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #4c1d95 50%, #1e1b4b 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"hero_split","media":"phone_mockup","headline":"Your Wallet, Smarter.","subtitle":"Track spending, save automatically, and invest your spare change. The app 2 million people trust.","rating":"4.9 ★"},
                {"type":"feature_bullets","items":[
                    {"icon":"🔔","text":"Smart notifications that actually help"},
                    {"icon":"📊","text":"Beautiful spending insights"},
                    {"icon":"🤖","text":"AI-powered savings goals"},
                    {"icon":"🔒","text":"Bank-level security, always"}
                ]},
                {"type":"store_badges","apps":["app_store","google_play"],"qr_code":true},
                {"type":"trust_bar","text":"⭐ 4.9 · 2M+ Downloads · Featured by Apple · SOC 2 Certified"}
            ]
        },
        {
            "id": "hero_community",
            "name": "Community Hub",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Community",
            "icon": "CM",
            "description": "Member avatar mosaic (overlapping circles), community name + member count, 'Join X,000+ members' headline, benefit tiles (networking, resources, events), 'Apply to Join' CTA, featured member quote, platform logos (Discord, Slack, Circle)",
            "preview_colors": ["#0c1929", "#0ea5e9", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #0c4a6e, #0369a1, #0284c7)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"avatar_mosaic","count":12,"label":"+ 15,000 members"},
                {"type":"hero","headline":"Join the Largest Design Community","subtitle":"Connect with 15,000+ designers, get feedback on your work, and land your next role.","cta_primary":"Apply to Join","cta_secondary":"See What's Inside"},
                {"type":"benefit_grid","columns":3,"items":[
                    {"icon":"🤝","text":"Mentorship matching"},
                    {"icon":"📂","text":"Portfolio reviews"},
                    {"icon":"💼","text":"Job board access"},
                    {"icon":"🎓","text":"Weekly workshops"},
                    {"icon":"🌍","text":"Local meetups"},
                    {"icon":"📚","text":"Resource library"}
                ]},
                {"type":"testimonial_slot","quote":"\"Got my dream job at Figma through a connection in this community.\" — Alex K."},
                {"type":"platform_badges","platforms":["discord","slack","circle"]}
            ]
        },
        {
            "id": "hero_portfolio",
            "name": "Personal Portfolio",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Portfolio",
            "icon": "PF",
            "description": "Full-bleed hero image, name + role title large, 3-column project cards with hover previews, skill tag cloud, 'Available for hire' badge, contact form or Calendly link, resume download button",
            "preview_colors": ["#0f172a", "#d97706", "#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #451a03 50%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hero","headline":"Hi, I'm Jordan.","subtitle":"Full-stack engineer & open source contributor. I build tools that developers love.","badge":"🟢 Available for new projects","cta_primary":"View My Work","cta_secondary":"Download Resume"},
                {"type":"project_grid","columns":3,"headline":"Featured Projects","items":[
                    {"title":"OpenAPI CLI","desc":"5.2k ★ on GitHub","tags":["Rust","CLI"]},
                    {"title":"Design System","desc":"Used by 3 startups","tags":["React","Storybook"]},
                    {"title":"AI Copilot","desc":"#1 Product of the Week","tags":["Python","LLM"]}
                ]},
                {"type":"skill_cloud","items":["Rust","TypeScript","React","Python","AWS","Docker","Kubernetes","GraphQL","Postgres","Redis","Terraform","Next.js"]},
                {"type":"cta_button_large","label":"Let's Build Something","icon":"💬","action":"cal:"},
                {"type":"social_strip","platforms":["github","twitter","linkedin","stackoverflow"]}
            ]
        },
        {
            "id": "hero_nonprofit",
            "name": "Nonprofit / Cause",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Nonprofit",
            "icon": "NP",
            "description": "Impact stat banner (lives changed, dollars raised), mission statement hero, 'Donate Now' primary CTA + 'Volunteer' secondary, progress bar for current campaign ($X of $Y raised), impact photo gallery, partner logo strip, newsletter signup",
            "preview_colors": ["#022c22", "#10b981", "#ecfdf5"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"impact_stats","items":[
                    {"value":"12,400+","label":"Lives Changed"},
                    {"value":"$3.2M","label":"Raised"},
                    {"value":"34","label":"Countries"}
                ]},
                {"type":"hero","headline":"Clean Water for Every Community","subtitle":"We're on a mission to bring sustainable water solutions to communities that need them most.","cta_primary":"Donate Now","cta_secondary":"Become a Volunteer"},
                {"type":"progress_bar","label":"Current Campaign","current":74250,"goal":100000,"prefix":"$"},
                {"type":"impact_gallery","columns":4,"images":4,"caption":"See your impact in action"},
                {"type":"partner_strip","logos":["unicef","redcross","who","gatesfoundation"]},
                {"type":"email_capture","headline":"Get Impact Updates","button":"Subscribe"}
            ]
        },

        // ==========================================
        // DAVID'S INDUSTRY TARGETS — REAL ESTATE, CREATORS, E-COMMERCE,
        // LOCAL SERVICES, B2B SAAS/AGENCY/FREELANCE
        // ==========================================

        // --- REAL ESTATE: Property Showcase + Luxury Agent ---
        {
            "id": "realestate_showcase",
            "name": "Property Showcase",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Real Estate",
            "icon": "PR",
            "description": "Swipeable property photo carousel, Beds/Baths/Price spec pills, 'Schedule Showing' booking widget, agent contact card, school/walk-score grid, 'Just Listed' urgency badge",
            "preview_colors": ["#0c1929", "#0ea5e9", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0369a1 50%, #0c1929 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"urgency_badge","text":"🔥 Just Listed · 2 hours ago"},
                {"type":"hero_media","media_type":"carousel","images":4},
                {"type":"property_specs","items":[{"icon":"🛏️","value":"4","label":"Beds"},{"icon":"🚿","value":"3","label":"Baths"},{"icon":"📐","value":"2,400","label":"Sq Ft"},{"icon":"💰","value":"$875K","label":"Price"}]},
                {"type":"cta_row_dual","cta_primary":"📅 Schedule Showing","cta_secondary":"💬 Text Agent"},
                {"type":"agent_contact_card","name":"Marcus Chen","title":"Luxury Home Specialist","phone":"(555) 234-5678","avatar":true},
                {"type":"feature_grid","columns":2,"items":[{"icon":"🏫","title":"Top Schools","desc":"Rated 9/10 GreatSchools"},{"icon":"🚇","title":"Walk Score","desc":"91 · Walker's Paradise"},{"icon":"🛒","title":"Nearby","desc":"5 min to downtown"},{"icon":"📈","title":"Appreciation","desc":"+12% YoY in area"}]},
                {"type":"trust_bar","text":"🏆 #1 Agent in Metro Area · 150+ Homes Sold · 4.9 ★"}
            ]
        },
        {
            "id": "biz_realestate_luxury",
            "name": "Luxury Agent Card",
            "type": "business_card",
            "category": "business_card",
            "niche": "Luxury Real Estate",
            "icon": "LX",
            "description": "Frosted-glass overlay on headshot, 'Available Now' status dot, champagne gold borders, 2×2 marble-textured action grid, Zillow/Realtor profile badges, luxury sales stat counter",
            "preview_colors": ["#1c1105", "#d97706", "#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #0f172a 50%, #1e1b4b 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"avatar","style":"frosted_glass","size":"large","catchphrase":"Your Luxury Expert","status":"available"},
                {"type":"title_block","headline":"Victoria Sterling","subtitle":"Global Luxury Property Advisor"},
                {"type":"stat_row","items":[{"value":"$340M+","label":"Sold"},{"value":"12","label":"Years Exp"},{"value":"4.9★","label":"Rating"}]},
                {"type":"action_grid_2x2","items":[{"icon":"📞","label":"Private Line","action":"tel:"},{"icon":"📅","label":"Private Tour","action":"cal:"},{"icon":"🏠","label":"My Listings","action":"link:"},{"icon":"💎","label":"Off Market","action":"link:"}]},
                {"type":"profile_links","items":[{"label":"Zillow Profile","icon":"🏡"},{"label":"Realtor.com","icon":"🏘️"}]},
                {"type":"social_strip","platforms":["linkedin","instagram"]}
            ]
        },

        // --- CREATORS & COACHES: Creator Hub ---
        {
            "id": "creator_hub",
            "name": "Creator Hub",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Creator/Coach",
            "icon": "CH",
            "description": "Mesh-gradient hero, centered avatar with live pulsing ring + 'Live Now' indicator, high-visibility lead magnet card with glow animation, embedded video hook player, 1-click calendar, testimonial pill badges, bold gradient CTA",
            "preview_colors": ["#4c0519", "#ec4899", "#fce7f3"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 40%, #1a0510 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"avatar","style":"pulse_ring","size":"large","catchphrase":"@creatormaster · Live Now","status":"live"},
                {"type":"title_block","headline":"Master Your Craft","subtitle":"I help ambitious creators build 6-figure businesses."},
                {"type":"cta_button_large","label":"Download Free Strategy Guide","icon":"📘","action":"download:","style":"pulse"},
                {"type":"featured_media","media_type":"video","title":"▶️ Watch: My Exact Growth System","subtitle":"12-minute deep dive"},
                {"type":"stat_row","items":[{"value":"500K+","label":"Followers"},{"value":"3,200+","label":"Students"},{"value":"120","label":"Countries"}]},
                {"type":"testimonial_slot","quote":"\"Sarah's framework 5x'd my email list in 30 days.\" — Mark T."},
                {"type":"service_cards","items":[{"title":"The Accelerator","desc":"12-week group program"},{"title":"1:1 Coaching","desc":"Bi-weekly strategy calls"},{"title":"Template Vault","desc":"50+ done-for-you assets"}]},
                {"type":"cta_button_large","label":"Book Your 1-on-1 Strategy Call","icon":"📅","action":"cal:","style":"pulse"},
                {"type":"social_row","platforms":["youtube","twitter","instagram","tiktok","linkedin"]}
            ]
        },

        // --- E-COMMERCE: Boutique Storefront ---
        {
            "id": "ecom_boutique",
            "name": "Boutique Storefront",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Fashion/Beauty",
            "icon": "BT",
            "description": "Editorial hero banner with model photo, product tiles with Quick-Add, flash sale countdown ticker, multi-SKU variant selector, single-step checkout CTA, trust badges (free shipping, returns, secure checkout)",
            "preview_colors": ["#f8fafc", "#0f172a", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #ffffff 0%, #f8fafc 50%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"countdown_timer","target_date":"2026-08-02T23:59:00Z","label":"Summer Collection · Ends In","style":"urgent"},
                {"type":"hero","headline":"The Summer Edit","subtitle":"Effortless style for the season ahead. New arrivals dropping weekly.","cta_primary":"Shop New Arrivals","cta_secondary":"View Lookbook","image_slot":true},
                {"type":"product_grid","columns":2,"items":[{"label":"Linen Blazer","price":"$128","badge":"NEW","img":true},{"label":"Silk Cami","price":"$68","badge":"TREND","img":true},{"label":"Wide-Leg Pant","price":"$98","badge":"BEST","img":true},{"label":"Oversized Tee","price":"$45","badge":"SALE","img":true}]},
                {"type":"promo_pill","text":"✨ Buy 2+ items — save 15% with code SUMMER15"},
                {"type":"variant_selector","options":["XS","S","M","L","XL","XXL"]},
                {"type":"cta_button_large","label":"Shop All — Free Shipping","icon":"🛍️","action":"link:","style":"pulse"},
                {"type":"trust_strip","items":["📦 Free Shipping $50+","↩️ 30-Day Returns","🔒 Secure Checkout","⭐ 4.9 · 8,500+ Reviews"]}
            ]
        },

        // --- LOCAL SERVICES: Pro Card + Salon/Clinic ---
        {
            "id": "biz_local_service",
            "name": "Local Service Pro",
            "type": "business_card",
            "category": "business_card",
            "niche": "Local Services",
            "icon": "LS",
            "description": "Dark slate + cyan accent, instant one-tap action row (Call, Directions, Book), 'Open Now' live status badge, verified Google review stars, service menu cards with pricing, business hours block",
            "preview_colors": ["#0f172a", "#06b6d4", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1e293b 50%, #0f172a 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Open Now · Closes 8pm"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Premium Auto Detailing"},
                {"type":"title_block","headline":"Elite Auto Spa","subtitle":"★★★★★ 5.0 · 340 reviews"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Tap to Call","action":"tel:"},{"icon":"🗺️","label":"Directions","action":"maps:"},{"icon":"📅","label":"Book Now","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Full Detail","desc":"Interior + Exterior","price":"From $199"},{"title":"Express Wash","desc":"30-min turnaround","price":"From $39"},{"title":"Ceramic Coat","desc":"5-year protection","price":"From $899"},{"title":"Paint Correction","desc":"Showroom finish","price":"From $499"}]},
                {"type":"hours_block","today":"Today: 8am-8pm","week":[{"day":"Mon-Fri","hours":"8am-8pm"},{"day":"Sat","hours":"9am-6pm"},{"day":"Sun","hours":"10am-4pm"}]},
                {"type":"review_strip","rating":"5.0","count":340,"source":"Google","quotes":["\"Best detail in the city!\" — James R.","\"My car looks brand new\" — Lisa M."]},
                {"type":"cta_button_large","label":"Book Your Appointment","icon":"📅","action":"cal:"}
            ]
        },
        {
            "id": "biz_salon_clinic",
            "name": "Salon / Clinic Card",
            "type": "business_card",
            "category": "business_card",
            "niche": "Beauty/Health",
            "icon": "SC",
            "description": "Clean white design, practitioner photo + credentials, instant booking, service accordion (hair/nails/skin), 'Open Now' live status, verified Google review badge strip, location map pin link",
            "preview_colors": ["#f8fafc", "#8b5cf6", "#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #ffffff 0%, #faf5ff 50%, #f3e8ff 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Board-Certified Specialist"},
                {"type":"title_block","headline":"Glow Aesthetics Studio","subtitle":"Advanced Skincare & Laser · Est. 2018"},
                {"type":"cta_button_large","label":"Book Appointment","icon":"📅","action":"cal:"},
                {"type":"hours_badge","status":"open","text":"🟢 Open Now · Until 7pm"},
                {"type":"service_cards","items":[{"title":"HydraFacial","desc":"60 min · Deep cleanse","price":"$185"},{"title":"Laser Treatment","desc":"45 min · Full face","price":"$350"},{"title":"Chemical Peel","desc":"30 min · 3 levels","price":"$150"},{"title":"Microneedling","desc":"90 min · With PRP","price":"$425"}]},
                {"type":"review_strip","rating":"4.9","count":520,"source":"Google","quotes":["\"Amazing results!\" — Sarah K.","\"My skin has never looked better\" — Rachel D."]},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"🗺️","label":"Map","action":"maps:"},{"icon":"📸","label":"Gallery","action":"link:"}]},
                {"type":"social_strip","platforms":["instagram","facebook"]}
            ]
        },

        // --- B2B SAAS & AGENCY: Founder Card + Tech Agency + Freelancer ---
        {
            "id": "biz_saas_founder",
            "name": "SaaS Founder Card",
            "type": "business_card",
            "category": "business_card",
            "niche": "B2B SaaS",
            "icon": "SF",
            "description": "Dark mesh-gradient canvas, terminal-style typography, background grid lines, vCard download, calendar booking, live metric counters ($4.2M ARR, 50K+ Users, NPS 94), case study highlight, interactive lead capture form",
            "preview_colors": ["#0f172a", "#6366f1", "#c7d2fe"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #0f172a 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"logo_mark","shape":"hexagon","initial":"S","catchphrase":"Scale. Automate. Grow."},
                {"type":"title_block","headline":"David Park","subtitle":"Founder & CEO · SwiftSoftware"},
                {"type":"stat_row","items":[{"value":"$4.2M","label":"ARR"},{"value":"50K+","label":"Users"},{"value":"94","label":"NPS"}]},
                {"type":"action_grid_2x2","items":[{"icon":"💾","label":"Save vCard","action":"download:"},{"icon":"📅","label":"Schedule Call","action":"cal:"},{"icon":"📊","label":"Pitch Deck","action":"link:"},{"icon":"💻","label":"Live Demo","action":"link:"}]},
                {"type":"case_studies","headline":"Case Study","items":[{"title":"Enterprise Client","result":"300% ROI in 6 months"}]},
                {"type":"lead_form","fields":["name","email","company"],"button":"Let's Talk","button_style":"pulse"},
                {"type":"social_strip","platforms":["linkedin","twitter","github"]}
            ]
        },
        {
            "id": "page_agency_tech",
            "name": "Tech Agency Page",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Tech Agency",
            "icon": "TA",
            "description": "Terminal-style code block animation hero, live metric dashboard counters, case study cards with before/after metrics, ROI calculator placeholder, tech stack badge strip, 'Start a Project' CTA",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "mini-page",
            "gradient": "radial-gradient(circle at 50% 30%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hero","headline":"We Build Software That Wins","subtitle":"Full-stack development agency. Rust, React, AI. Zero-fluff engineering for startups that ship.","cta_primary":"Start a Project","cta_secondary":"See Case Studies"},
                {"type":"stat_row","items":[{"value":"$120M+","label":"Client Revenue"},{"value":"47","label":"Products Shipped"},{"value":"14","label":"Years Building"},{"value":"98%","label":"Client Retention"}]},
                {"type":"case_studies","headline":"Recent Work","items":[{"title":"FinTech Platform","result":"$12M Series A, 45K users in 90d","tags":["Rust","React","AWS"]},{"title":"AI SaaS","result":"$3.2M ARR, acquired in 14mo","tags":["Python","LLM","GCP"]},{"title":"E-Commerce","result":"2.1M visits/mo, 99.9% uptime","tags":["Next.js","Postgres","K8s"]}]},
                {"type":"cta_button_large","label":"Book a Strategy Session","icon":"🚀","action":"cal:","style":"pulse"},
                {"type":"integration_strip","logos":["rust","typescript","react","python","aws","docker","kubernetes","postgres","redis","terraform"]},
                {"type":"lead_form","fields":["name","email","company","budget"],"button":"Get Free Tech Assessment","button_style":"pulse"},
                {"type":"trust_bar","text":"🔐 SOC 2 · ISO 27001 · 14-Year Track Record · US-Based Team"}
            ]
        },
        {
            "id": "biz_freelancer",
            "name": "Freelancer Card",
            "type": "business_card",
            "category": "business_card",
            "niche": "Freelance",
            "icon": "FL",
            "description": "Clean minimal card, availability toggle + hourly rate badge, skill tag cloud, portfolio preview links, downloadable CV, calendar booking, Upwork/Fiverr verification badges",
            "preview_colors": ["#0f172a", "#10b981", "#ecfdf5"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b 0%, #0f172a 70%)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","status":"available","catchphrase":"🟢 Available for Projects"},
                {"type":"title_block","headline":"Alex Rivera","subtitle":"Senior Full-Stack Developer"},
                {"type":"stat_row","items":[{"value":"$125/hr","label":"Rate"},{"value":"8+","label":"Years Exp"},{"value":"32","label":"Projects"}]},
                {"type":"skill_cloud","items":["React","TypeScript","Node.js","Postgres","AWS","Docker","GraphQL","Next.js"]},
                {"type":"action_grid_2x2","items":[{"icon":"📄","label":"Download CV","action":"download:"},{"icon":"📅","label":"Book a Call","action":"cal:"},{"icon":"💼","label":"Portfolio","action":"link:"},{"icon":"✉️","label":"Send Email","action":"mailto:"}]},
                {"type":"profile_links","items":[{"label":"Upwork · Top Rated","icon":"🟢"},{"label":"GitHub · 1.2k ★","icon":"⭐"}]},
                {"type":"social_strip","platforms":["github","linkedin","twitter","stackoverflow"]}
            ]
        },

        // ==========================================
        // DAVID'S BUSINESS CATEGORIES — Marketing, Multimedia,
        // SaaS, Investing/VC, Local Services
        // ==========================================

        // --- MARKETING ---
        {
            "id": "biz_marketer_growth",
            "name": "Growth Marketer",
            "type": "business_card",
            "category": "business_card",
            "niche": "Marketing",
            "icon": "GM",
            "description": "Bold gradient card with campaign stat highlights, stacked case study results, email capture for lead magnet, Calendly booking, newsletter subscriber badge, LinkedIn+X row",
            "preview_colors": ["#451a03", "#f59e0b", "#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #451a03 0%, #78350f 50%, #1c1105 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Growth @ Scale"},
                {"type":"title_block","headline":"Jordan Miles","subtitle":"Performance Marketing Strategist"},
                {"type":"stat_row","items":[{"value":"$47M+","label":"Ad Spend Managed"},{"value":"3.2x","label":"Avg ROAS"},{"value":"120+","label":"Campaigns"}]},
                {"type":"case_studies","headline":"Featured Results","items":[{"title":"DTC Brand Launch","result":"$2.1M revenue in 90 days"},{"title":"SaaS Scale-Up","result":"CAC down 64%, LTV up 2.8x"}]},
                {"type":"action_grid_2x2","items":[{"icon":"📅","label":"Strategy Call","action":"cal:"},{"icon":"📊","label":"Case Studies","action":"link:"},{"icon":"📧","label":"Newsletter","action":"link:"},{"icon":"💾","label":"Save Contact","action":"download:"}]},
                {"type":"social_strip","platforms":["linkedin","twitter"]}
            ]
        },
        {
            "id": "page_marketing_agency",
            "name": "Marketing Agency",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Marketing Agency",
            "icon": "MA",
            "description": "Big results hero with revenue stats, service tiers (SEO, PPC, Social, Email, Creative), client logo wall, case study carousel, 'Get a Free Audit' lead capture CTA",
            "preview_colors": ["#0f172a", "#f59e0b", "#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #451a03 50%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hero","headline":"We Scale Brands That Matter","subtitle":"Full-stack performance marketing agency. Paid ads, SEO, email, creative — all under one roof.","cta_primary":"Get a Free Audit","cta_secondary":"See Our Work"},
                {"type":"stat_row","items":[{"value":"$120M+","label":"Client Revenue"},{"value":"85+","label":"Brands Scaled"},{"value":"4.8x","label":"Avg ROAS"},{"value":"14","label":"Awards"}]},
                {"type":"service_cards","items":[{"title":"Paid Ads","desc":"Meta, Google, TikTok"},{"title":"SEO & Content","desc":"Organic growth engine"},{"title":"Email & SMS","desc":"Retention + LTV"},{"title":"Creative Studio","desc":"Ad creatives that convert"}]},
                {"type":"client_logos","style":"scrolling","clients":["Nike","Airbnb","Shopify","Notion","Stripe"]},
                {"type":"case_studies","headline":"Recent Wins","items":[{"title":"E-Comm Scale","result":"$12M → $47M in 12mo"},{"title":"App Install Campaign","result":"2.3M installs, $1.42 CPI"}]},
                {"type":"lead_form","fields":["name","email","company","budget"],"button":"Get Free Marketing Audit","button_style":"pulse"},
                {"type":"trust_bar","text":"🏆 Agency of the Year · Google Premier Partner · Meta Business Partner"}
            ]
        },

        // --- MULTIMEDIA: Podcaster + Photographer ---
        {
            "id": "bio_podcaster",
            "name": "Podcaster",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Podcasting",
            "icon": "PC",
            "description": "Show logo + 'New Episodes Weekly' badge, embedded latest episode player, stacked platform links (Spotify, Apple, YouTube), newsletter signup for show notes, Patreon/Support link, host bio snippet, social row",
            "preview_colors": ["#0f172a", "#a855f7", "#ffffff"],
            "card_type": "bio-link",
            "gradient": "radial-gradient(circle at 50% 30%, #1e1b4b 0%, #0f172a 60%, #311042 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"🎙️ New Episodes Every Tuesday"},
                {"type":"title_block","headline":"The Growth Podcast","subtitle":"Interviews with founders who scaled from zero to millions."},
                {"type":"featured_media","media_type":"audio","title":"🎧 Latest: E124 — From $0 to $50M ARR","subtitle":"with Sarah Chen, CEO of DataFlow"},
                {"type":"stacked_links","style":"icon_left","items":[{"label":"Listen on Spotify","icon":"🟢","url":"#"},{"label":"Apple Podcasts","icon":"🍎","url":"#"},{"label":"Watch on YouTube","icon":"▶️","url":"#"},{"label":"Join the Newsletter","icon":"📧","url":"#"},{"label":"Support on Patreon","icon":"❤️","url":"#"}]},
                {"type":"testimonial_slot","quote":"\"Top 10 business podcast — The Hustle\" · 4.9★ · 2M+ downloads"},
                {"type":"social_row","platforms":["twitter","instagram","linkedin","tiktok"]}
            ]
        },
        {
            "id": "biz_photographer",
            "name": "Photographer / Videographer",
            "type": "business_card",
            "category": "business_card",
            "niche": "Photography",
            "icon": "PH",
            "description": "Full-bleed portfolio sample background, subtle overlay for text legibility, 'Book a Shoot' primary CTA, service cards (Portraits, Events, Commercial, Drone), Instagram preview grid, gear list badge, client review strip",
            "preview_colors": ["#0f172a", "#10b981", "#ecfdf5"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Capturing moments that last"},
                {"type":"title_block","headline":"Lena Park","subtitle":"Portrait & Commercial Photographer"},
                {"type":"service_cards","items":[{"title":"Portraits","desc":"Individual + Family"},{"title":"Events","desc":"Weddings + Corporate"},{"title":"Commercial","desc":"Product + Brand"},{"title":"Drone/Aerial","desc":"Real Estate + Landscape"}]},
                {"type":"action_grid_2x2","items":[{"icon":"📅","label":"Book a Shoot","action":"cal:"},{"icon":"🖼️","label":"Portfolio","action":"link:"},{"icon":"📸","label":"Instagram","action":"link:"},{"icon":"💾","label":"Save Contact","action":"download:"}]},
                {"type":"review_strip","rating":"5.0","count":186,"source":"Google","quotes":["\"Absolutely stunning work!\" — Maria G.","\"Made us feel so comfortable\" — The Parkers"]},
                {"type":"social_strip","platforms":["instagram","youtube","tiktok"]}
            ]
        },

        // --- SAAS: Micro SaaS + DevTool ---
        {
            "id": "biz_micro_saas",
            "name": "Indie Maker / Micro SaaS",
            "type": "business_card",
            "category": "business_card",
            "niche": "Indie SaaS",
            "icon": "IM",
            "description": "Clean minimal card, product screenshot preview, MRR badge ($Xk/mo), 'Try It Free' CTA, Product Hunt badge, testimonial quote, GitHub stars counter, Twitter+build-in-public socials",
            "preview_colors": ["#f8fafc", "#6366f1", "#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #ffffff 0%, #f8fafc 50%, #e0e7ff 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Building in Public 🚧"},
                {"type":"title_block","headline":"ShipFast Analytics","subtitle":"Privacy-first analytics for indie hackers"},
                {"type":"stat_row","items":[{"value":"$12.4K","label":"MRR"},{"value":"840+","label":"Customers"},{"value":"4.8★","label":"Rating"}]},
                {"type":"cta_button_large","label":"Try It Free — No CC Required","icon":"🚀","action":"link:","style":"pulse"},
                {"type":"testimonial_slot","quote":"\"Finally, analytics that don't slow down my site. Game changer.\" — @indiehacker"},
                {"type":"action_grid_2x2","items":[{"icon":"🐱","label":"GitHub","action":"link:"},{"icon":"🏆","label":"Product Hunt","action":"link:"},{"icon":"📧","label":"Newsletter","action":"link:"},{"icon":"💾","label":"Save vCard","action":"download:"}]},
                {"type":"social_strip","platforms":["twitter","github","linkedin"]}
            ]
        },

        // --- INVESTING / VC (biggest gap!) ---
        {
            "id": "biz_vc_partner",
            "name": "Venture Capitalist",
            "type": "business_card",
            "category": "business_card",
            "niche": "Venture Capital",
            "icon": "VC",
            "description": "Premium dark gold card, firm logo + partner title, fund size + portfolio count stat bar, 'Pitch Us' primary CTA, investment thesis snippet, portfolio company logo strip, 'Send Deck' button, LinkedIn+Twitter",
            "preview_colors": ["#1c1105", "#d97706", "#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #0f172a 50%, #1e1b4b 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"avatar","style":"frosted_glass","size":"large","catchphrase":"Backing Bold Founders"},
                {"type":"title_block","headline":"Alex Harrington","subtitle":"General Partner · Horizon Ventures"},
                {"type":"stat_row","items":[{"value":"$450M","label":"Fund Size"},{"value":"60+","label":"Portfolio"},{"value":"12","label":"Unicorns"}]},
                {"type":"glass_bio","content":"We invest in pre-seed to Series A B2B SaaS and AI-native companies. Check size: $500K–$5M."},
                {"type":"action_grid_2x2","items":[{"icon":"📧","label":"Send Deck","action":"mailto:"},{"icon":"📅","label":"Office Hours","action":"cal:"},{"icon":"🏢","label":"Portfolio","action":"link:"},{"icon":"📊","label":"Annual Letter","action":"link:"}]},
                {"type":"social_strip","platforms":["linkedin","twitter"]}
            ]
        },
        {
            "id": "biz_angel_investor",
            "name": "Angel Investor",
            "type": "business_card",
            "category": "business_card",
            "niche": "Angel Investing",
            "icon": "AI",
            "description": "Personal brand-driven card, exited founder tag, investment focus tags (SaaS, AI, Health), portfolio logos, 'Pitch Me' Calendly link, investment count + check size badges, Twitter build-in-public style, newsletter opt-in",
            "preview_colors": ["#0f172a", "#6366f1", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #1e1b4b 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"2x Exited Founder · Now Paying It Forward"},
                {"type":"title_block","headline":"Priya Mehta","subtitle":"Angel Investor & Startup Advisor"},
                {"type":"stat_row","items":[{"value":"45+","label":"Investments"},{"value":"$25K–","label":"$250K"},{"value":"7","label":"Exits"}]},
                {"type":"skill_cloud","items":["SaaS","AI/ML","HealthTech","FinTech","DevTools","Climate"]},
                {"type":"action_grid_2x2","items":[{"icon":"📅","label":"Pitch Me","action":"cal:"},{"icon":"📧","label":"Send Deck","action":"mailto:"},{"icon":"📝","label":"AngelList","action":"link:"},{"icon":"💾","label":"Save Contact","action":"download:"}]},
                {"type":"email_capture","headline":"Weekly Founder Advice","button":"Subscribe Free"},
                {"type":"social_strip","platforms":["twitter","linkedin","github"]}
            ]
        },
        {
            "id": "page_vc_firm",
            "name": "VC Firm Page",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Venture Capital",
            "icon": "VF",
            "description": "Firm brand hero, fund metrics dashboard ($X AUM, Y investments, Z exits), investment thesis grid, portfolio logo wall, partner team grid, 'Pitch Us' CTA with deck submission guidelines, portfolio job board link",
            "preview_colors": ["#1c1105", "#d97706", "#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1c1105 0%, #451a03 50%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hero","headline":"We Back Founders Who Bend the Curve","subtitle":"Horizon Ventures · Pre-Seed to Series A · $450M AUM · 60+ portfolio companies","cta_primary":"Pitch Your Startup","cta_secondary":"Meet the Team","logo_slot":true},
                {"type":"stat_row","items":[{"value":"$450M","label":"Assets Under Mgmt"},{"value":"60+","label":"Investments"},{"value":"$12B+","label":"Portfolio Value"},{"value":"12","label":"Unicorn Exits"}]},
                {"type":"feature_grid","columns":2,"headline":"What We Invest In","items":[{"icon":"🤖","title":"AI & ML","desc":"Foundational models and AI-native apps"},{"icon":"☁️","title":"SaaS","desc":"Vertical SaaS and enterprise platforms"},{"icon":"💰","title":"FinTech","desc":"Embedded finance and infrastructure"},{"icon":"🏥","title":"HealthTech","desc":"Digital health and biotech"}]},
                {"type":"client_logos","style":"scrolling","clients":["Notion","Figma","Vercel","Linear","Ramp","Mercury"]},
                {"type":"case_studies","headline":"Portfolio Highlights","items":[{"title":"DataFlow","result":"$50M Series B at $400M valuation"},{"title":"CloudBuilt","result":"Acquired by AWS for $320M"},{"title":"HealthAI","result":"$2B valuation, 5M+ patients served"}]},
                {"type":"cta_button_large","label":"Submit Your Pitch Deck","icon":"📧","action":"mailto:","style":"pulse"},
                {"type":"trust_bar","text":"🔐 NDA-friendly · Response within 48hrs · Portfolio value creation team"}
            ]
        },
        {
            "id": "biz_investment_firm",
            "name": "Investment Firm",
            "type": "business_card",
            "category": "business_card",
            "niche": "Investment Firm",
            "icon": "IF",
            "description": "Corporate elegance card, firm logo + MD title, AUM stat, asset class expertise tags (PE, RE, Credit, Venture), investor portal link, quarterly letter signup, team headcount stat, LinkedIn",
            "preview_colors": ["#0f172a", "#d97706", "#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1c1105 50%, #1e1b4b 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"logo_mark","shape":"hexagon","initial":"M","catchphrase":"Strategic Capital. Lasting Value."},
                {"type":"title_block","headline":"Meridian Capital Group","subtitle":"Managing Director · Private Equity"},
                {"type":"stat_row","items":[{"value":"$2.8B","label":"AUM"},{"value":"28","label":"Portfolio Cos"},{"value":"45","label":"Team"},{"value":"18yr","label":"Track Record"}]},
                {"type":"skill_cloud","items":["Private Equity","Real Estate","Credit","Venture","Secondaries","Infrastructure"]},
                {"type":"action_grid_2x2","items":[{"icon":"🔐","label":"Investor Portal","action":"link:"},{"icon":"📊","label":"Quarterly Letter","action":"link:"},{"icon":"📧","label":"Contact","action":"mailto:"},{"icon":"💾","label":"Save Contact","action":"download:"}]},
                {"type":"social_strip","platforms":["linkedin"]}
            ]
        },

        // --- LOCAL SERVICES: Gym/Fitness ---
        {
            "id": "biz_gym_fitness",
            "name": "Gym / Fitness Studio",
            "type": "business_card",
            "category": "business_card",
            "niche": "Fitness",
            "icon": "GY",
            "description": "High-energy dark card, trainer photo, class schedule quick-view, 'Book a Session' CTA, membership tier cards (Drop-in, Monthly, Annual), Google review strip, hours badge, location+map, Instagram fitness reel link",
            "preview_colors": ["#0f172a", "#ff4b2b", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #451a03 50%, #1c1105 100%)",
            "theme_key": "sunset_kinetic",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Transform Your Body. Transform Your Life."},
                {"type":"title_block","headline":"Iron Forge Fitness","subtitle":"Strength & Conditioning · Est. 2020"},
                {"type":"hours_badge","status":"open","text":"🟢 Open Now · Until 9pm"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"🗺️","label":"Map","action":"maps:"},{"icon":"📅","label":"Book","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Personal Training","desc":"1-on-1 · Custom program","price":"From $85/session"},{"title":"Group Classes","desc":"HIIT, Yoga, Spin","price":"From $25/class"},{"title":"Open Gym","desc":"24/7 access","price":"From $49/mo"}]},
                {"type":"review_strip","rating":"4.9","count":420,"source":"Google","quotes":["\"Best gym in the city!\" — Mike R.","\"Changed my life\" — Jessica L."]},
                {"type":"social_strip","platforms":["instagram","tiktok","youtube"]}
            ]
        },

        // --- LOCAL SERVICES: Residential + Commercial Cleaning ---
        {
            "id": "biz_cleaning_residential",
            "name": "Residential Cleaning Pro",
            "type": "business_card",
            "category": "business_card",
            "niche": "Cleaning Services",
            "icon": "RC",
            "description": "Clean white/teal card, before/after photo gallery, one-tap action row (Call, Text, Book), service menu with pricing (Deep Clean, Regular, Move Out, Post-Construction), Google 5★ review strip, 'Get Instant Quote' CTA, service area badge, licensed/insured trust badges",
            "preview_colors": ["#f8fafc", "#0d9488", "#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #f0fdfa 0%, #ccfbf1 50%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Sparkling Homes. Happy Families."},
                {"type":"title_block","headline":"Fresh Start Cleaning Co.","subtitle":"Residential Cleaning Specialists · Est. 2019"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call Now","action":"tel:"},{"icon":"💬","label":"Text Us","action":"sms:"},{"icon":"📅","label":"Book Online","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Deep Clean","desc":"Top-to-bottom · 3-5 hrs","price":"From $199"},{"title":"Regular Cleaning","desc":"Weekly/Bi-weekly","price":"From $119/visit"},{"title":"Move In/Out","desc":"Empty home deep clean","price":"From $249"},{"title":"Post-Construction","desc":"Dust & debris removal","price":"From $349"}]},
                {"type":"cta_button_large","label":"Get Instant Quote","icon":"💰","action":"link:","style":"pulse"},
                {"type":"review_strip","rating":"5.0","count":285,"source":"Google","quotes":["\"My house has never been this clean!\" — Amanda R.","\"Reliable, thorough, and so friendly\" — The Johnsons"]},
                {"type":"skill_cloud","items":["Eco-Friendly Products","Licensed & Insured","Background Checked","Satisfaction Guaranteed","Pet-Friendly","Same-Day Available"]},
                {"type":"social_strip","platforms":["instagram","facebook","tiktok"]}
            ]
        },
        {
            "id": "biz_cleaning_commercial",
            "name": "Commercial Cleaning Pro",
            "type": "business_card",
            "category": "business_card",
            "niche": "Cleaning Services",
            "icon": "CC",
            "description": "Professional dark navy card, facility size badges (small office to large warehouse), service tier cards (Daily Janitorial, Floor Care, Window Washing, Disinfection), 'Request a Proposal' CTA, commercial client logo strip, OSHA/HIPAA compliance badges, 24/7 availability indicator",
            "preview_colors": ["#0f172a", "#0ea5e9", "#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0f172a 60%, #1e293b 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"logo_mark","shape":"hexagon","initial":"P","catchphrase":"Clean Spaces. Better Business."},
                {"type":"title_block","headline":"ProClean Commercial","subtitle":"Janitorial & Facility Services · Est. 2015"},
                {"type":"hours_badge","status":"open","text":"🟢 24/7 Service Available"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📧","label":"Email","action":"mailto:"},{"icon":"📋","label":"Get Proposal","action":"link:"}]},
                {"type":"service_cards","items":[{"title":"Daily Janitorial","desc":"Offices · Retail · Gyms","price":"Custom quote"},{"title":"Floor Care","desc":"Strip/Wax · Carpet · Tile","price":"Per sq ft"},{"title":"Window Washing","desc":"Interior + Exterior","price":"Per pane"},{"title":"Disinfection","desc":"Electrostatic · Hospital-grade","price":"Per visit"}]},
                {"type":"cta_button_large","label":"Request a Proposal","icon":"📋","action":"link:","style":"pulse"},
                {"type":"stat_row","items":[{"value":"80+","label":"Facilities Served"},{"value":"50+","label":"Team Members"},{"value":"24/7","label":"Availability"},{"value":"4.9★","label":"Rating"}]},
                {"type":"skill_cloud","items":["OSHA Compliant","HIPAA Certified","Fully Insured","Bonded Staff","Green Cleaning","ISO Certified"]},
                {"type":"client_logos","style":"scrolling","clients":["WeWork","Regus","Kaiser","CBRE"]},
                {"type":"social_strip","platforms":["linkedin","facebook"]}
            ]
        },

        // ═══ FREE PLAN STARTERS (General) ═══
        {
            "id": "starter_biz_card",
            "name": "Starter Business Card",
            "type": "business_card",
            "category": "starter",
            "niche": "General",
            "icon": "✦",
            "description": "Clean white business card. Industry-neutral. Add your own photo, colors, and content.",
            "preview_colors": ["#ffffff", "#6366f1", "#1e293b"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #f8fafc 0%, #eef2ff 50%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle","size":"medium"},
                {"type":"title_block","headline":"Your Name","subtitle":"Your Title or Company"},
                {"type":"rich_text","content":"A short bio about what you do and who you help."},
                {"type":"cta_button","label":"Get in Touch","icon":"💬","action":"link:","style":"solid"},
                {"type":"social_strip","platforms":["instagram","facebook","linkedin","twitter"]}
            ]
        },
        {
            "id": "starter_bio_link",
            "name": "Starter Bio Link",
            "type": "bio_link",
            "category": "starter",
            "niche": "General",
            "icon": "✦",
            "description": "Minimal link-tree. Perfect as a fallback for any bio link user.",
            "preview_colors": ["#fafafa", "#8b5cf6", "#18181b"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #fafafa 0%, #f5f3ff 50%, #fafafa 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium"},
                {"type":"title_block","headline":"Your Name","subtitle":"@yourhandle"},
                {"type":"rich_text","content":"Welcome! Links to everything I am working on:"},
                {"type":"link_list","items":[{"label":"My Website","url":"https://"},{"label":"Instagram","url":"https://instagram.com/"},{"label":"Email Me","url":"mailto:"}]},
                {"type":"social_strip","platforms":["instagram","tiktok","youtube","twitter"]}
            ]
        },
        {
            "id": "starter_mini_page",
            "name": "Starter Micro Page",
            "type": "mini_page",
            "category": "starter",
            "niche": "General",
            "icon": "✦",
            "description": "Simple landing page that works for any business. Add your own branding.",
            "preview_colors": ["#ffffff", "#3b82f6", "#0f172a"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #eff6ff 0%, #dbeafe 50%, #f8fafc 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"logo_mark","shape":"rounded_square","initial":"Y","catchphrase":"Your tagline here"},
                {"type":"title_block","headline":"Your Business Name","subtitle":"What you do"},
                {"type":"rich_text","content":"Tell visitors what makes you different."},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📧","label":"Email","action":"mailto:"},{"icon":"📍","label":"Directions","action":"link:"}]},
                {"type":"service_cards","items":[{"title":"Service One","desc":"What you offer","price":""},{"title":"Service Two","desc":"Another service","price":""},{"title":"Service Three","desc":"Third offering","price":""}]},
                {"type":"cta_button_large","label":"Book a Consultation","icon":"📅","action":"link:","style":"pulse"},
                {"type":"social_strip","platforms":["instagram","facebook","linkedin","twitter"]}
            ]
        },
        {
            "id": "starter_mini_funnel",
            "name": "Starter Micro Page · Offer",
            "type": "mini_page",
            "category": "starter",
            "niche": "General",
            "icon": "✦",
            "description": "Simple opt-in funnel for lead magnets, freebies, or waitlists.",
            "preview_colors": ["#f8fafc", "#f97316", "#1e293b"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #fff7ed 0%, #ffedd5 50%, #f8fafc 100%)",
            "theme_key": "sunset",
            "layout_blocks": [
                {"type":"hero_badge","text":"Free Resource","style":"pill"},
                {"type":"title_block","headline":"Your Free Lead Magnet","subtitle":"Delivered instantly."},
                {"type":"bullet_list","items":["Key benefit one","Key benefit two","Key benefit three","Bonus hook"]},
                {"type":"cta_button_large","label":"Get Instant Access","icon":"🚀","action":"link:","style":"pulse"},
                {"type":"trust_badges","items":["No spam. Unsubscribe anytime.","Instant delivery."]},
                {"type":"social_strip","platforms":["instagram","tiktok","youtube"]}
            ]
        },

        // ═══ BLANK CANVASES (Build from Scratch) ═══
        {
            "id": "blank_biz_card",
            "name": "Blank Canvas - Business Card",
            "type": "business_card",
            "category": "blank",
            "niche": "Build from Scratch",
            "icon": "🖌️",
            "description": "Blank business card. Start from zero and add blocks one at a time.",
            "preview_colors": ["#ffffff", "#000000", "#64748b"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #ffffff 0%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_dashed","size":"medium","catchphrase":"Add your photo"},
                {"type":"title_block","headline":"Add your name","subtitle":"Add your tagline"}
            ]
        },
        {
            "id": "blank_bio_link",
            "name": "Blank Canvas - Bio Link",
            "type": "bio_link",
            "category": "blank",
            "niche": "Build from Scratch",
            "icon": "🖌️",
            "description": "Blank bio link. Add links, text, and embeds one at a time.",
            "preview_colors": ["#fafafa", "#000000", "#64748b"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #fafafa 0%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_dashed","size":"medium","catchphrase":"Add your photo"},
                {"type":"title_block","headline":"Add your name","subtitle":"@yourhandle"}
            ]
        },
        {
            "id": "blank_mini_page",
            "name": "Blank Canvas - Micro Page",
            "type": "mini_page",
            "category": "blank",
            "niche": "Build from Scratch",
            "icon": "🖌️",
            "description": "Blank landing page. Build sections piece by piece.",
            "preview_colors": ["#ffffff", "#3b82f6", "#1e293b"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #f8fafc 0%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"title_block","headline":"Your Page Title","subtitle":"Your subtitle"}
            ]
        },
        {
            "id": "blank_mini_funnel",
            "name": "Blank Canvas - Micro Page · Offer",
            "type": "mini_page",
            "category": "blank",
            "niche": "Build from Scratch",
            "icon": "🖌️",
            "description": "Blank funnel. Add headlines, bullets, forms, timers piece by piece.",
            "preview_colors": ["#f8fafc", "#f97316", "#1e293b"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #f8fafc 0%, #f1f5f9 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"title_block","headline":"Your Headline","subtitle":"A compelling sub-headline."}
            ]
        },
        // ==========================================
        // SHARED NICHE LIST (32) — tailored bio-link / business-card / mini-page
        // templates for the fleet's shared niche list (Agent Hub VERTICALS). One
        // per niche, written for a kinetic card — never a copy of an Agent Hub flow.
        // ==========================================
        {
            "id": "niche_affiliate",
            "name": "Niche Affiliate",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Niche Affiliate",
            "icon": "NA",
            "description": "Affiliate bio link: pick-a-tool cards with three tiers (starter / pro / daily driver), 'why I trust it' bullets, reader testimonial, social row",
            "preview_colors": ["#0f172a","#38bdf8","#f0f9ff"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0f172a 55%, #082f49 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"My Gear Picks"},
                {"type":"title_block","headline":"Best Tools for [Your Niche]","subtitle":"Hand-tested picks · I only share what I use"},
                {"type":"cta_button_large","label":"See Today's #1 Pick","icon":"🎯","action":"link:"},
                {"type":"service_cards","items":[{"title":"Starter Pick","desc":"Best for beginners","price":"Free trial"},{"title":"Pro Pick","desc":"For growing teams","price":"Best value"},{"title":"My Daily Driver","desc":"What I use every day","price":"Current deal"}]},
                {"type":"bullet_list","items":["✅ Tested by me before it goes on this page","🎁 Bonus offer on today's pick","💬 DM me for a walkthrough before you sign up"]},
                {"type":"testimonial_slot","quote":"\"The setup she recommended paid for itself in a week.\" — reader"},
                {"type":"social_strip","platforms":["instagram","tiktok","youtube"]}
            ]
        },
        {
            "id": "biz_hvac",
            "name": "HVAC Pro",
            "type": "business_card",
            "category": "business_card",
            "niche": "HVAC",
            "icon": "HV",
            "description": "HVAC service card: 24/7 emergency badge, call/book/text action row, AC & heating service menu with tune-up pricing, NATE badge strip, hours block, Google review strip",
            "preview_colors": ["#0f172a","#0ea5e9","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1e3a5f 55%, #0f172a 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 24/7 Emergency Service"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Heating & Cooling You Can Trust"},
                {"type":"title_block","headline":"Summit Heating & Air","subtitle":"AC Repair · Furnace Repair · Installation"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call 24/7","action":"tel:"},{"icon":"💬","label":"Text Us","action":"sms:"},{"icon":"📅","label":"Book Tune-Up","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"AC Repair","desc":"Same-day diagnostic","price":"No trip charge"},{"title":"Furnace & Heating","desc":"Repair or replacement","price":"Free estimate"},{"title":"21-Point Tune-Up","desc":"Spring or fall service","price":"From $99"},{"title":"New System Install","desc":"Financing available","price":"Custom quote"}]},
                {"type":"trust_strip","items":["⚡ Licensed & Insured","🎯 NATE-Certified Techs","💳 0% Financing","🏆 4.9 ★ · 900+ Reviews"]},
                {"type":"hours_block","today":"Today: Open now · 24/7 emergencies","week":[{"day":"Mon-Fri","hours":"7am-8pm"},{"day":"Sat","hours":"8am-5pm"},{"day":"Sun","hours":"Emergency calls only"}]},
                {"type":"review_strip","rating":"4.9","count":912,"source":"Google","quotes":["\"A/C died at 9pm — cold air by 11.\" — Denise M.","\"Fair price and he showed me the old capacitor.\" — Robert T."]},
                {"type":"cta_button_large","label":"Book a $99 Tune-Up","icon":"🔧","action":"cal:"}
            ]
        },
        {
            "id": "biz_plumbing",
            "name": "Plumber",
            "type": "business_card",
            "category": "business_card",
            "niche": "Plumbing",
            "icon": "PL",
            "description": "Plumber card: emergency badge, call/text/book row, service tiles (leaks, drains, water heaters, repipes), 'licensed & bonded' badges, office hours and phone block, big quote CTA",
            "preview_colors": ["#f8fafc","#2563eb","#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #eff6ff 0%, #dbeafe 55%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Emergency Line Open"},
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Done Right The First Time"},
                {"type":"title_block","headline":"Rivera Plumbing & Drain","subtitle":"Master Plumber · Licensed & Bonded · FAM-0412"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call Now","action":"tel:"},{"icon":"💬","label":"Text a Photo","action":"sms:"},{"icon":"📅","label":"Book a Visit","action":"cal:"}]},
                {"type":"services_grid","items":[{"icon":"💧","title":"Leak Detection"},{"icon":"🚿","title":"Drain Cleaning"},{"icon":"🔥","title":"Water Heaters"},{"icon":"🚽","title":"Toilet & Faucet Repair"},{"icon":"🏠","title":"Repipes"},{"icon":"⚙️","title":"Sewer Camera"}]},
                {"type":"promo_pill","text":"💲 Flat-rate pricing · no surprise overtime"},
                {"type":"trust_strip","items":["🪪 Licensed & Bonded","🛡️ Workmanship Warranty","⭐ 4.9 · 470 Reviews"]},
                {"type":"office_info","hours":"Mon-Sat 7am-7pm · 24/7 emergencies","phone":"(555) 014-2200"},
                {"type":"cta_button_large","label":"Get a Free Quote","icon":"💧","action":"tel:"},
                {"type":"social_strip","platforms":["facebook","instagram"]}
            ]
        },
        {
            "id": "biz_moving",
            "name": "Movers",
            "type": "business_card",
            "category": "business_card",
            "niche": "Moving",
            "icon": "MV",
            "description": "Moving company card: 'free on-site estimate' CTA, move-type service cards (local, long-distance, packing, storage), insured-crew badges, moving range badge, 5★ review strip",
            "preview_colors": ["#022c22","#10b981","#ecfdf5"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"We Pack. We Lift. You Relax."},
                {"type":"title_block","headline":"ClearPath Movers","subtitle":"Local & Long-Distance · Fully Insured Crews"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Free Estimate","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Local Move","desc":"Same city · 2-4 crew","price":"Hourly rate"},{"title":"Long-Distance","desc":"State-to-state","price":"Flat quote"},{"title":"Packing & Unpacking","desc":"Boxes, wrap, labels","price":"Add-on"},{"title":"Storage In Transit","desc":"Secure, climate-controlled","price":"Monthly"}]},
                {"type":"trust_strip","items":["🛡️ Fully Insured","📦 Free Boxes On Full-Service","⭐ 4.9 · 610 Reviews","🕒 On-Time Guarantee"]},
                {"type":"specialty_tags","items":["Residential","Office","Apartments","Piano & Safe","Senior Moves","Weekend Slots"]},
                {"type":"review_strip","rating":"4.9","count":612,"source":"Google","quotes":["\"Wrapped everything, nothing scratched, done early.\" — Priya K.","\"Quoted flat, paid flat. Rare these days.\" — Marcus D."]},
                {"type":"location_card","address":"Serving the metro area & all 48 states","google_maps":true},
                {"type":"cta_button_large","label":"Get a Free Moving Quote","icon":"🚚","action":"cal:"}
            ]
        },
        {
            "id": "biz_junk_removal",
            "name": "Junk Removal",
            "type": "business_card",
            "category": "business_card",
            "niche": "Junk Removal",
            "icon": "JR",
            "description": "Junk removal card: 'same-day pickup' badge, item-type grid (furniture, appliances, yard debris, estate cleanout), what-we-take bulletin, text-a-photo CTA, haul-away pricing cards",
            "preview_colors": ["#1c1105","#d97706","#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #451a03 0%, #1c1105 55%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Same-Day Pickup Available"},
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"If You Can Point At It, We Haul It"},
                {"type":"title_block","headline":"Haul It Away Junk Removal","subtitle":"Fast, Friendly, No-Stress Cleanouts"},
                {"type":"action_row_3","items":[{"icon":"📱","label":"Text a Photo","action":"sms:"},{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Book Pickup","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Single Item","desc":"Couch, fridge, mattress","price":"From $89"},{"title":"Truck Load","desc":"Garage, basement, yard","price":"From $249"},{"title":"Estate Cleanout","desc":"Whole-home, donated first","price":"Custom"},{"title":"Construction Debris","desc":"Remodel leftovers","price":"By volume"}]},
                {"type":"services_grid","items":[{"icon":"🛋️","title":"Furniture"},{"icon":"🧊","title":"Appliances"},{"icon":"🌿","title":"Yard Debris"},{"icon":"🏚️","title":"Estate Cleanouts"},{"icon":"🧱","title":"Construction Waste"},{"icon":"🚛","title":"Hoarding Cleanups"}]},
                {"type":"trust_strip","items":["♻️ We Donate & Recycle First","🪪 Licensed & Insured","⭐ 5.0 · 240 Reviews"]},
                {"type":"cta_button_large","label":"Text a Photo, Get a Price","icon":"📸","action":"sms:"}
            ]
        },
        {
            "id": "biz_dental",
            "name": "Dental Office",
            "type": "business_card",
            "category": "business_card",
            "niche": "Dental",
            "icon": "DN",
            "description": "Dental practice card: dentist credentials header with DDS/DMD badges, treatment tags (cleanings, implants, whitening, emergencies), new-patient CTA, insurance strip, office hours and phone",
            "preview_colors": ["#0f172a","#38bdf8","#f0f9ff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0f172a 55%, #164e63 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"credentials_header","name":"Dr. Amy Okafor","title":"DDS · Family & Cosmetic Dentistry","badges":["DDS","FAGD"]},
                {"type":"specialty_tags","items":["Cleanings","Fillings","Implants","Invisalign","Whitening","Same-Day Emergencies"]},
                {"type":"cta_button_large","label":"Book Your First Visit","icon":"🦷","action":"cal:"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Book Online","action":"cal:"},{"icon":"📍","label":"Directions","action":"maps:"}]},
                {"type":"service_cards","items":[{"title":"New Patient Exam + X-Rays","desc":"Complete checkup","price":"From $99"},{"title":"Cleanings & Preventative","desc":"Twice-yearly recall","price":"Most plans covered"},{"title":"Implants","desc":"Free consultation","price":"Financing"},{"title":"Emergency Visit","desc":"Pain? We fit you in today","price":"Same-day"}]},
                {"type":"trust_strip","items":["💳 Most Insurances Accepted","🦷 Gentle Sedation Options","⭐ 4.9 · 320 Reviews"]},
                {"type":"office_info","hours":"Mon-Thu 8am-5pm · Fri 8am-1pm","phone":"(555) 018-7300"},
                {"type":"review_strip","rating":"4.9","count":322,"source":"Google","quotes":["\"I used to dread the dentist. Now my kids ask to go.\" — Laura B.","\"They explained every option before I chose.\" — Trevor S."]}
            ]
        },
        {
            "id": "biz_law",
            "name": "Law Office",
            "type": "business_card",
            "category": "business_card",
            "niche": "Law",
            "icon": "LW",
            "description": "Law firm card: attorney credentials + bar badges, practice-area chips, 'free case review' CTA, call/email/office row, consultation hours block, confidentiality trust bar",
            "preview_colors": ["#0f172a","#6366f1","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 55%, #0f172a 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"credentials_header","name":"Marcus Bell, Esq.","title":"Personal Injury & Family Law","badges":["JD","Bar #4471","20+ Yrs"]},
                {"type":"specialty_tags","items":["Personal Injury","Car Accidents","Family Law","Wills & Estates","Small Business"]},
                {"type":"trust_bar","text":"🔒 Every consult is confidential — no fee unless we win on injury cases"},
                {"type":"cta_button_large","label":"Free Case Review","icon":"⚖️","action":"cal:"},
                {"type":"action_grid_2x2","items":[{"icon":"📞","label":"Call The Office","action":"tel:"},{"icon":"📧","label":"Email Our Team","action":"mailto:"},{"icon":"📅","label":"Book a Consult","action":"cal:"},{"icon":"📍","label":"Directions","action":"maps:"}]},
                {"type":"service_cards","items":[{"title":"Free Consultation","desc":"Tell us what happened","price":"No obligation"},{"title":"Injury Cases","desc":"Car, work, slip & fall","price":"Contingency"},{"title":"Family Matters","desc":"Divorce, custody, support","price":"Flat & hourly"},{"title":"Wills & Estates","desc":"Wills, trusts, probate","price":"Flat fee"}]},
                {"type":"office_info","hours":"Mon-Fri 9am-6pm · Evenings by appointment","phone":"(555) 021-4400"},
                {"type":"review_strip","rating":"5.0","count":118,"source":"Google","quotes":["\"He called me back the same day and explained everything.\" — Angela V.","\"Straight answers, no jargon, settled in 4 months.\" — Kevin P."]},
                {"type":"social_strip","platforms":["linkedin","facebook"]}
            ]
        },
        {
            "id": "biz_pharmacy",
            "name": "Pharmacy",
            "type": "business_card",
            "category": "business_card",
            "niche": "Pharmacy",
            "icon": "PH",
            "description": "Independent pharmacy card: 'free delivery' badge, services grid (refills, vaccines, compounding, delivery), call/text/refill action row, hours block, insurance trust strip",
            "preview_colors": ["#022c22","#10b981","#ecfdf5"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Free Local Delivery · Today"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Your Neighborhood Pharmacist"},
                {"type":"title_block","headline":"Oak Street Pharmacy","subtitle":"Prescriptions · Vaccines · Free Delivery"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Refill by Phone","action":"tel:"},{"icon":"💬","label":"Text a Refill","action":"sms:"},{"icon":"📍","label":"Directions","action":"maps:"}]},
                {"type":"services_grid","items":[{"icon":"💊","title":"Prescription Refills"},{"icon":"💉","title":"Flu & Travel Vaccines"},{"icon":"🧪","title":"Compounding"},{"icon":"🚲","title":"Free Delivery"},{"icon":"🩺","title":"Blood Pressure Checks"},{"icon":"📦","title":"Blister Packs"}]},
                {"type":"trust_strip","items":["💳 Most Insurance & Medicare","🚚 Free Local Delivery","👩‍⚕️ Pharmacist On Site"]},
                {"type":"hours_block","today":"Today: 9am-7pm","week":[{"day":"Mon-Fri","hours":"9am-7pm"},{"day":"Sat","hours":"9am-3pm"},{"day":"Sun","hours":"Closed"}]},
                {"type":"cta_button_large","label":"Transfer Your Prescriptions","icon":"💊","action":"tel:"},
                {"type":"location_block","address":"118 Oak St, next to the corner market","map_slot":true}
            ]
        },
        {
            "id": "biz_pet_services",
            "name": "Pet Services",
            "type": "business_card",
            "category": "business_card",
            "niche": "Pet Services",
            "icon": "PT",
            "description": "Pet care card: groomer/pet-sitter card with 'meet & greet' CTA, service cards (grooming, walking, boarding, sitting), pet-first trust chips, hours block, happy-pet review quotes",
            "preview_colors": ["#831843","#ec4899","#fce7f3"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 55%, #a21caf 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Happy Paws, Happy You"},
                {"type":"title_block","headline":"Wag & Whisker Pet Care","subtitle":"Grooming · Walking · Boarding · Drop-in Visits"},
                {"type":"cta_button_large","label":"Book a Free Meet & Greet","icon":"🐾","action":"cal:"},
                {"type":"service_cards","items":[{"title":"Full Groom","desc":"Bath, cut, nails, ears","price":"From $65"},{"title":"Dog Walking","desc":"30 or 60 minutes","price":"From $24/visit"},{"title":"Boarding","desc":"Cage-free, home stays","price":"From $55/night"},{"title":"Drop-In Visits","desc":"Feeding, play, meds","price":"From $28/visit"}]},
                {"type":"trust_strip","items":["🪪 Insured & Background-Checked","💉 Pet CPR Certified","📷 Photo Updates Every Visit","⭐ 5.0 · 190 Reviews"]},
                {"type":"specialty_tags","items":["Dogs","Cats","Puppies","Seniors","Anxious Pets","Meds & Injections"]},
                {"type":"review_strip","rating":"5.0","count":193,"source":"Google","quotes":["\"Our dog now pulls to the door when the groomer arrives.\" — Erin W.","\"Sent pictures every visit — I never worried once.\" — Dan H."]},
                {"type":"office_info","hours":"Mon-Sat 7am-7pm · Boarding 365 days","phone":"(555) 027-9911"},
                {"type":"social_strip","platforms":["instagram","facebook","tiktok"]}
            ]
        },
        {
            "id": "biz_pool_service",
            "name": "Pool Service",
            "type": "business_card",
            "category": "business_card",
            "niche": "Pool Service",
            "icon": "PS",
            "description": "Pool service card: weekly-route badge, service menu (weekly cleaning, repairs, equipment, openings), 'request a quote' CTA, certified-tech trust chips, hours and service-area block",
            "preview_colors": ["#0f172a","#06b6d4","#f0f9ff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #083344 0%, #0e7490 55%, #0f172a 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Weekly Routes Available"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Clear Water, Zero Worries"},
                {"type":"title_block","headline":"Bluewater Pool Care","subtitle":"Weekly Cleaning · Repairs · Openings & Closings"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book Service","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Weekly Cleaning","desc":"Skim, brush, vacuum, chemicals","price":"Monthly plan"},{"title":"Equipment Repair","desc":"Pumps, filters, heaters, SWG","price":"Free diagnosis"},{"title":"Pool Opening","desc":"Spring startup","price":"From $199"},{"title":"Green-to-Clean","desc":"Rescue swim","price":"From $349"}]},
                {"type":"services_grid","items":[{"icon":"🪣","title":"Weekly Cleaning"},{"icon":"🔧","title":"Pump & Filter Repair"},{"icon":"🌱","title":"Pool Openings"},{"icon":"❄️","title":"Winter Closings"},{"icon":"💦","title":"Water Testing"},{"icon":"🧪","title":"Chemical Balance"}]},
                {"type":"trust_strip","items":["🧪 CPO-Certified Techs","🚤 Salt Water & Chlorine","⭐ 4.8 · 156 Reviews"]},
                {"type":"location_card","address":"Serving the metro area and 30-mile radius","google_maps":true},
                {"type":"cta_button_large","label":"Check If Your Street Is On Our Route","icon":"🌊","action":"tel:"}
            ]
        },
        {
            "id": "biz_auto_detailing",
            "name": "Auto Detailing",
            "type": "business_card",
            "category": "business_card",
            "niche": "Auto Detailing",
            "icon": "AD",
            "description": "Auto detailing card: 'mobile service' badge, package cards with from-prices (wash, full detail, ceramic), call/book row, before/after trust strip, 5★ review quotes, socials",
            "preview_colors": ["#0f172a","#f97316","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1c1917 55%, #431407 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Mobile Service — We Come To You"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Showroom Shine At Your Driveway"},
                {"type":"title_block","headline":"Mirror Finish Mobile Detailing","subtitle":"Interior · Exterior · Ceramic Coating"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Book Appointment","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Express Wash & Vac","desc":"45 minutes","price":"From $59"},{"title":"Full Interior + Exterior Detail","desc":"3-4 hours","price":"From $199"},{"title":"Paint Correction","desc":"Swirl & scratch removal","price":"From $399"},{"title":"Ceramic Coating","desc":"Multi-year protection","price":"From $799"}]},
                {"type":"trust_strip","items":["🚐 We Come To You","🧴 pH-Neutral Products","📸 Before & After Photos","⭐ 5.0 · 214 Reviews"]},
                {"type":"review_strip","rating":"5.0","count":214,"source":"Google","quotes":["\"It looks better than the day I bought it.\" — Chris L.","\"Came to my office lot, done before lunch.\" — Sonya R."]},
                {"type":"cta_button_large","label":"Get My Detailing Quote","icon":"🚗","action":"cal:"},
                {"type":"social_strip","platforms":["instagram","tiktok","facebook"]}
            ]
        },
        {
            "id": "biz_handyman",
            "name": "Handyman",
            "type": "business_card",
            "category": "business_card",
            "niche": "Handyman",
            "icon": "HM",
            "description": "Handyman card: 'free estimates, no job too small' lines, service tiles (drywall, doors, trim, fixtures, assembly), call/text/book row, punctual trust chips, hours and phone",
            "preview_colors": ["#f8fafc","#0d9488","#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #f0fdfa 0%, #ccfbf1 55%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"No Job Too Small"},
                {"type":"title_block","headline":"Honey-Do Home Repair","subtitle":"Repairs · Installs · Odd Jobs · Free Estimates"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text a Photo","action":"sms:"},{"icon":"📅","label":"Book a Visit","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Drywall & Paint","desc":"Patches, holes, touch-ups","price":"Free estimate"},{"title":"Doors & Trim","desc":"Hang, adjust, replace","price":"Free estimate"},{"title":"Fixtures & Fans","desc":"Lights, faucets, ceiling fans","price":"Free estimate"},{"title":"Assembly & Mounting","desc":"Furniture, TVs, shelves","price":"Free estimate"}]},
                {"type":"services_grid","items":[{"icon":"🪚","title":"Carpentry"},{"icon":"🎨","title":"Drywall & Paint"},{"icon":"🚪","title":"Door Repair"},{"icon":"💡","title":"Light Fixtures"},{"icon":"🧰","title":"Furniture Assembly"},{"icon":"🪜","title":"Small Remodels"}]},
                {"type":"trust_strip","items":["🕒 Shows Up On Time","🪪 Licensed & Insured","💲 Hourly Or Flat Quote","⭐ 4.9 · 88 Reviews"]},
                {"type":"promo_pill","text":"🧰 Bundle three small jobs in one visit"},
                {"type":"office_info","hours":"Mon-Sat 8am-6pm","phone":"(555) 033-1180"},
                {"type":"cta_button_large","label":"Send a Photo, Get a Quote","icon":"📸","action":"sms:"}
            ]
        },
        {
            "id": "biz_trash_can_cleaning",
            "name": "Trash Can Cleaning",
            "type": "business_card",
            "category": "business_card",
            "niche": "Trash Can Cleaning",
            "icon": "TC",
            "description": "Trash can cleaning card: monthly-plan badge, subscription cards (monthly, one-time, extra bins), what-we-do bullets, 'deodorize & sanitize' chips, booking CTA, route-area badge",
            "preview_colors": ["#022c22","#22c55e","#f0fdf4"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Bin Day Service — We Come To Your Curb"},
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Clean Bins. No Smell. No Bugs."},
                {"type":"title_block","headline":"Fresh Bin Co.","subtitle":"Curbside Trash Can Cleaning & Deodorizing"},
                {"type":"cta_button_large","label":"Start My Monthly Plan","icon":"🗑️","action":"cal:"},
                {"type":"service_cards","items":[{"title":"Monthly Plan","desc":"Both bins, every month","price":"From $29/mo"},{"title":"One-Time Deep Clean","desc":"First visit or spring clean","price":"From $59"},{"title":"Extra Bins","desc":"Recycling & yard waste","price":"From $9/bin"},{"title":"Neighborhood Route","desc":"Group deal for neighbors","price":"Custom"}]},
                {"type":"feature_bullets","items":[{"icon":"💦","text":"Power-washed inside and out"},{"icon":"🧴","text":"Pet-safe sanitizer and deodorizer"},{"icon":"🦟","text":"No more flies, maggots or stink"},{"icon":"♻️","text":"Wastewater drained to your lawn, not the storm drain"}]},
                {"type":"trust_strip","items":["🧴 Eco-Friendly & Pet-Safe","📅 Courteous Curb Service","⭐ 5.0 · 74 Reviews"]},
                {"type":"location_card","address":"Serving our neighborhood routes — check your street","google_maps":true},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book","action":"cal:"}]}
            ]
        },
        {
            "id": "biz_courier",
            "name": "Courier & Delivery",
            "type": "business_card",
            "category": "business_card",
            "niche": "Courier",
            "icon": "CR",
            "description": "Courier card: 'same-day' badge, service cards (same-day, scheduled, medical STAT, lockbox/route), text/photograph action row, on-time trust chips, dispatch hours and phone block",
            "preview_colors": ["#0f172a","#38bdf8","#f0f9ff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0f172a 55%, #082f49 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Dispatch Open · Same-Day"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Delivered On Time, Every Time"},
                {"type":"title_block","headline":"Swiftline Courier","subtitle":"Same-Day Delivery · Medical STAT · Scheduled Routes"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call Dispatch","action":"tel:"},{"icon":"💬","label":"Text a Request","action":"sms:"},{"icon":"📅","label":"Schedule Pickup","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Same-Day Courier","desc":"Direct point-to-point","price":"From $18"},{"title":"Medical STAT","desc":"Lab, pharmacy, specimens","price":"Priority rate"},{"title":"Scheduled Routes","desc":"Daily or weekly runs","price":"Contract"},{"title":"Fragile & Lockbox","desc":"Signed, photographed delivery","price":"Add-on"}]},
                {"type":"services_grid","items":[{"icon":"⚡","title":"Same-Day"},{"icon":"🩺","title":"Medical STAT"},{"icon":"🏢","title":"Office Documents"},{"icon":"📦","title":"Auto Parts"},{"icon":"🔁","title":"Recurring Routes"},{"icon":"📍","title":"Live Tracking"}]},
                {"type":"trust_strip","items":["⏱️ Live ETA & Photo Proof","🪪 Bonded & Background-Checked","⭐ 4.9 · 210 Reviews"]},
                {"type":"office_info","hours":"Dispatch Mon-Fri 6am-8pm · Sat 7am-4pm","phone":"(555) 041-7702"},
                {"type":"cta_button_large","label":"Request a Pickup Now","icon":"📦","action":"tel:"}
            ]
        },
        {
            "id": "biz_roofing",
            "name": "Roofing",
            "type": "business_card",
            "category": "business_card",
            "niche": "Roofing",
            "icon": "RF",
            "description": "Roofing card: storm/emergency inspection badge, roof-type service cards (repair, replacement, gutters, inspections), 'free inspection' CTA, insurance-claim chips, review strip",
            "preview_colors": ["#0f172a","#f59e0b","#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1c1917 0%, #0f172a 55%, #451a03 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Storm Damage Inspections Available"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Strong Roofs. Honest Estimates."},
                {"type":"title_block","headline":"Ridgeline Roofing & Exteriors","subtitle":"Repairs · Replacements · Storm & Insurance Claims"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Free Inspection","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Roof Inspection","desc":"Drone & on-roof check","price":"Free"},{"title":"Roof Repair","desc":"Leaks, shingles, flashing","price":"From $350"},{"title":"Full Replacement","desc":"Shingle, metal, tile","price":"Free estimate"},{"title":"Gutters & Siding","desc":"Protect the whole exterior","price":"Free estimate"}]},
                {"type":"trust_strip","items":["🪪 Licensed & Insured","🛡️ Workmanship Warranty","🤝 We Handle The Insurance Claim","⭐ 4.9 · 167 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":168,"source":"Google","quotes":["\"They tarped our leak the same day and dealt with the insurer.\" — Beth C.","\"New roof in one day, yard cleaned spotless.\" — Ray M."]},
                {"type":"cta_button_large","label":"Book a Free Roof Inspection","icon":"🏠","action":"cal:"},
                {"type":"location_card","address":"Serving the metro area and surrounding counties","google_maps":true}
            ]
        },
        {
            "id": "biz_window_cleaning",
            "name": "Window Cleaning",
            "type": "business_card",
            "category": "business_card",
            "niche": "Window Cleaning",
            "icon": "WC",
            "description": "Window cleaning card: 'streak-free' badge, service cards (home, storefront, screens & tracks, hard-water removal), streak-free trust chips, quote CTA, review quotes",
            "preview_colors": ["#f8fafc","#38bdf8","#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #f0f9ff 0%, #e0f2fe 55%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Crystal Clear, Every Pane"},
                {"type":"title_block","headline":"Clearview Window Cleaning","subtitle":"Residential · Storefront · Screens & Tracks"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book a Clean","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Home Interior + Exterior","desc":"In & out, screens, sills","price":"From $149"},{"title":"Storefront Route","desc":"Weekly or bi-weekly","price":"From $45/visit"},{"title":"Screens & Tracks","desc":"Washed and wiped","price":"Add-on"},{"title":"Hard-Water Removal","desc":"Sprinkler & mineral stains","price":"Custom"}]},
                {"type":"services_grid","items":[{"icon":"🪟","title":"Interior Glass"},{"icon":"🏠","title":"Exterior Glass"},{"icon":"🪟","title":"Screens & Tracks"},{"icon":"🏪","title":"Storefronts"},{"icon":"💧","title":"Hard-Water Removal"},{"icon":"🧼","title":"Post-Construction"}]},
                {"type":"trust_strip","items":["✨ Streak-Free Guarantee","🚿 Deionized Pure Water","⭐ 5.0 · 132 Reviews"]},
                {"type":"review_strip","rating":"5.0","count":134,"source":"Google","quotes":["\"The windows literally sparkle — worth every penny.\" — Grace T.","\"Our storefront has never looked this inviting.\" — Vito's Deli"]},
                {"type":"cta_button_large","label":"Get My Window Quote","icon":"🪟","action":"cal:"}
            ]
        },
        {
            "id": "biz_power_washing",
            "name": "Power Washing",
            "type": "business_card",
            "category": "business_card",
            "niche": "Power Washing",
            "icon": "PW",
            "description": "Power washing card: 'before/after photos' badge, surface service cards (driveway, house wash, roof, deck, gutters), free quote CTA, safe-detergent chips, review quotes",
            "preview_colors": ["#0f172a","#22d3ee","#ecfeff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #164e63 55%, #0f172a 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Bring Back The Curb Appeal"},
                {"type":"title_block","headline":"Blast Clean Exterior Washing","subtitle":"Driveways · House Wash · Roofs · Decks · Gutters"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📱","label":"Text a Photo","action":"sms:"},{"icon":"📅","label":"Book a Quote","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Driveway & Concrete","desc":"Oil, rust, grime","price":"From $149"},{"title":"House Soft Wash","desc":"Siding, soffits, eaves","price":"From $299"},{"title":"Roof Soft Wash","desc":"Black streaks gone, no damage","price":"From $349"},{"title":"Deck & Patio","desc":"Wood-safe pressure clean","price":"From $199"}]},
                {"type":"feature_bullets","items":[{"icon":"📸","text":"Before and after photos on every job"},{"icon":"🧪","text":"Plants and pets protected with safe detergents"},{"icon":"🪜","text":"No ladders — soft wash reaches high siding"},{"icon":"💲","text":"Flat quote before we start"}]},
                {"type":"trust_strip","items":["🛡️ Surface-Safe Methods","🪪 Insured","⭐ 4.9 · 141 Reviews"]},
                {"type":"cta_button_large","label":"Get a Free Surface Quote","icon":"💦","action":"sms:"}
            ]
        },
        {
            "id": "biz_electrical",
            "name": "Electrician",
            "type": "business_card",
            "category": "business_card",
            "niche": "Electrical",
            "icon": "EL",
            "description": "Electrician card: 'licensed master electrician' credentials, service cards (panel upgrades, EV chargers, recessed lighting, troubleshooting), emergency row, code-safe trust chips, review strip",
            "preview_colors": ["#0f172a","#a855f7","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 55%, #0f172a 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"credentials_header","name":"Dana Whitfield","title":"Master Electrician · Licensed & Insured","badges":["ME","20 Yrs","OSHA 30"]},
                {"type":"specialty_tags","items":["Panel Upgrades","EV Chargers","Recessed Lighting","Outlet Repair","Generators","Troubleshooting"]},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Book a Visit","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Panel & Service Upgrade","desc":"200A panels, subpanels","price":"Free estimate"},{"title":"EV Charger Install","desc":"Level 2, permit handled","price":"From $650"},{"title":"Recessed & Fixture Lighting","desc":"Kitchens, patios, soffits","price":"Per fixture"},{"title":"Troubleshooting & Repairs","desc":"Flickering, dead outlets, breakers","price":"Diagnostic fee applied"}]},
                {"type":"trust_strip","items":["⚡ Permits Pulled & Code-Compliant","🪪 Licensed & Insured","🛡️ Workmanship Warranty","⭐ 4.9 · 203 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":205,"source":"Google","quotes":["\"Cleaned up a mess another electrician left and passed inspection first try.\" — Nina P.","\"Charger installed in an afternoon, drywall patched too.\" — Sam O."]},
                {"type":"office_info","hours":"Mon-Fri 7am-6pm · Emergency call-outs","phone":"(555) 052-3388"},
                {"type":"cta_button_large","label":"Request an Electrical Quote","icon":"⚡","action":"cal:"}
            ]
        },
        {
            "id": "biz_pest_control",
            "name": "Pest Control",
            "type": "business_card",
            "category": "business_card",
            "niche": "Pest Control",
            "icon": "PC",
            "description": "Pest control card: 'same-day treatment' badge, pest grid (roaches, ants, rodents, termites, spiders, mosquitoes), quarterly-plan cards, family-and-pet-safe chips, review strip, booking CTA",
            "preview_colors": ["#022c22","#84cc16","#f7fee7"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #1a2e05, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Same-Day & Next-Day Treatment"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Gone For Good. Guaranteed."},
                {"type":"title_block","headline":"Perimeter Pest Solutions","subtitle":"Quarterly Protection · One-Time Treatments · Termite Specialists"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book Inspection","action":"cal:"}]},
                {"type":"services_grid","items":[{"icon":"🪳","title":"Roaches & Ants"},{"icon":"🐭","title":"Rodents"},{"icon":"🕷️","title":"Spiders"},{"icon":"🦟","title":"Mosquitoes"},{"icon":"🐜","title":"Termites"},{"icon":"🐝","title":"Wasps & Bee Hives"}]},
                {"type":"service_cards","items":[{"title":"Quarterly Protection Plan","desc":"Outside barrier + free re-treats","price":"From $69/visit"},{"title":"One-Time Treatment","desc":"Active infestation knock-down","price":"From $149"},{"title":"Termite Inspection","desc":"WDI report, treatment plan","price":"Free with plan"},{"title":"Rodent Proofing","desc":"Seal entry points, traps, sanitation","price":"Custom"}]},
                {"type":"trust_strip","items":["👨‍👩‍👧 Family & Pet Safe Once Dry","🪪 Licensed Technician","🔁 Free Re-Treats Between Visits","⭐ 4.9 · 388 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":391,"source":"Google","quotes":["\"Ants gone in two days, and they came back out for free when we spotted a straggler.\" — Jenna K.","\"They found the termite trail the inspector missed.\" — Omar A."]},
                {"type":"cta_button_large","label":"Get a Free Estimate","icon":"🐜","action":"cal:"}
            ]
        },
        {
            "id": "biz_lawn_care",
            "name": "Lawn Care",
            "type": "business_card",
            "category": "business_card",
            "niche": "Lawn Care",
            "icon": "LC",
            "description": "Lawn care card: weekly-mow badge, plan cards (mow & edge, fertilization, weed control, seasonal cleanups), photo-per-visit chips, quote CTA, review strip",
            "preview_colors": ["#022c22","#22c55e","#f0fdf4"],
            "card_type": "business-card",
            "gradient": "radial-gradient(circle at top left, #064e3b, #022c22, #0f172a)",
            "theme_key": "emerald_glass",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Weekly Mow Routes Open"},
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"The Best-Looking Yard On The Street"},
                {"type":"title_block","headline":"Greenline Lawn & Landscape","subtitle":"Mowing · Fertilization · Weed Control · Cleanups"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📱","label":"Text","action":"sms:"},{"icon":"📅","label":"Get a Quote","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Mow, Edge & Blow","desc":"Weekly or bi-weekly","price":"From $45/visit"},{"title":"Fertilization Program","desc":"6 rounds per year","price":"From $59/round"},{"title":"Weed & Pest Control","desc":"Pre-emergent + spot spray","price":"Add-on"},{"title":"Seasonal Cleanup","desc":"Leaves, mulch, bed reset","price":"From $199"}]},
                {"type":"feature_bullets","items":[{"icon":"📸","text":"A text and photo every time we finish"},{"icon":"🚜","text":"Sharp blades — cut, not torn, grass"},{"icon":"🗓️","text":"Same day each week, rain days moved"},{"icon":"🌱","text":"Fertilizer schedule tuned to your grass type"}]},
                {"type":"trust_strip","items":["🪪 Licensed & Insured","🛠️ Our Own Equipment","⭐ 4.9 · 276 Reviews"]},
                {"type":"cta_button_large","label":"Join a Mowing Route","icon":"🌿","action":"cal:"},
                {"type":"location_card","address":"Serving neighborhood routes in our county","google_maps":true}
            ]
        },
        {
            "id": "biz_insurance",
            "name": "Insurance Agency",
            "type": "business_card",
            "category": "business_card",
            "niche": "Insurance",
            "icon": "IN",
            "description": "Insurance agency card: licensed-agent credentials, coverage-line tags (auto, home, life, business), 'free coverage review' CTA, multi-carrier trust chips, consult booking",
            "preview_colors": ["#0f172a","#6366f1","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 55%, #0f172a 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"credentials_header","name":"Rosa Delgado","title":"Independent Insurance Agent · Licensed in 3 States","badges":["Agency Owner","15 Yrs"]},
                {"type":"specialty_tags","items":["Auto","Home","Renters","Life","Business","Umbrella"]},
                {"type":"trust_bar","text":"🔎 We shop multiple carriers for you — same price, better coverage is the goal"},
                {"type":"cta_button_large","label":"Free Coverage Review","icon":"🛡️","action":"cal:"},
                {"type":"action_grid_2x2","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📧","label":"Email","action":"mailto:"},{"icon":"📅","label":"Book a Review","action":"cal:"},{"icon":"📍","label":"Visit The Office","action":"maps:"}]},
                {"type":"service_cards","items":[{"title":"Auto & Home Bundle","desc":"Multi-policy savings","price":"Free quote"},{"title":"Renters & Condo","desc":"Protect your stuff","price":"From low monthly"},{"title":"Life & Final Expense","desc":"Term and whole life","price":"No medical exam options"},{"title":"Small Business Liability","desc":"Shops, contractors, offices","price":"Free quote"}]},
                {"type":"review_strip","rating":"4.9","count":97,"source":"Google","quotes":["\"She found us better coverage and saved us $41 a month.\" — Tony & Pat R.","\"Explained every option in plain English — never pushed.\" — Hannah L."]},
                {"type":"office_info","hours":"Mon-Fri 9am-5:30pm · Sat by appointment","phone":"(555) 061-2244"},
                {"type":"social_strip","platforms":["linkedin","facebook"]}
            ]
        },
        {
            "id": "biz_health_insurance",
            "name": "Health Insurance",
            "type": "business_card",
            "category": "business_card",
            "niche": "Health Insurance",
            "icon": "HI",
            "description": "Health insurance card: licensed-enrollment-agent header, marketplace/Medicare/ACA tags, 'free enrollment help' CTA, plans-next-to-you chips, review strip, phone/hours block",
            "preview_colors": ["#0f172a","#38bdf8","#f0f9ff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0c4a6e 0%, #0f172a 55%, #164e63 100%)",
            "theme_key": "ocean",
            "layout_blocks": [
                {"type":"credentials_header","name":"Elena Vasquez","title":"Licensed Health Insurance Agent · Marketplace Certified","badges":["ACA","Medicare","CMS"]},
                {"type":"specialty_tags","items":["Marketplace / ACA","Medicare Advantage","Dental & Vision","Self-Employed","Families","Small Business"]},
                {"type":"cta_button_large","label":"Free Enrollment Help","icon":"💬","action":"cal:"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book a Call","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Marketplace Plans","desc":"Subsidies & special enrollment","price":"Free help"},{"title":"Medicare Options","desc":"Parts A, B, C and D","price":"Free review"},{"title":"Family & Kids","desc":"Coverage that fits your budget","price":"Free help"},{"title":"Self-Employed & Small Biz","desc":"Owner, 1099, 2-50 employees","price":"Free help"}]},
                {"type":"trust_strip","items":["✅ Marketplace Certified","🤝 We Compare Plans For You","🚫 No Cost For Our Help","⭐ 4.9 · 84 Reviews"]},
                {"type":"bullet_list","items":["We check every plan you qualify for, not just one carrier","We handle the paperwork and the enrollment portal","We answer the phone during open enrollment","Year-round help with claims questions"]},
                {"type":"office_info","hours":"Mon-Fri 9am-6pm · Sat 10am-2pm","phone":"(555) 063-5510"}
            ]
        },
        {
            "id": "biz_finance",
            "name": "Finance & Accounting",
            "type": "business_card",
            "category": "business_card",
            "niche": "Finance/Accounting",
            "icon": "FA",
            "description": "Accounting firm card: CPA credentials header, service cards (bookkeeping, tax prep, payroll, advisory), credentials badges, 'free discovery call' CTA, review strip",
            "preview_colors": ["#1c1105","#d97706","#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #451a03 0%, #1c1105 55%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"credentials_header","name":"Michael Tran, CPA","title":"CPA · Small Business Tax & Bookkeeping","badges":["CPA","QuickBooks ProAdvisor"]},
                {"type":"specialty_tags","items":["Bookkeeping","Tax Prep","Payroll","S-Corp Elections","Get My Books Cleaned Up"]},
                {"type":"cta_button_large","label":"Book a Free Discovery Call","icon":"📊","action":"cal:"},
                {"type":"action_grid_2x2","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📧","label":"Email","action":"mailto:"},{"icon":"📅","label":"Schedule Call","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Monthly Bookkeeping","desc":"Income, expenses, reconciliations","price":"Monthly plan"},{"title":"Tax Preparation","desc":"Business & personal returns","price":"Flat fee"},{"title":"Payroll","desc":"Employees, 1099s, filings","price":"Per run"},{"title":"Catch-Up & Cleanup","desc":"Years behind? We fix it","price":"Custom quote"}]},
                {"type":"trust_strip","items":["🪪 Licensed CPA","📚 QuickBooks Certified","🔐 Secure Document Portal","⭐ 4.9 · 112 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":114,"source":"Google","quotes":["\"Our books went from messy to spotless in six weeks.\" — Danielle F.","\"He explained our S-Corp savings in one call.\" — Marco P."]},
                {"type":"office_info","hours":"Mon-Fri 9am-5pm · Remote anywhere","phone":"(555) 067-8800"},
                {"type":"social_strip","platforms":["linkedin","facebook"]}
            ]
        },
        {
            "id": "biz_automotive",
            "name": "Auto Repair",
            "type": "business_card",
            "category": "business_card",
            "niche": "Automotive",
            "icon": "AU",
            "description": "Auto repair shop card: 'free brake inspection' badge, service cards (oil, brakes, diagnostics, tires), ASE-certified trust chips, call/book/directions row, hours block, review strip",
            "preview_colors": ["#0f172a","#ef4444","#ffffff"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #1c1917 55%, #450a0a 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Free Brake & Battery Inspection"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Honest Auto Repair"},
                {"type":"title_block","headline":"Garage 44 Auto Repair","subtitle":"Oil · Brakes · Diagnostics · Tires · Check-Engine Light"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Book Appointment","action":"cal:"},{"icon":"📍","label":"Directions","action":"maps:"}]},
                {"type":"service_cards","items":[{"title":"Oil Change & Inspection","desc":"Synthetic or conventional","price":"From $59"},{"title":"Brakes","desc":"Pads, rotors, fluid","price":"Free inspection"},{"title":"Engine Diagnostics","desc":"Check-engine light read","price":"Applied to repair"},{"title":"Tires & Alignment","desc":"Mount, balance, align","price":"Free rotation with service"}]},
                {"type":"trust_strip","items":["🔧 ASE-Certified Techs","🪪 Licensed & Insured","🛠️ 24-Month Warranty","⭐ 4.9 · 445 Reviews"]},
                {"type":"hours_block","today":"Today: 7:30am-6pm","week":[{"day":"Mon-Fri","hours":"7:30am-6pm"},{"day":"Sat","hours":"8am-2pm"},{"day":"Sun","hours":"Closed"}]},
                {"type":"review_strip","rating":"4.9","count":448,"source":"Google","quotes":["\"They showed me the worn pads before changing anything.\" — Tony S.","\"Fixed a car two other shops gave up on.\" — Yvette M."]},
                {"type":"location_block","address":"44 Industrial Way, next to the car wash","map_slot":true}
            ]
        },
        {
            "id": "lessons_classes",
            "name": "Lessons & Classes",
            "type": "bio_link",
            "category": "bio_link",
            "niche": "Lessons & Classes",
            "icon": "LS",
            "description": "Tutoring / lesson studio bio link: instructor introduction, 'book a trial lesson' CTA, class cards with rates (1:1, small group, online, exam prep), schedule chips, parent testimonial",
            "preview_colors": ["#831843","#ec4899","#fce7f3"],
            "card_type": "bio-link",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 55%, #a21caf 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"medium","catchphrase":"Learn It For Real"},
                {"type":"title_block","headline":"Ms. Rivera's Tutoring Studio","subtitle":"1:1 & Small-Group Lessons · In Person or Online"},
                {"type":"cta_button_large","label":"Book a Trial Lesson","icon":"📚","action":"cal:"},
                {"type":"service_cards","items":[{"title":"1:1 Lessons","desc":"45 min · your pace","price":"From $45/lesson"},{"title":"Small Group","desc":"3-4 students","price":"From $25/student"},{"title":"Exam Prep","desc":"SAT, ACT, algebra, chemistry","price":"Packages"},{"title":"Online Lessons","desc":"Zoom + shared whiteboard","price":"Same rate"}]},
                {"type":"specialty_tags","items":["Math","Chemistry","Reading","Piano","Spanish","SAT & ACT"]},
                {"type":"trust_strip","items":["🎓 Certified Teacher","🧑‍🏫 12 Years Experience","📝 Progress Notes Every Month"]},
                {"type":"testimonial_slot","quote":"\"My daughter went from a C to an A in one semester.\" — parent of a 9th grader"},
                {"type":"skill_cloud","items":["Math","Chemistry","Reading","SAT & ACT","Piano","Spanish"]},
                {"type":"social_strip","platforms":["instagram","facebook","youtube"]}
            ]
        },
        {
            "id": "page_wedding",
            "name": "Wedding Vendor",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Weddings",
            "icon": "WD",
            "description": "Wedding vendor page: romantic hero with 'now booking dates' badge, package cards with from-prices, gallery strip, 'check your date' CTA, planner testimonial, contact form",
            "preview_colors": ["#831843","#f472b6","#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #4c0519 0%, #831843 55%, #1e1b4b 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"hero","headline":"Maria & Co. Wedding Photography","subtitle":"Soft, candid wedding photos for couples who want to remember the day — not pose through it.","badge":"📅 Now booking selected dates","cta_primary":"Check Your Date","cta_secondary":"See Galleries"},
                {"type":"service_cards","items":[{"title":"The Elopement","desc":"4 hours · 150+ photos","price":"From $1,900"},{"title":"The Full Day","desc":"8 hours · 2 shooters · album","price":"From $3,400"},{"title":"Engagement Session","desc":"60-90 min at sunset","price":"Add-on"},{"title":"Custom Package","desc":"Multi-day, welcome party, video","price":"Custom quote"}]},
                {"type":"specialty_tags","items":["Photography","Videography","Florals","DJ","Catering","Venue Styling"]},
                {"type":"trust_bar","text":"💍 Trusted by 200+ couples · Published in regional wedding guides"},
                {"type":"testimonial_slot","quote":"\"She caught moments we didn't even know happened.\" — Monica & Alex, married Sept 2026"},
                {"type":"cta_button_large","label":"Check Your Date","icon":"💌","action":"cal:"},
                {"type":"email_capture","headline":"Get our wedding day photo checklist","button":"Send me the checklist"},
                {"type":"social_strip","platforms":["instagram","pinterest","youtube"]}
            ]
        },
        {
            "id": "page_travel",
            "name": "Travel & Stays",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Travel/Hospitality",
            "icon": "TR",
            "description": "Stay / retreat page: hero with 'book direct' badge, room or cabin cards with nightly rates, amenity chips, location block, guest testimonial, direct booking CTA, email capture",
            "preview_colors": ["#0f172a","#f97316","#fffbeb"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #7c2d12 55%, #164e63 100%)",
            "theme_key": "sunset",
            "layout_blocks": [
                {"type":"hero","headline":"Saltwind Cabins & Retreat","subtitle":"Waterfront cabins and quiet getaways. Direct booking means the best rate and no platform fees.","badge":"🔑 Just a few dates left this season","cta_primary":"Check Availability","cta_secondary":"See Cabins"},
                {"type":"service_cards","items":[{"title":"The Harbor Cabin","desc":"Sleeps 2 · fireplace · deck","price":"From $189/night"},{"title":"The Families' House","desc":"Sleeps 6 · kitchen · yard","price":"From $329/night"},{"title":"The Hammock Loft","desc":"Sleeps 4 · screened porch","price":"From $239/night"},{"title":"Multi-Week Stay","desc":"Slow down for a month","price":"Discount rates"}]},
                {"type":"specialty_tags","items":["Waterfront","Fireplace","Kitchen","Pet-Friendly","Free Kayaks","Fire Pit"]},
                {"type":"trust_strip","items":["🛎️ Book Direct & Save","🧹 Professionally Cleaned","🌅 Steps To The Water","⭐ 4.9 · 264 Reviews"]},
                {"type":"location_block","address":"18 Saltwind Lane, 90 minutes from the airport","map_slot":true},
                {"type":"review_strip","rating":"4.9","count":266,"source":"Google","quotes":["\"We sat on the deck every night and never once turned on the TV.\" — Patricia G.","\"Direct booking was easier than the platform and cheaper too.\" — Ray T."]},
                {"type":"cta_button_large","label":"Check Dates & Book Direct","icon":"🔑","action":"cal:"},
                {"type":"email_capture","headline":"Get seasonal dates and last-minute specials","button":"Notify Me"}
            ]
        },
        {
            "id": "page_recruitment",
            "name": "Recruitment & HR",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "Recruitment/HR",
            "icon": "RH",
            "description": "Recruiting firm page: hero with 'roles open now' badge, process timeline, service cards (hiring, HR compliance, payroll onboarding), candidate/employer split CTA, testimonial, lead form",
            "preview_colors": ["#0f172a","#6366f1","#ffffff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #1e1b4b 0%, #312e81 55%, #0f172a 100%)",
            "theme_key": "midnight",
            "layout_blocks": [
                {"type":"hero","headline":"Northstar Recruiting & HR","subtitle":"We fill the roles that keep your business running — and set up the HR paperwork behind them.","badge":"💼 Roles open now","cta_primary":"Hire With Us","cta_secondary":"Find Your Next Job"},
                {"type":"schedule_timeline","days":[{"day":"1. Discovery call","events":["What the role really needs"]},{"day":"2. Shortlist","events":["Screened candidates within a week"]},{"day":"3. Interviews","events":["We schedule and debrief"]},{"day":"4. Offer & onboarding","events":["Contract, checklists, first-day plan"]}]},
                {"type":"service_cards","items":[{"title":"Direct Hire","desc":"Sales, ops, admin, trades","price":"% of first-year salary"},{"title":"Contract Staffing","desc":"Temp-to-perm coverage","price":"Hourly markup"},{"title":"HR Setup & Compliance","desc":"Handbook, policies, posters","price":"Flat project"},{"title":"Onboarding & Payroll","desc":"Paperwork made new-hire simple","price":"Monthly per employee"}]},
                {"type":"bullet_list","items":["Average time to shortlist: 6 business days","Every candidate screened for your must-haves, not keyword roulette","HR paperwork handled before the first day","Support for both employers and candidates"]},
                {"type":"testimonial_slot","quote":"\"We hired two people who are still with us three years later.\" — Cornerstone Roofing"},
                {"type":"cta_button_large","label":"Book a Hiring Discovery Call","icon":"🤝","action":"cal:"},
                {"type":"lead_form","form_title":"Tell us about the role","fields":["name","email","company"],"button":"Start the Search"}
            ]
        },
        {
            "id": "page_it_services",
            "name": "IT Services",
            "type": "mini_page",
            "category": "mini_page",
            "niche": "IT/Tech",
            "icon": "IT",
            "description": "IT / managed-services page: hero with 'free IT assessment', service cards (helpdesk, backup, network, security), response-time stats, trust chips, onboarding steps, lead form",
            "preview_colors": ["#0f172a","#38bdf8","#f0f9ff"],
            "card_type": "mini-page",
            "gradient": "linear-gradient(135deg, #0f172a 0%, #164e63 55%, #0c4a6e 100%)",
            "theme_key": "cyber_dark",
            "layout_blocks": [
                {"type":"hero","headline":"Managed IT for Small Teams","subtitle":"Helpdesk, cloud, backups and cybersecurity — one flat monthly plan, real humans on the phone.","badge":"🖥️ Free IT assessment","cta_primary":"Get an Assessment","cta_secondary":"See Services"},
                {"type":"stat_row","items":[{"value":"< 10 min","label":"Average response"},{"value":"99.98%","label":"Uptime"},{"value":"40+","label":"Small teams served"}]},
                {"type":"service_cards","items":[{"title":"Helpdesk & Support","desc":"Remote and on-site","price":"Per seat, monthly"},{"title":"Cloud & Email","desc":"Microsoft 365, Google, migrations","price":"Per seat"},{"title":"Backup & Recovery","desc":"Tested restores, not just backups","price":"Per device"},{"title":"Security & Monitoring","desc":"EDR, patching, phishing training","price":"Per seat"}]},
                {"type":"feature_bullets","items":[{"icon":"📞","text":"Call or ticket — no bots, no runaround"},{"icon":"🛡️","text":"Patching and monitoring included"},{"icon":"🗺️","text":"Start with a free assessment and a written plan"},{"icon":"💾","text":"Restore drills prove your backups actually work"}]},
                {"type":"trust_strip","items":["🪪 Insured & Bonded","🔐 SOC 2-Aligned Practices","⭐ 4.9 · 61 Reviews"]},
                {"type":"cta_button_large","label":"Get a Free IT Assessment","icon":"🧑‍💻","action":"cal:"},
                {"type":"lead_form","form_title":"Where should we send your assessment?","fields":["name","email","company"],"button":"Request Assessment"}
            ]
        },
        {
            "id": "biz_solar",
            "name": "Solar & Energy",
            "type": "business_card",
            "category": "business_card",
            "niche": "Solar/Green Energy",
            "icon": "SE",
            "description": "Solar company card: 'free savings estimate' badge, quote/savings service cards (solar install, batteries, EV chargers, roof solar readiness), financing & rebate chips, review strip, estimate CTA",
            "preview_colors": ["#1c1105","#f59e0b","#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #1c1917 0%, #78350f 55%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Free Roof & Savings Estimate"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Lower Bills. Clean Power."},
                {"type":"title_block","headline":"Sunhaven Solar","subtitle":"Solar Installation · Home Batteries · EV Chargers"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"📅","label":"Get Estimate","action":"cal:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"service_cards","items":[{"title":"Solar Installation","desc":"28% tax credit applied","price":"Free savings plan"},{"title":"Home Battery Backup","desc":"Keep the lights on at night","price":"Free quote"},{"title":"EV Charger Install","desc":"Level 2 at home","price":"Bundle discount"},{"title":"System Health Check","desc":"Existing system not performing?","price":"Free inspection"}]},
                {"type":"value_props","bullets":["☀️ Production estimate from your actual roof shape and shading","💲 0% financing and $0-down options","🎁 Local utility rebates handled for you","📈 Monitor every panel from your phone"]},
                {"type":"trust_strip","items":["🪪 Licensed & Insured","🔧 25-Year Workmanship Warranty","⭐ 4.9 · 143 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":145,"source":"Google","quotes":["\"Twelve panels went up in a day — first electric bill was $14.\" — Sylvia P.","\"Our installer kept our battery on through two outages.\" — Greg N."]},
                {"type":"cta_button_large","label":"See My Savings Estimate","icon":"☀️","action":"cal:"}
            ]
        },
        {
            "id": "biz_home_improvement",
            "name": "Home Improvement",
            "type": "business_card",
            "category": "business_card",
            "niche": "Home Improvement",
            "icon": "UP",
            "description": "Remodeler card: 'licensed contractor' credentials, project-type cards (kitchen, bath, decks, additions, floors), free on-site estimate CTA, schedule & cleanup trust chips, review strip",
            "preview_colors": ["#1c1105","#d97706","#fffbeb"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #451a03 0%, #1c1105 55%, #0f172a 100%)",
            "theme_key": "gold_premium",
            "layout_blocks": [
                {"type":"credentials_header","name":"Evan Brooks","title":"General Contractor · Licensed & Insured · License #GC-1188","badges":["GC-1188","20 Yrs","BBB A+"]},
                {"type":"specialty_tags","items":["Kitchens","Bathrooms","Decks","Additions","Flooring","Whole-Home Remodels"]},
                {"type":"cta_button_large","label":"Book a Free On-Site Estimate","icon":"🔨","action":"cal:"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call","action":"tel:"},{"icon":"💬","label":"Text","action":"sms:"},{"icon":"📅","label":"Book Visit","action":"cal:"}]},
                {"type":"service_cards","items":[{"title":"Kitchen Remodel","desc":"Layout, cabinets, counters, lighting","price":"Free estimate"},{"title":"Bathroom Remodel","desc":"Tile, vanities, walk-in showers","price":"Free estimate"},{"title":"Decks & Patios","desc":"New builds & resurfaces","price":"Free estimate"},{"title":"Additions & Rooms","desc":"Permits, framing, finishes","price":"Free estimate"}]},
                {"type":"schedule_timeline","days":[{"day":"1. Free estimate","events":["Measure, photos, real numbers"]},{"day":"2. Plans & permits","events":["We pull the permits and lock the schedule"]},{"day":"3. Build","events":["Daily updates and a tidy site"]},{"day":"4. Walkthrough","events":["Punch list closed before final payment"]}]},
                {"type":"trust_strip","items":["🪪 Licensed & Insured","📆 Schedule We Keep","🧹 Daily Site Cleanup","⭐ 4.9 · 106 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":108,"source":"Google","quotes":["\"They hit the date they promised and left the site cleaner than they found it.\" — Brenda L.","\"Our kitchen is exactly the rendering, down to the tile.\" — Paul & Renee"]},
                {"type":"location_card","address":"Serving the metro area — free estimates within 25 miles","google_maps":true}
            ]
        },
        {
            "id": "biz_local_shop",
            "name": "Local Shop",
            "type": "business_card",
            "category": "business_card",
            "niche": "Local Shops",
            "icon": "SH",
            "description": "Local storefront card: open-hours badge, 'visit us' actions (call, directions, text), hours block with today highlighted, what-we-carry grid, address map pin, review strip",
            "preview_colors": ["#f8fafc","#0d9488","#0f172a"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #f0fdfa 0%, #ccfbf1 55%, #f8fafc 100%)",
            "theme_key": "ghost_white",
            "layout_blocks": [
                {"type":"hours_badge","status":"open","text":"🟢 Open Now · Until 7pm"},
                {"type":"avatar","style":"rounded_square","size":"medium","catchphrase":"Your Corner Shop Since 2008"},
                {"type":"title_block","headline":"Fern & Pine Mercantile","subtitle":"Home Goods · Local Makers · Gifts & Essentials"},
                {"type":"action_row_3","items":[{"icon":"📞","label":"Call The Shop","action":"tel:"},{"icon":"📍","label":"Directions","action":"maps:"},{"icon":"💬","label":"Text","action":"sms:"}]},
                {"type":"services_grid","items":[{"icon":"🏺","title":"Home Goods"},{"icon":"🧺","title":"Local Makers"},{"icon":"🎁","title":"Gifts"},{"icon":"🕯️","title":"Candles & Scents"},{"icon":"☕","title":"Pantry & Coffee"},{"icon":"🎀","title":"Gift Wrapping"}]},
                {"type":"hours_block","today":"Today: 10am-7pm","week":[{"day":"Mon-Fri","hours":"10am-7pm"},{"day":"Sat","hours":"9am-8pm"},{"day":"Sun","hours":"11am-4pm"}]},
                {"type":"location_block","address":"212 Maple Ave, in the old bank building","map_slot":true},
                {"type":"trust_strip","items":["🤝 Shop Local","♻️ Refill Station In-Store","⭐ 4.9 · 178 Reviews"]},
                {"type":"review_strip","rating":"4.9","count":181,"source":"Google","quotes":["\"That's the one stop where I'm never rushed.\" — Tammy R.","\"Unique finds and the owners actually remember you.\" — Will H."]}
            ]
        },
        {
            "id": "biz_nail_salon",
            "name": "Nail Salon Business Card",
            "type": "business_card",
            "category": "business_card",
            "niche": "Nail Salons",
            "icon": "NS",
            "description": "A soft, polished kinetic card for nail salons and nail techs — shows services, hours, reviews, and a one-tap booking button.",
            "preview_colors": ["#F7C9D0","#2B2024","#D4A373"],
            "card_type": "business-card",
            "gradient": "linear-gradient(135deg, #F7C9D0 0%, #D4A373 100%)",
            "theme_key": "rose",
            "layout_blocks": [
                {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Manicures, Pedicures & Nail Art"},
                {"type":"title_block","headline":"Luxe Nail Studio","subtitle":"Manicures, Pedicures & Nail Art"},
                {"type":"service_cards","items":[{"title":"Manicure","desc":"Classic, gel or spa — shaped and polished"},{"title":"Pedicure","desc":"Soak, scrub, massage and polish"},{"title":"Gel Nails","desc":"Long-lasting shine, chip-resistant"},{"title":"Acrylics","desc":"Full sets, fills and refills"},{"title":"Nail Art","desc":"Custom designs, chrome and charms"}]},
                {"type":"hours_badge","status":"open","text":"Open Today · 9:00 AM – 7:00 PM"},
                {"type":"review_strip","rating":"4.9","count":230,"source":"Google","quotes":["\"Best gel set I've ever had!\" — Maya R."]},
                {"type":"cta_button_large","label":"Book Your Appointment","icon":"📅","action":"cal:"},
                {"type":"social_strip","platforms":["instagram","tiktok"]}
            ]
        }
    ]);
    // The template catalogue obeys the plan's OWN whitelist as well as the premium tier, so a
    // template this plan does not include is badged locked here exactly as it is refused on create.
    let allowed = crate::features::allowed_templates(&state, tenant_id).await?;
    annotate_catalogue(
        &mut items,
        granted,
        crate::features::template_tier,
        allowed.as_deref(),
    );
    Ok(Json(items))
}
