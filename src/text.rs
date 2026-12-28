//! Printing stored items for a person at a terminal.

use crate::record::{Item, Kind};
use crate::reference;

/// One indented line: when it comes up, or its kind, then reference and title.
pub fn item_line(project: &str, item: &Item) -> String {
    let when = match (item.content.kind, item.content.review_on) {
        (Kind::FollowUp, Some(date)) => date.to_string(),
        (Kind::FollowUp, None) => "any day".to_owned(),
        (kind, _) => kind.as_str().to_owned(),
    };
    format!(
        "  {when:<10}  {}  {}\n",
        reference::short(project, &item.id),
        printable(&item.content.title)
    )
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
