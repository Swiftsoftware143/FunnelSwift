//! Backfill: old cards in, new content out. Reads JSON lines on stdin, one card per line:
//!
//!     {"id":"...", "template_id":"biz_executive", "theme":"ocean", "content":{ ...old JSON... }}
//!
//! Writes one JSON line per card on stdout:
//!
//!     {"id":"...", "ok":true, "content_v2":{...}, "links_to":[], "needs_review":false, "notes":[...]}
//!
//! and a summary on stderr. It writes nothing to the database: load the output yourself
//! (see INSTALL.md, step 5). Run it once as a dry run and read the notes first.
//!
//!     psql "$DATABASE_URL" -Atc "select json_build_object('id',id,'template_id',template_id,'theme',theme,'content',content) from kinetic_cards" \
//!       | cargo run -q --example migrate > kinetic_v2.jsonl

use std::io::{BufRead, Write};

use kinetic_cards::legacy::{convert, LegacyKeys};
use kinetic_cards::validate::Ctx;

fn main() {
    let keys = LegacyKeys::default();
    let ctx = Ctx { own_cards: Some(vec![]), ..Ctx::default() };
    let (mut ok, mut review, mut failed) = (0, 0, 0);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { continue };
        if line.trim().is_empty() {
            continue;
        }
        let row: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("skipped a line that isn't JSON: {e}");
                continue;
            }
        };
        let id = row["id"].as_str().map(str::to_string).unwrap_or_else(|| row["id"].to_string());
        let template = row["template_id"].as_str().unwrap_or("");
        let theme = row["theme"].as_str();
        let res = match convert(&row["content"], template, theme, &keys, &ctx) {
            Ok(c) => {
                ok += 1;
                if c.needs_review {
                    review += 1;
                }
                serde_json::json!({ "id": id, "ok": true, "content_v2": c.content, "links_to": kinetic_cards::card_refs(&c.content), "needs_review": c.needs_review, "notes": c.notes })
            }
            Err(notes) => {
                failed += 1;
                serde_json::json!({ "id": id, "ok": false, "notes": notes })
            }
        };
        writeln!(out, "{res}").unwrap();
    }
    eprintln!("{ok} converted ({review} worth a look), {failed} left on the old renderer");
}
