//! Choosing what to bring up today. Pure: the caller supplies the date.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::record::{Item, Kind, Status};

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
    pub id: String,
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

    /// Pick what is due on `today`. `tz` turns creation times into local days.
    pub fn select(project: &str, items: &[Item], today: Date, tz: &TimeZone) -> Self {
        let open = |kind| {
            items
                .iter()
                .filter(move |item| item.status == Status::Open && item.content.kind == kind)
        };

        let (mut dated, mut undated): (Vec<_>, Vec<_>) = open(Kind::FollowUp)
            .filter(|item| item.content.review_on.is_none_or(|date| date <= today))
            .partition(|item| item.content.review_on.is_some());
        dated.sort_by_key(|item| (item.content.review_on, &item.id));
        undated.sort_by_key(|item| (item.created, &item.id));

        let mut inbox: Vec<_> = open(Kind::Inbox)
            .filter(|item| {
                let created = item.created.to_zoned_datetime(tz.clone()).date();
                today.duration_since(created).as_hours() >= INBOX_AGE_DAYS * 24
            })
            .collect();
        inbox.sort_by_key(|item| (item.created, &item.id));

        let due: Vec<_> = dated.into_iter().chain(undated).chain(inbox).collect();
        Self {
            project: Some(project.to_owned()),
            as_of: today,
            items: due
                .iter()
                .take(MAX_ITEMS)
                .map(|item| Entry::new(item))
                .collect(),
            omitted: due.len().saturating_sub(MAX_ITEMS),
        }
    }
}

impl Entry {
    fn new(item: &Item) -> Self {
        Self {
            id: item.id.clone(),
            kind: item.content.kind,
            title: shorten(&item.content.title),
            review_on: item.content.review_on,
        }
    }
}

fn shorten(title: &str) -> String {
    if title.chars().count() <= MAX_TITLE {
        return title.to_owned();
    }
    title.chars().take(MAX_TITLE - 1).chain(['…']).collect()
}
