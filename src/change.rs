//! Which changes to a saved item are allowed. Pure: the store applies them.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Deserializer};

use crate::record::{
    Item, Kind, Status, check_line, check_selection, check_text, check_url, normalize_body,
    parse_date,
};
use crate::session::Session;

/// Fields to change. The outer None means "leave it", the inner None "clear it".
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditInput {
    #[serde(default, deserialize_with = "given")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    kind: Option<Option<Kind>>,
    #[serde(default, deserialize_with = "given")]
    body: Option<Option<String>>,
    append: Option<String>,
    #[serde(default, deserialize_with = "given")]
    next: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    waiting_on: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    review_on: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    source_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    session: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    outcome: Option<Option<String>>,
}

fn given<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::deserialize(deserializer).map(Some)
}

/// A validated edit, not yet compared with the item it is for.
pub struct Edit {
    title: Option<String>,
    kind: Option<Kind>,
    body: Option<String>,
    append: Option<String>,
    next: Option<Option<String>>,
    /// The store has to check the item this may name.
    pub waiting_on: Option<Option<String>>,
    review_on: Option<Option<Date>>,
    source_url: Option<Option<String>>,
    session: Option<Option<String>>,
    outcome: Option<Option<String>>,
}

impl Edit {
    /// Parse the JSON object an agent sends on stdin.
    pub fn from_json(input: &[u8]) -> Result<Self, String> {
        // serde would also accept a positional array for a struct.
        if input.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err("expected one JSON object on stdin".into());
        }
        let input: EditInput =
            serde_json::from_slice(input).map_err(|e| format!("invalid edit: {e}"))?;
        let needed = |name: &str| format!("{name} cannot be cleared, every item needs one");
        let line = |name: &str, value: Option<Option<String>>| match value {
            Some(Some(text)) => check_line(name, &text).map(|text| Some(Some(text))),
            cleared_or_absent => Ok(cleared_or_absent),
        };
        let edit = Self {
            title: match input.title {
                Some(title) => Some(check_line("title", &title.ok_or_else(|| needed("title"))?)?),
                None => None,
            },
            kind: match input.kind {
                Some(kind) => Some(kind.ok_or_else(|| needed("kind"))?),
                None => None,
            },
            body: match input.body {
                Some(Some(body)) => Some(normalize_body(&body)?),
                Some(None) => Some(String::new()),
                None => None,
            },
            append: input
                .append
                .map(|text| check_text("append", &text))
                .transpose()?,
            next: line("next", input.next)?,
            waiting_on: line("waiting_on", input.waiting_on)?,
            review_on: match input.review_on {
                Some(Some(date)) => Some(Some(parse_date(&date)?)),
                Some(None) => Some(None),
                None => None,
            },
            source_url: input.source_url,
            session: match input.session {
                Some(Some(text)) => Some(Some(
                    Session::parse(&text)
                        .ok_or(
                            "session must be claude or codex and the ID of a conversation, \
                             such as claude 3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460",
                        )?
                        .to_string(),
                )),
                cleared_or_absent => cleared_or_absent,
            },
            outcome: match input.outcome {
                Some(Some(text)) => Some(Some(check_text("outcome", &text)?)),
                Some(None) => Some(None),
                None => None,
            },
        };
        if let Some(Some(url)) = &edit.source_url {
            check_url(url)?;
        }
        if edit.body.is_some() && edit.append.is_some() {
            return Err("give body to replace the text or append to add to it, not both".into());
        }
        if edit.is_empty() {
            return Err(
                "nothing to change: give title, kind, body, append, next, waiting_on, \
                 review_on, source_url, session or outcome"
                    .into(),
            );
        }
        Ok(edit)
    }

    fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.kind.is_none()
            && self.body.is_none()
            && self.append.is_none()
            && self.next.is_none()
            && self.waiting_on.is_none()
            && self.review_on.is_none()
            && self.source_url.is_none()
            && self.session.is_none()
            && self.outcome.is_none()
    }

    /// The item as it should be afterwards.
    pub fn apply(&self, item: &Item) -> Result<Item, String> {
        let done = item.status == Status::Done;
        if done
            && (matches!(self.review_on, Some(Some(_))) || matches!(self.waiting_on, Some(Some(_))))
        {
            return Err("this item is done, so nothing would bring it up again: \
                        run ravel reopen first"
                .into());
        }
        if !done && self.outcome.is_some() {
            return Err(
                "this item is still open: give the outcome to ravel done or ravel drop".into(),
            );
        }
        let mut item = item.clone();
        let content = &mut item.content;
        if let Some(title) = &self.title {
            content.title.clone_from(title);
        }
        if let Some(kind) = self.kind {
            content.kind = kind;
        }
        if let Some(body) = &self.body {
            content.body.clone_from(body);
        }
        if let Some(text) = &self.append {
            content.body = appended(&normalize_body(&content.body)?, text);
        }
        if let Some(next) = &self.next {
            content.next.clone_from(next);
        }
        if let Some(waiting_on) = &self.waiting_on {
            content.waiting_on.clone_from(waiting_on);
        }
        if let Some(review_on) = self.review_on {
            content.review_on = review_on;
        }
        if let Some(url) = &self.source_url {
            content.source_url.clone_from(url);
        }
        // A hand-written item may already break this rule. Do not block other edits.
        if self.kind.is_some() || self.review_on.is_some() || self.waiting_on.is_some() {
            check_selection(
                content.kind,
                content.review_on,
                content.waiting_on.as_deref(),
            )?;
        }
        if let Some(session) = &self.session {
            item.session.clone_from(session);
        }
        if let Some(outcome) = &self.outcome {
            item.outcome.clone_from(outcome);
        }
        Ok(item)
    }
}

/// Add a paragraph, unless a retry already added it.
fn appended(body: &str, text: &str) -> String {
    let paragraph = format!("\n\n{text}");
    if body.is_empty() || body == text {
        text.to_owned()
    } else if body.ends_with(&paragraph) {
        body.to_owned()
    } else {
        format!("{body}{paragraph}")
    }
}

/// How an item ends: a task is done, and an idea is decided against.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    Done,
    Dropped,
}

impl Closing {
    /// The way to close an item of this kind.
    pub fn of(kind: Kind) -> Self {
        match kind {
            Kind::Idea => Self::Dropped,
            _ => Self::Done,
        }
    }

    /// What people call the outcome.
    pub fn outcome_name(self) -> &'static str {
        match self {
            Self::Done => "outcome",
            Self::Dropped => "reason",
        }
    }

    /// Refuse the wrong word, because it would leave the wrong record.
    pub fn check(self, item: &Item, reference: &str) -> Result<(), String> {
        let word = item.content.kind.word();
        match (self, Self::of(item.content.kind)) {
            (Self::Done, Self::Dropped) => Err(format!(
                "this is an idea: run ravel drop {reference} if you decided against it, \
                 or make it a task first if you did it"
            )),
            (Self::Dropped, Self::Done) => Err(format!(
                "only an idea can be dropped, and this has kind {word}: run ravel done {reference}"
            )),
            _ => Ok(()),
        }
    }
}

/// Close an item. Repeating it keeps the first closing time and outcome.
pub fn close(item: &Item, now: Timestamp, outcome: Option<&str>) -> Result<Item, String> {
    let mut item = item.clone();
    if item.status == Status::Open {
        item.status = Status::Done;
        item.completed = Some(now);
        if outcome.is_some() {
            item.outcome = None;
        }
    }
    match (outcome, &item.outcome) {
        (Some(new), None) => item.outcome = Some(new.to_owned()),
        (Some(new), Some(old)) if new != old => {
            return Err("this item is already closed with a different outcome: \
                        change it with ravel edit"
                .into());
        }
        _ => {}
    }
    Ok(item)
}

/// Bring a closed item back, without the record of its closing.
pub fn reopen(item: &Item) -> Item {
    match item.status {
        Status::Open => item.clone(),
        Status::Done => Item {
            status: Status::Open,
            completed: None,
            outcome: None,
            ..item.clone()
        },
    }
}

/// The names of the fields that differ, in the words of the edit command.
pub fn changed(before: &Item, after: &Item) -> Vec<&'static str> {
    let (old, new) = (&before.content, &after.content);
    [
        ("title", old.title != new.title),
        ("kind", old.kind != new.kind),
        ("body", old.plain_body() != new.plain_body()),
        ("next", old.next != new.next),
        ("waiting_on", old.waiting_on != new.waiting_on),
        ("review_on", old.review_on != new.review_on),
        ("source_url", old.source_url != new.source_url),
        ("session", before.session != after.session),
        ("outcome", before.outcome != after.outcome),
    ]
    .into_iter()
    .filter_map(|(name, differs)| differs.then_some(name))
    .collect()
}
