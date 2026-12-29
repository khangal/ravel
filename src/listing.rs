//! The tasks and the ideas of one project, open or closed.

use std::cmp::Reverse;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::briefing::{Entry, due, shorten};
use crate::change::Closing;
use crate::record::{Item, Kind, Status};
use crate::text::{detail, item_line, line, printable};
use crate::waiting::Waits;

/// Open items split by when they come up, each group in display order.
pub struct Listing<'a> {
    project: &'a str,
    as_of: Date,
    waits: &'a Waits,
    due: Vec<&'a Item>,
    upcoming: Vec<&'a Item>,
    waiting: Vec<&'a Item>,
    other: Vec<&'a Item>,
}

#[derive(Serialize)]
pub struct Output<'a> {
    project: &'a str,
    as_of: Date,
    items: Vec<Row>,
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    entry: Entry,
    due: bool,
}

impl<'a> Listing<'a> {
    pub fn new(
        project: &'a str,
        items: &'a [Item],
        waits: &'a Waits,
        today: Date,
        tz: &TimeZone,
    ) -> Self {
        let due: Vec<_> = due(items.iter().map(|item| (project, item)), waits, today, tz)
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        let (mut upcoming, mut other): (Vec<_>, Vec<_>) = items
            .iter()
            .filter(|item| item.is_open_work() && !due.iter().any(|d| d.id == item.id))
            .partition(|item| item.content.kind == Kind::FollowUp);
        let mut waiting: Vec<_> = upcoming.extract_if(.., |item| waits.holds(item)).collect();
        upcoming.sort_by_key(|item| (item.content.review_on, &item.id));
        waiting.sort_by_key(|item| (item.created, &item.id));
        other.sort_by_key(|item| (item.created, &item.id));
        Self {
            project,
            as_of: today,
            waits,
            due,
            upcoming,
            waiting,
            other,
        }
    }

    pub fn output(&self) -> Output<'a> {
        let rows = |items: &[&Item], due| -> Vec<Row> {
            items
                .iter()
                .map(|item| Row {
                    entry: Entry::new(self.project, item, self.waits),
                    due,
                })
                .collect()
        };
        let mut items = rows(&self.due, true);
        items.extend(rows(&self.upcoming, false));
        items.extend(rows(&self.waiting, false));
        items.extend(rows(&self.other, false));
        Output {
            project: self.project,
            as_of: self.as_of,
            items,
        }
    }

    /// Only what is due, and how much waits without a day to check again.
    pub fn due_text(&self) -> String {
        let place = format!("{} on {}", self.project, self.as_of);
        let mut out = match self.due.len() {
            0 => format!("Nothing due in {place}\n"),
            n => format!("{n} due in {place}\n\n"),
        };
        let line = |item: &&Item| item_line(self.project, item, self.waits);
        out.extend(self.due.iter().map(line));
        if !self.waiting.is_empty() {
            out += &format!("\nWaiting without a date: {}\n", self.waiting.len());
        }
        out
    }

    pub fn text(&self) -> String {
        let groups = [
            ("Due", &self.due),
            ("Upcoming", &self.upcoming),
            ("Waiting", &self.waiting),
            ("Other", &self.other),
        ];
        let open: usize = groups.iter().map(|(_, items)| items.len()).sum();
        if open == 0 {
            return format!("No open tasks in {}\n", self.project);
        }
        let mut out = format!(
            "{open} open in {}, {} due on {}\n",
            self.project,
            self.due.len(),
            self.as_of
        );
        for (heading, items) in groups {
            if !items.is_empty() {
                out.push_str(&format!("\n{heading}\n"));
            }
            out.extend(
                items
                    .iter()
                    .map(|item| item_line(self.project, item, self.waits)),
            );
        }
        out
    }
}

/// Open ideas, the newest first. No other view of open items has them.
#[derive(Serialize)]
pub struct Ideas<'a> {
    project: &'a str,
    as_of: Date,
    items: Vec<IdeaRow>,
}

#[derive(Serialize)]
struct IdeaRow {
    #[serde(flatten)]
    entry: Entry,
    /// The local day.
    created_on: Date,
}

impl<'a> Ideas<'a> {
    pub fn new(project: &'a str, items: &[Item], today: Date, tz: &TimeZone) -> Self {
        let mut ideas: Vec<_> = items
            .iter()
            .filter(|item| item.status == Status::Open && item.content.kind == Kind::Idea)
            .collect();
        ideas.sort_by_key(|item| Reverse((item.created, &item.id)));
        let row = |item: &Item| IdeaRow {
            entry: Entry::new(project, item, &Waits::default()),
            created_on: item.created.to_zoned_datetime(tz.clone()).date(),
        };
        Self {
            project,
            as_of: today,
            items: ideas.into_iter().map(row).collect(),
        }
    }

    pub fn text(&self) -> String {
        let mut out = match self.items.len() {
            0 => {
                return format!(
                    "No ideas in {}. To save one, run: ravel idea \"Add dark mode\"\n",
                    self.project
                );
            }
            1 => format!("1 idea in {}\n\n", self.project),
            n => format!("{n} ideas in {}\n\n", self.project),
        };
        for IdeaRow { entry, created_on } in &self.items {
            out += &line(&created_on.to_string(), &entry.reference, &entry.title);
        }
        out
    }
}

/// Finished tasks or dropped ideas, the most recently closed first.
#[derive(Serialize)]
pub struct Closed<'a> {
    project: &'a str,
    as_of: Date,
    items: Vec<ClosedRow>,
    #[serde(skip)]
    closing: Closing,
}

#[derive(Serialize)]
struct ClosedRow {
    #[serde(flatten)]
    entry: Entry,
    /// The local day, or None when an older version closed it.
    completed_on: Option<Date>,
    outcome: Option<String>,
}

impl<'a> Closed<'a> {
    pub fn new(
        project: &'a str,
        items: &[Item],
        closing: Closing,
        today: Date,
        tz: &TimeZone,
    ) -> Self {
        let mut closed: Vec<_> = items
            .iter()
            .filter(|item| item.status == Status::Done)
            .filter(|item| Closing::of(item.content.kind) == closing)
            .collect();
        closed.sort_by_key(|item| Reverse((item.completed, item.created, &item.id)));
        let row = |item: &Item| ClosedRow {
            entry: Entry::new(project, item, &Waits::default()),
            completed_on: item
                .completed
                .map(|time| time.to_zoned_datetime(tz.clone()).date()),
            outcome: item.outcome.as_deref().map(shorten),
        };
        Self {
            project,
            as_of: today,
            items: closed.into_iter().map(row).collect(),
            closing,
        }
    }

    pub fn text(&self) -> String {
        let (none, word) = match self.closing {
            Closing::Done => ("finished tasks", "done"),
            Closing::Dropped => ("dropped ideas", "dropped"),
        };
        if self.items.is_empty() {
            return format!("No {none} in {}\n", self.project);
        }
        let mut out = format!("{} {word} in {}\n\n", self.items.len(), self.project);
        for row in &self.items {
            let when = match row.completed_on {
                Some(date) => date.to_string(),
                None => "no date".to_owned(),
            };
            out += &line(&when, &row.entry.reference, &row.entry.title);
            if let Some(outcome) = &row.outcome {
                let first = outcome.lines().next().unwrap_or_default();
                let more = if first.len() < outcome.len() {
                    " …"
                } else {
                    ""
                };
                out += &detail(&format!("{}{more}", printable(first)));
            }
        }
        out
    }
}
