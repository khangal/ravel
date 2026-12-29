//! Printing stored items for a person at a terminal.

use std::path::Path;

use crate::change::Closing;
use crate::record::{Item, Kind, Status};
use crate::reference;
use crate::waiting::Waits;

/// One indented line: when it comes up, or its kind, then reference and title.
/// Below it, what the item waits for and the next step.
pub fn item_line(project: &str, item: &Item, waits: &Waits) -> String {
    let content = &item.content;
    let when = match (content.kind, content.review_on) {
        (Kind::FollowUp, Some(date)) => date.to_string(),
        (Kind::FollowUp, None) if waits.holds(item) => "no date".to_owned(),
        (Kind::FollowUp, None) => "any day".to_owned(),
        (kind, _) => kind.word().to_owned(),
    };
    let mut out = line(&when, &reference::short(project, &item.id), &content.title);
    if let Some(text) = &content.waiting_on {
        out += &match waits.over(item) {
            true => detail(&format!("waited for {}, which is done", printable(text))),
            false => detail(&format!("waiting for {}", printable(text))),
        };
    }
    if let Some(next) = &content.next {
        out += &detail(&format!("next: {}", printable(next)));
    }
    out
}

/// More about the item on the line above, below its reference.
pub fn detail(text: &str) -> String {
    format!("{:14}{text}\n", "")
}

/// A last line that names what is missing from a view of several projects.
pub fn unreadable_text(slugs: &[String]) -> String {
    match slugs {
        [] => String::new(),
        _ => format!("\nCould not read: {}\n", printable(&slugs.join(", "))),
    }
}

pub fn line(when: &str, reference: &str, title: &str) -> String {
    format!("  {when:<10}  {reference}  {}\n", printable(title))
}

/// An idea that is closed was never done.
pub fn status_word(status: Status, kind: Kind) -> &'static str {
    match (status, Closing::of(kind)) {
        (Status::Open, _) => "open",
        (Status::Done, Closing::Done) => "done",
        (Status::Done, Closing::Dropped) => "dropped",
    }
}

/// A title among those of other items, where an idea could pass for work.
pub fn marked(kind: Kind, title: &str) -> String {
    match kind {
        Kind::Idea => format!("{title} (idea)"),
        _ => title.to_owned(),
    }
}

/// Stored text may come from other tools, so never let it drive the terminal.
pub fn printable(text: &str) -> String {
    let unsafe_char = |c: char| {
        c.is_control()
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    text.chars()
        .map(|c| if unsafe_char(c) { '\u{fffd}' } else { c })
        .collect()
}

/// What an item holds, by name and in display order.
pub fn fields(item: &Item) -> [(&'static str, Option<String>); 12] {
    let content = &item.content;
    let status = status_word(item.status, content.kind);
    [
        ("title", Some(content.title.clone())),
        ("kind", Some(content.kind.word().to_owned())),
        ("status", Some(status.to_owned())),
        ("next", content.next.clone()),
        ("waiting_on", content.waiting_on.clone()),
        ("review_on", content.review_on.map(|date| date.to_string())),
        ("source_url", content.source_url.clone()),
        ("key", content.key.clone()),
        ("session", item.session.clone()),
        ("completed", item.completed.map(|time| time.to_string())),
        ("outcome", item.outcome.clone()),
        ("body", Some(content.plain_body()).filter(|b| !b.is_empty())),
    ]
}

/// One item in full.
pub fn full_text(project: &str, item: &Item) -> String {
    let title = printable(&item.content.title);
    let mut out = format!("{}  {title}\n\n", reference::short(project, &item.id));
    for (name, value) in fields(item) {
        match (name, value) {
            ("title", _) | (_, None) => {}
            ("body", Some(text)) => out += &format!("\n{}", block(0, &text)),
            (_, Some(text)) => out += &format!("  {name:<10}  {}\n", printable(&text)),
        }
    }
    out
}

/// One word for a shell, quoted only when it has to be.
pub fn shell_quoted(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+@%:,=".contains(c);
    match !text.is_empty() && text.chars().all(plain) {
        true => text.to_owned(),
        false => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

/// A path with the home directory written as ~.
pub fn short_path(path: &Path, home: &Path) -> String {
    let text = match path.strip_prefix(home) {
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => path.display().to_string(),
    };
    printable(&text)
}

/// Several lines of stored text, each indented.
pub fn block(indent: usize, text: &str) -> String {
    text.lines()
        .map(|line| match line.trim().is_empty() {
            true => "\n".to_owned(),
            false => {
                // Tabs are harmless, and notes with code need them.
                let line: Vec<_> = line.split('\t').map(printable).collect();
                format!("{:indent$}{}\n", "", line.join("\t"))
            }
        })
        .collect()
}
