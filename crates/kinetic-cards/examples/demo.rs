//! A local server with every template as a card, to click through in a real browser.
//!
//!     cargo run --example demo --features axum07
//!     open http://127.0.0.1:3088/            (list)   http://127.0.0.1:3088/k/biz_executive
//!
//! `/k/demo_links` is a bio link whose first two rows open the RSVP and pitch cards as pop-ups.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kinetic_cards::axum::{http::HeaderMap, response::Html, routing::get, Router};
use kinetic_cards::catalog;
use kinetic_cards::http::{self, Config, Editor, Kinetic, KineticHost, Lead, StoredCard};
use kinetic_cards::model::*;
use kinetic_cards::validate::CardSummary;

#[derive(Clone, Default)]
struct Demo {
    cards: Arc<Mutex<HashMap<String, (StoredCard, Vec<String>)>>>,
}

impl KineticHost for Demo {
    async fn card_by_slug(&self, slug: &str) -> Option<StoredCard> {
        self.cards.lock().unwrap().values().find(|(c, _)| c.slug == slug).map(|(c, _)| c.clone())
    }
    async fn editor(&self, _h: &HeaderMap) -> Option<Editor> {
        Some(Editor { user_id: "demo".into(), premium_themes: true, calling_code: "1".into() })
    }
    async fn card_for_editor(&self, _e: &Editor, id: &str) -> Option<StoredCard> {
        self.cards.lock().unwrap().get(id).map(|(c, _)| c.clone())
    }
    async fn save_content(&self, _e: &Editor, id: &str, content: &CardContent, links_to: &[String]) -> Result<(), String> {
        let mut m = self.cards.lock().unwrap();
        let e = m.get_mut(id).ok_or("no card")?;
        e.0.content = content.clone();
        e.1 = links_to.to_vec();
        Ok(())
    }
    async fn account_cards(&self, _e: &Editor) -> Vec<CardSummary> {
        self.cards.lock().unwrap().values().map(|(c, l)| CardSummary { id: c.id.clone(), slug: c.slug.clone(), name: c.content.header.name.clone(), links_to: l.clone() }).collect()
    }
    async fn linked_slugs(&self, _card: &StoredCard, ids: &[String]) -> Vec<(String, String)> {
        let m = self.cards.lock().unwrap();
        ids.iter().filter_map(|id| m.get(id).map(|(c, _)| (id.clone(), c.slug.clone()))).collect()
    }
    async fn save_lead(&self, card: &StoredCard, lead: Lead) -> Result<(), String> {
        println!("lead on {}: {:?}", card.slug, lead);
        Ok(())
    }
}

#[tokio::main]
async fn main() {
    let demo = Demo::default();
    {
        let mut m = demo.cards.lock().unwrap();
        for t in catalog::templates() {
            let card = StoredCard { id: t.id.clone(), slug: t.id.clone(), content: t.sample.clone(), show_powered_by: true };
            m.insert(t.id.clone(), (card, vec![]));
        }
        let mut bio = catalog::template("bio_creator").unwrap().sample.clone();
        bio.links.iter_mut().for_each(|l| l.featured = false);
        bio.links.insert(0, LinkRow { title: "RSVP: Founders Mixer".into(), url: String::new(), card: Some("rsvp_event".into()), open: Some(OpenMode::Popup), description: Some("Opens as a pop-up".into()), icon: Some(Icon::Ticket), featured: true, schedule: None, utm: None });
        bio.links.insert(1, LinkRow { title: "Pitch at Pitch Night".into(), url: String::new(), card: Some("pitch_submission".into()), open: Some(OpenMode::Popup), description: None, icon: Some(Icon::Mic), featured: false, schedule: None, utm: None });
        let links = kinetic_cards::card_refs(&bio);
        m.insert("demo_links".into(), (StoredCard { id: "demo_links".into(), slug: "demo_links".into(), content: bio, show_powered_by: true }, links));
    }
    let list: String = catalog::templates().iter().map(|t| format!("<li><a href=\"/k/{0}\">{0}</a> {1}</li>", t.id, t.name)).collect();
    let index = format!("<!doctype html><meta name=viewport content='width=device-width'><h1>Kinetic demo</h1><p><a href='/k/demo_links'>Card links demo</a></p><ul>{list}</ul>");
    let app = Router::new()
        .route("/", get(move || async move { Html(index.clone()) }))
        .merge(http::router(Kinetic::new(demo, Config::default())));
    let addr = "127.0.0.1:3088";
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    println!("http://{addr}/");
    kinetic_cards::axum::serve(listener, app).await.unwrap();
}
