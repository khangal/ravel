//! Printing stored items for a person at a terminal.

use std::path::Path;

use crate::record::{Item, Kind};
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
        (kind, _) => kind.as_str().to_owned(),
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
            false => format!("{:indent$}{}\n", "", printable(line)),
        })
        .collect()
}
