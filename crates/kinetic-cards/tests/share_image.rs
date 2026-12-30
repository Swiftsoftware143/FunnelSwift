//! The link-preview image chain (kanban t_94bee226 + t_d8d5aa4b): one helper shared by the
//! legacy renderer and the v2 renderer, covering relative paths, the photo-block step, and the
//! generated card-preview fallback.

use kinetic_cards::catalog;
use kinetic_cards::model::*;
use kinetic_cards::render::{self, RenderOptions};

fn card() -> CardContent {
    catalog::template("blank_biz_card").unwrap().sample.clone()
}

fn opts() -> RenderOptions {
    let mut o = RenderOptions::default();
    o.page_url = Some("https://kntcrd.com/swiftsoftware/saas".into());
    o
}

fn og(html: &str) -> Vec<String> {
    html.split("<meta ")
        .filter(|m| m.starts_with("property=\"og:image\"") || m.starts_with("name=\"twitter:image\""))
        .filter_map(|m| m.split("content=\"").nth(1).and_then(|v| v.split('"').next()))
        .map(str::to_string)
        .collect()
}

#[test]
fn share_image_wins_and_relative_paths_resolve_on_the_canonical_origin() {
    let mut c = card();
    c.header.avatar_url = Some("https://cdn.example.com/avatar.png".into());
    c.share.image_url = Some("/api/v1/public/block-image/abc".into());
    let html = render::render_page(&c, &opts());
    let imgs = og(&html);
    assert_eq!(
        imgs,
        vec![
            "https://kntcrd.com/api/v1/public/block-image/abc".to_string(),
            "https://kntcrd.com/api/v1/public/block-image/abc".to_string()
        ],
        "the share image wins (root-relative accepted) and twitter:image mirrors it"
    );
    assert!(html.contains("<meta name=\"twitter:card\" content=\"summary_large_image\">"));

    // An absolute share image is kept exactly as written.
    c.share.image_url = Some("https://funnelswift.net/logo.png".into());
    let imgs = og(&render::render_page(&c, &opts()));
    assert_eq!(imgs[0], "https://funnelswift.net/logo.png");
}

#[test]
fn page_photo_block_beats_header_avatar() {
    let mut c = card();
    c.header.avatar_url = Some("/api/v1/public/block-image/avatar".into());
    c.header.cover_url = Some("https://cdn.example.com/cover.png".into());
    c.blocks.push(Block::Gallery(Gallery {
        title: None,
        items: vec![Image { url: "/api/v1/public/block-image/photo".into(), alt: String::new(), caption: None }],
    }));
    let imgs = og(&render::render_page(&c, &opts()));
    assert_eq!(imgs[0], "https://kntcrd.com/api/v1/public/block-image/photo");
    // Without a block photo the cover comes before the header avatar.
    let mut c2 = card();
    c2.header.avatar_url = Some("https://cdn.example.com/avatar.png".into());
    c2.header.cover_url = Some("https://cdn.example.com/cover.png".into());
    assert_eq!(og(&render::render_page(&c2, &opts()))[0], "https://cdn.example.com/cover.png");
    // Cover gone: the avatar (relative) is next.
    c2.header.cover_url = None;
    assert_eq!(og(&render::render_page(&c2, &opts()))[0], "https://cdn.example.com/avatar.png");
}

#[test]
fn no_image_at_all_falls_back_to_the_generated_card_preview() {
    let mut c = card();
    c.share.image_url = None;
    c.header.cover_url = None;
    c.header.avatar_url = None;
    c.header.logo_url = None;
    let mut o = opts();
    // Exactly what render_v2 passes: workspace site social image (empty) then the preview URL.
    o.og_image_fallbacks = vec![
        String::new(),
        "/api/v1/public/card-preview/saas.png?t=11db3aeb-a1e0-4ab4-8acf-8caec5b37518&v=1798492610".into(),
    ];
    let html = render::render_page(&c, &o);
    let want = "https://kntcrd.com/api/v1/public/card-preview/saas.png?t=11db3aeb-a1e0-4ab4-8acf-8caec5b37518&amp;v=1798492610";
    let imgs = og(&html);
    assert_eq!(imgs, vec![want.to_string(), want.to_string()], "og:image + twitter:image, absolute on the card's own origin");
    assert!(html.contains("rel=\"canonical\" href=\"https://kntcrd.com/swiftsoftware/saas\""));

    // A workspace site social image comes BEFORE the generated preview.
    o.og_image_fallbacks[0] = "https://funnelswift.net/site-og.png".into();
    let imgs = og(&render::render_page(&c, &o));
    assert_eq!(imgs[0], "https://funnelswift.net/site-og.png");

    // Nothing anywhere: no og:image (never FunnelSwift's marketing art), twitter:card still on.
    let html = render::render_page(&c, &opts());
    assert!(og(&html).is_empty());
    assert!(html.contains("<meta name=\"twitter:card\" content=\"summary_large_image\">"));
    assert!(!html.contains("og-funnelswift-card"));
}

#[test]
fn the_chain_helper_is_shared() {
    // The legacy renderer calls pick_share_image directly with its own candidate list.
    assert_eq!(
        render::pick_share_image("https://kntcrd.com", &["", "  ", "/api/x.png", "https://y/z.png"]),
        Some("https://kntcrd.com/api/x.png".to_string())
    );
    assert_eq!(render::pick_share_image("https://kntcrd.com", &[""]), None);
    assert_eq!(render::origin_of("https://kntcrd.com/swiftsoftware/saas"), "https://kntcrd.com");
    assert_eq!(render::origin_of("https://c.swiftsoftware.net/david"), "https://c.swiftsoftware.net");
}
