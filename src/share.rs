//! An item as a message for someone else, and the note that it was sent.

use jiff::civil::Date;

use crate::record::Item;
use crate::text::{block, printable};

/// The longest message that Discord takes without a subscription.
pub const CHAT_LIMIT: usize = 2000;

const NOTE: &str = "Shared with ";

/// Markdown, because chats show it. The rest of the item is for its keeper.
pub fn message(item: &Item) -> String {
    let content = &item.content;
    let mut out = format!("**{}**\n", printable(&content.title));
    let body = block(0, &without_notes(&content.plain_body()));
    let link = content.source_url.as_deref().map(printable);
    for part in [Some(body.trim_end().to_owned()), link] {
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            out += &format!("\n{part}\n");
        }
    }
    out
}

/// The paragraph to add once an item goes to someone, or None if it is there.
pub fn note(item: &Item, name: &str, today: Date) -> Option<String> {
    let note = format!("{NOTE}{name} on {today}.");
    let body = item.content.plain_body();
    if body
        .lines()
        .last()
        .is_some_and(|last| last.starts_with(&note))
    {
        return None;
    }
    Some(match &item.content.waiting_on {
        Some(other) if other != name => {
            format!("{note} Before that, it waited for {other}.")
        }
        _ => note,
    })
}

/// Who had an item earlier is nothing for the next reader.
fn without_notes(body: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        if !is_note(line) {
            kept.push(line);
        } else if lines.peek().is_some_and(|next| next.trim().is_empty()) {
            lines.next();
        }
    }
    kept.join("\n")
}

/// Whether Ravel wrote this line. A name may itself contain " on ".
fn is_note(line: &str) -> bool {
    line.starts_with(NOTE)
        && line.match_indices(" on ").any(|(at, on)| {
            let rest = &line[at + on.len()..];
            rest.split_once('.')
                .is_some_and(|(date, _)| date.len() == 10 && date.parse::<Date>().is_ok())
        })
}
