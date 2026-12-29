//! Printing stored items for a person at a terminal.

use std::path::Path;

use crate::record::{Item, Kind};
use crate::reference;

/// One indented line: when it comes up, or its kind, then reference and title.
pub fn item_line(project: &str, item: &Item) -> String {
    let when = match (item.content.kind, item.content.review_on) {
        (Kind::FollowUp, Some(date)) => date.to_string(),
        (Kind::FollowUp, None) => "any day".to_owned(),
        (kind, _) => kind.as_str().to_owned(),
    };
    line(
        &when,
        &reference::short(project, &item.id),
        &item.content.title,
    )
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
