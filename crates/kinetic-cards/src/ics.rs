//! Add to calendar: an .ics file (RFC 5545) built from the card's `event` block. Works with
//! Apple Calendar, Google Calendar and Outlook. The place is the venue name only.

use crate::model::{Block, CardContent};
use crate::validate::unix_seconds;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

fn utc_stamp(unix: i64) -> String {
    let days = unix.div_euclid(86400);
    let secs = unix.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", secs / 3600, (secs % 3600) / 60, secs % 60)
}

fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in line.chars() {
        let n = ch.len_utf8();
        if count + n > 75 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(ch);
        count += n;
    }
    out.push_str("\r\n");
    out
}

/// `None` when the card has no event block (the route answers 404).
/// `uid_seed` should be stable per card (its id); `page_url` goes in the event so people can
/// get back to the card.
pub fn ics(c: &CardContent, uid_seed: &str, page_url: Option<&str>, now_unix: i64) -> Option<String> {
    let ev = c.blocks.iter().find_map(|b| if let Block::Event(e) = b { Some(e) } else { None })?;
    let start = unix_seconds(&ev.starts_at)?;
    let end = ev.ends_at.as_deref().and_then(unix_seconds).unwrap_or(start + 3600);
    let mut l = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//FunnelSwift//Kinetic cards//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        "BEGIN:VEVENT".into(),
        format!("UID:{}@kinetic", esc(uid_seed)),
        format!("DTSTAMP:{}", utc_stamp(now_unix)),
        format!("DTSTART:{}", utc_stamp(start)),
        format!("DTEND:{}", utc_stamp(end)),
        format!("SUMMARY:{}", esc(ev.title.as_deref().unwrap_or(&c.header.name))),
    ];
    let mut desc = Vec::new();
    if let Some(t) = &c.header.tagline {
        desc.push(t.clone());
    }
    if let Some(u) = &ev.online_url {
        desc.push(format!("Join: {u}"));
    }
    if let Some(u) = page_url {
        desc.push(format!("Details: {u}"));
    }
    if !desc.is_empty() {
        l.push(format!("DESCRIPTION:{}", esc(&desc.join("\n"))));
    }
    if let Some(v) = &ev.venue {
        l.push(format!("LOCATION:{}", esc(v)));
    } else if ev.online_url.is_some() {
        l.push("LOCATION:Online".into());
    }
    if let Some(u) = ev.online_url.as_ref().or(page_url.map(|s| s.to_string()).as_ref()) {
        l.push(format!("URL:{}", esc(u)));
    }
    l.push("END:VEVENT".into());
    l.push("END:VCALENDAR".into());
    Some(l.iter().map(|x| fold(x)).collect())
}
