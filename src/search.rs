//! Finding items by the words in them. Pure: the caller supplies the items.

use std::cmp::Reverse;

use serde::Serialize;

use crate::briefing::shorten;
use crate::record::{Item, Kind, Status};
use crate::reference;
use crate::text::{detail, line, marked, printable, unreadable_text};

/// How many words to show before the one that matched.
const LEAD: usize = 8;

/// Lowercase words. An item matches when it holds all of them, in any order.
pub struct Query(Vec<String>);

#[derive(Serialize)]
pub struct Found {
    /// None when every project was searched.
    project: Option<String>,
    items: Vec<Row>,
    unreadable: Vec<String>,
}

#[derive(Serialize)]
struct Row {
    id: String,
    #[serde(rename = "ref")]
    reference: String,
    kind: Kind,
    status: Status,
    title: String,
    next: Option<String>,
    source_url: Option<String>,
    /// The line that matched, when the title alone does not explain it.
    excerpt: Option<String>,
}

impl Query {
    pub fn new(arguments: &[String]) -> Result<Self, String> {
        let words: Vec<_> = arguments
            .iter()
            .flat_map(|argument| argument.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        match words.is_empty() {
            true => Err("nothing to search for: give one or more words".into()),
            false => Ok(Self(words)),
        }
    }

    fn row(&self, slug: &str, item: &Item) -> Option<Row> {
        let content = &item.content;
        let reference = reference::short(slug, &item.id);
        let (title, own_ref) = (content.title.to_lowercase(), reference.to_lowercase());
        let lines: Vec<_> = lines(item)
            .map(|line| (line, line.to_lowercase()))
            .collect();

        let mut excerpt = None;
        for word in &self.0 {
            if title.contains(word) || own_ref == *word {
                continue;
            }
            let (line, _) = lines.iter().find(|(_, lower)| lower.contains(word))?;
            excerpt.get_or_insert_with(|| around(line, word));
        }
        Some(Row {
            id: item.id.clone(),
            reference,
            kind: content.kind,
            status: item.status,
            title: shorten(&content.title),
            next: content.next.as_deref().map(shorten),
            source_url: content.source_url.clone(),
            excerpt,
        })
    }
}

/// Everything a person wrote about the item, apart from its title.
fn lines(item: &Item) -> impl Iterator<Item = &str> {
    let content = &item.content;
    let single = [&content.next, &content.waiting_on, &content.source_url];
    content
        .body
        .lines()
        .chain(single.into_iter().flatten().map(String::as_str))
        .chain(item.outcome.iter().flat_map(|text| text.lines()))
}

/// A line cut to start shortly before the word, because a paragraph is one line.
fn around(line: &str, word: &str) -> String {
    let words: Vec<_> = line.split_whitespace().collect();
    let at = words
        .iter()
        .position(|candidate| candidate.to_lowercase().contains(word))
        .unwrap_or(0);
    let start = at.saturating_sub(LEAD);
    let cut = if start > 0 { "… " } else { "" };
    shorten(&format!("{cut}{}", words[start..].join(" ")))
}

impl Found {
    /// Open items first, each group from new to old.
    pub fn new<'a>(
        project: Option<&str>,
        items: impl IntoIterator<Item = (&'a str, &'a Item)>,
        unreadable: Vec<String>,
        query: &Query,
    ) -> Self {
        let mut found: Vec<_> = items
            .into_iter()
            .filter_map(|(slug, item)| Some((item, query.row(slug, item)?)))
            .collect();
        found.sort_by_key(|(item, _)| {
            let closed = item.status == Status::Done;
            (closed, Reverse((item.created, item.id.clone())))
        });
        Self {
            project: project.map(str::to_owned),
            items: found.into_iter().map(|(_, row)| row).collect(),
            unreadable,
        }
    }

    pub fn text(&self) -> String {
        let place = self.project.as_deref().unwrap_or("any project");
        let mut out = match (self.items.len(), &self.project) {
            (0, _) => format!("Nothing found in {place}\n"),
            (n, Some(slug)) => format!("{n} found in {slug}\n\n"),
            (n, None) => format!("{n} found\n\n"),
        };
        for row in &self.items {
            let status = match row.status {
                Status::Open => "open",
                Status::Done => "done",
            };
            out += &line(status, &row.reference, &marked(row.kind, &row.title));
            if let Some(excerpt) = &row.excerpt {
                out += &detail(&printable(excerpt));
            }
        }
        out + &unreadable_text(&self.unreadable)
    }
}
