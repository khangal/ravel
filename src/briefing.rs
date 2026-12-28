//! Choosing what to bring up today. Pure: the caller supplies the date.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::record::{Item, Kind, Status};
use crate::reference;

const MAX_ITEMS: usize = 5;
const MAX_TITLE: usize = 160;
const INBOX_AGE_DAYS: i64 = 3;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Briefing {
    pub project: Option<String>,
    pub as_of: Date,
    pub items: Vec<Entry>,
    pub omitted: usize,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Set only in views that span projects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub id: String,
    /// The short name to use in conversation.
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: Kind,
    pub title: String,
    pub review_on: Option<Date>,
}

impl Briefing {
    /// The answer outside any project.
    pub fn empty(as_of: Date) -> Self {
        Self {
            project: None,
            as_of,
            items: Vec::new(),
            omitted: 0,
        }
    }

    /// The briefing for one project.
    pub fn select(project: &str, items: &[Item], today: Date, tz: &TimeZone) -> Self {
        let due = due(items.iter().map(|item| (project, item)), today, tz);
        let (items, omitted) = page(&due, Entry::new);
        Self {
            project: Some(project.to_owned()),
            as_of: today,
            items,
            omitted,
        }
    }
}

/// An item and the slug of its project.
type Placed<'a> = (&'a str, &'a Item);

/// Everything due on `today`, in the order to bring it up. `tz` turns creation
/// times into local days.
pub fn due<'a>(
    items: impl IntoIterator<Item = Placed<'a>>,
    today: Date,
    tz: &TimeZone,
) -> Vec<Placed<'a>> {
    let (mut dated, mut undated, mut inbox) = (Vec::new(), Vec::new(), Vec::new());
    for (project, item) in items {
        if item.status != Status::Open {
            continue;
        }
        match (item.content.kind, item.content.review_on) {
            (Kind::FollowUp, Some(date)) if date <= today => dated.push((project, item)),
            (Kind::FollowUp, None) => undated.push((project, item)),
            (Kind::Inbox, _) => {
                let created = item.created.to_zoned_datetime(tz.clone()).date();
                if today.duration_since(created).as_hours() >= INBOX_AGE_DAYS * 24 {
                    inbox.push((project, item));
                }
            }
            _ => {}
        }
    }
    dated.sort_by_key(|(_, item)| (item.content.review_on, &item.id));
    undated.sort_by_key(|(_, item)| (item.created, &item.id));
    inbox.sort_by_key(|(_, item)| (item.created, &item.id));
    dated.into_iter().chain(undated).chain(inbox).collect()
}

/// The first few entries and how many were left out.
pub fn page(due: &[Placed<'_>], entry: impl Fn(&str, &Item) -> Entry) -> (Vec<Entry>, usize) {
    let shown = due
        .iter()
        .take(MAX_ITEMS)
        .map(|(project, item)| entry(project, item))
        .collect();
    (shown, due.len().saturating_sub(MAX_ITEMS))
}

impl Entry {
    pub fn new(project: &str, item: &Item) -> Self {
        Self {
            project: None,
            id: item.id.clone(),
            reference: reference::short(project, &item.id),
            kind: item.content.kind,
            title: shorten(&item.content.title),
            review_on: item.content.review_on,
        }
    }

    pub fn in_project(project: &str, item: &Item) -> Self {
        Self {
            project: Some(project.to_owned()),
            ..Self::new(project, item)
        }
    }
}

/// Keep listings small. Show returns the full text.
pub fn shorten(title: &str) -> String {
    if title.chars().count() <= MAX_TITLE {
        return title.to_owned();
    }
    title.chars().take(MAX_TITLE - 1).chain(['…']).collect()
}
