//! Item files: parsing, validation and rendering.
//!
//! Nothing here touches the filesystem. Problems are described as plain
//! strings so the caller can attach a path or an exit code.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A task. Files say follow_up, which versions before 0.11 understand.
    #[serde(rename = "task", alias = "follow_up")]
    FollowUp,
    Inbox,
    Reference,
    Decision,
    /// Something that nobody has decided to do. Shown only on request.
    Idea,
}

impl Kind {
    /// What people and agents call it.
    pub fn word(self) -> &'static str {
        match self {
            Self::FollowUp => "task",
            other => other.as_str(),
        }
    }

    /// What it is called in a file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FollowUp => "follow_up",
            Self::Inbox => "inbox",
            Self::Reference => "reference",
            Self::Decision => "decision",
            Self::Idea => "idea",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Done,
}

/// What a caller asks to remember, already validated and normalized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// The very next step, for when the title does not already say it.
    pub next: Option<String>,
    /// What has to happen first. A ref names another item.
    pub waiting_on: Option<String>,
    pub review_on: Option<Date>,
    pub key: Option<String>,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub status: Status,
    pub created: Timestamp,
    /// When it was closed. Absent on items closed before this was recorded.
    pub completed: Option<Timestamp>,
    /// How it ended, in the words of whoever closed it.
    pub outcome: Option<String>,
    /// The agent and the conversation it was saved from. Not part of the
    /// request, so a retry from another conversation is still a retry.
    pub session: Option<String>,
    pub content: Capture,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureInput {
    kind: Option<Kind>,
    title: String,
    body: Option<String>,
    next: Option<String>,
    waiting_on: Option<String>,
    review_on: Option<String>,
    key: Option<String>,
    source_url: Option<String>,
}

impl Capture {
    /// Parse the JSON object an agent sends on stdin.
    pub fn from_json(input: &[u8]) -> Result<Self, String> {
        // serde would also accept a positional array for a struct.
        if input.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err("expected one JSON object on stdin".into());
        }
        let input: CaptureInput =
            serde_json::from_slice(input).map_err(|e| format!("invalid capture: {e}"))?;

        let kind = input.kind.unwrap_or(Kind::Inbox);
        let title = check_line("title", &input.title)?;
        let body = normalize_body(&input.body.unwrap_or_default())?;
        let line =
            |name: &str, text: Option<String>| text.map(|text| check_line(name, &text)).transpose();
        let next = line("next", input.next)?;
        let waiting_on = line("waiting_on", input.waiting_on)?;
        let review_on = input.review_on.as_deref().map(parse_date).transpose()?;
        check_selection(kind, review_on, waiting_on.as_deref())?;
        if let Some(key) = &input.key
            && (key.trim().is_empty() || !is_single_line(key))
        {
            return Err("key must be a nonblank single line".into());
        }
        if let Some(url) = &input.source_url {
            check_url(url)?;
        }
        Ok(Self {
            kind,
            title,
            body,
            next,
            waiting_on,
            review_on,
            key: input.key,
            source_url: input.source_url,
        })
    }

    /// Whether a retry asks for the same thing, ignoring line-ending style.
    pub fn same_as(&self, saved: &Self) -> bool {
        let plain = |capture: &Self| Self {
            body: capture.plain_body(),
            ..capture.clone()
        };
        plain(self) == plain(saved)
    }

    /// The body with LF line endings, whatever the file uses.
    pub fn plain_body(&self) -> String {
        trim_blank_lines(&self.body.replace("\r\n", "\n")).to_owned()
    }
}

#[derive(Deserialize)]
struct FrontMatter {
    version: u32,
    id: String,
    kind: Kind,
    status: Status,
    created: String,
    completed: Option<String>,
    outcome: Option<String>,
    session: Option<String>,
    next: Option<String>,
    waiting_on: Option<String>,
    review_on: Option<String>,
    key: Option<String>,
    source_url: Option<String>,
}

/// A file split into its YAML text, the YAML's byte offset and the Markdown.
pub struct Parts<'a> {
    pub yaml: &'a str,
    pub yaml_start: usize,
    pub markdown: &'a str,
}

pub fn split(text: &str) -> Result<Parts<'_>, String> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if strip_newline(first) != "---" {
        return Err("missing front matter: the first line must be ---".into());
    }
    let yaml_start = first.len();
    let mut end = yaml_start;
    for line in lines {
        if strip_newline(line) == "---" {
            return Ok(Parts {
                yaml: &text[yaml_start..end],
                yaml_start,
                markdown: &text[end + line.len()..],
            });
        }
        end += line.len();
    }
    Err("unterminated front matter: no closing ---".into())
}

fn parse_front_matter(yaml: &str) -> Result<FrontMatter, String> {
    serde_saphyr::from_str(yaml).map_err(|e| {
        let message = e.to_string();
        let first = message.lines().next().unwrap_or_default();
        format!(
            "invalid front matter: {}",
            first.trim_start_matches("error: ")
        )
    })
}

impl Item {
    /// Parse and validate a file whose name says it holds `id`.
    pub fn parse(bytes: &[u8], id: &str) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
        let parts = split(text)?;
        let front = parse_front_matter(parts.yaml)?;
        if front.version != 1 {
            return Err(format!("unsupported version {}", front.version));
        }
        if front.id != id {
            return Err(format!("id {:?} does not match the file name", front.id));
        }
        let (title, body_start) = split_title(parts.markdown)?;
        let (title, body) = (&parts.markdown[title], &parts.markdown[body_start..]);
        // Someone may clear a field by hand and leave empty quotes.
        let given = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
        Ok(Self {
            id: front.id,
            status: front.status,
            created: parse_time("created", &front.created)?,
            completed: front
                .completed
                .map(|time| parse_time("completed", &time))
                .transpose()?,
            outcome: front.outcome,
            session: given(front.session),
            content: Capture {
                kind: front.kind,
                title: title.to_owned(),
                body: trim_blank_lines(body).to_owned(),
                next: given(front.next),
                waiting_on: given(front.waiting_on),
                review_on: front.review_on.as_deref().map(parse_date).transpose()?,
                key: front.key,
                source_url: front.source_url,
            },
        })
    }

    pub fn render(&self) -> String {
        let [
            kind,
            status,
            next,
            waiting_on,
            review_on,
            source_url,
            session,
            completed,
            outcome,
        ] = front_fields(self);
        let fields = [
            ("version", Some("1".to_owned())),
            ("id", Some(quote(&self.id))),
            kind,
            status,
            ("created", Some(quote(&self.created.to_string()))),
            next,
            waiting_on,
            review_on,
            ("key", self.content.key.as_deref().map(quote)),
            source_url,
            session,
            completed,
            outcome,
        ];
        let mut out = "---\n".to_owned();
        for (name, value) in fields {
            if let Some(value) = value {
                out.push_str(&format!("{name}: {value}\n"));
            }
        }
        out.push_str(&format!("---\n# {}\n", self.content.title));
        if !self.content.body.is_empty() {
            out.push_str(&format!("\n{}\n", self.content.body));
        }
        out
    }

    /// Open, and more than an idea.
    pub fn is_open_work(&self) -> bool {
        self.status == Status::Open && self.content.kind != Kind::Idea
    }

    /// Equal apart from the line endings of the body.
    pub fn same_as(&self, other: &Self) -> bool {
        let without_content = |item: &Self| Self {
            content: other.content.clone(),
            ..item.clone()
        };
        without_content(self) == *other && self.content.same_as(&other.content)
    }
}

/// The front matter fields that can change, as they are written in a file.
pub fn front_fields(item: &Item) -> [(&'static str, Option<String>); 9] {
    let content = &item.content;
    let status = match item.status {
        Status::Open => "open",
        Status::Done => "done",
    };
    let quoted = |value: &Option<String>| value.as_deref().map(quote);
    [
        ("kind", Some(content.kind.as_str().to_owned())),
        ("status", Some(status.to_owned())),
        ("next", quoted(&content.next)),
        ("waiting_on", quoted(&content.waiting_on)),
        (
            "review_on",
            content.review_on.map(|d| quote(&d.to_string())),
        ),
        ("source_url", quoted(&content.source_url)),
        ("session", quoted(&item.session)),
        ("completed", item.completed.map(|t| quote(&t.to_string()))),
        ("outcome", quoted(&item.outcome)),
    ]
}

/// A canonical lowercase UUIDv7, the only accepted item ID.
pub fn check_id(id: &str) -> Result<(), String> {
    match Uuid::try_parse(id) {
        Ok(uuid) if uuid.get_version_num() == 7 && uuid.to_string() == id => Ok(()),
        _ => Err(format!("{id:?} is not a full lowercase UUIDv7 item ID")),
    }
}

/// Where the title text is, and where the body after its line starts.
pub fn split_title(markdown: &str) -> Result<(Range<usize>, usize), String> {
    let mut end = 0;
    for line in markdown.split_inclusive('\n') {
        let start = end;
        end += line.len();
        if line.trim().is_empty() {
            continue;
        }
        let title = match strip_newline(line).strip_prefix('#') {
            Some(rest) if rest.is_empty() || rest.starts_with([' ', '\t']) => rest,
            _ => return Err("the first nonblank line must be a # title".into()),
        };
        if title.trim().is_empty() {
            return Err("title is empty".into());
        }
        let start = start + 1 + (title.len() - title.trim_start().len());
        return Ok((start..start + title.trim().len(), end));
    }
    Err("missing # title".into())
}

/// One line that must say something, without the space around it.
pub fn check_line(name: &str, text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("{name} is empty"));
    }
    if !is_single_line(text) {
        return Err(format!(
            "{name} must be a single line without control characters"
        ));
    }
    Ok(text.to_owned())
}

/// Only a task is brought up by a date or by the end of a wait.
pub fn check_selection(
    kind: Kind,
    review_on: Option<Date>,
    waiting_on: Option<&str>,
) -> Result<(), String> {
    let name = kind.word();
    match kind {
        Kind::FollowUp => Ok(()),
        _ if review_on.is_some() => Err(format!(
            "review_on needs kind task, because kind {name} is never selected by date: \
             clear it with null"
        )),
        _ if waiting_on.is_some() => Err(format!(
            "waiting_on needs kind task, because kind {name} never waits for anything: \
             clear it with null"
        )),
        _ => Ok(()),
    }
}

/// Text that must say something, normalized like a body.
pub fn check_text(name: &str, text: &str) -> Result<String, String> {
    let text = normalize_body(text)?;
    match text.is_empty() {
        true => Err(format!("{name} is empty")),
        false => Ok(text),
    }
}

pub fn parse_date(value: &str) -> Result<Date, String> {
    let shaped = value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    let date = if shaped { value.parse().ok() } else { None };
    date.ok_or_else(|| format!("review_on {value:?} is not a valid YYYY-MM-DD date"))
}

fn parse_time(name: &str, value: &str) -> Result<Timestamp, String> {
    let shaped = value.ends_with('Z') && value.as_bytes().get(10) == Some(&b'T');
    let time = if shaped { value.parse().ok() } else { None };
    time.ok_or_else(|| format!("{name} {value:?} is not a UTC RFC 3339 time"))
}

pub fn check_url(url: &str) -> Result<(), String> {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        let head = url.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &url[scheme.len()..])
    });
    match rest {
        Some(rest)
            if !rest.is_empty() && !url.contains(|c: char| c.is_whitespace() || c.is_control()) =>
        {
            Ok(())
        }
        _ => Err(format!("source_url {url:?} is not an http or https URL")),
    }
}

fn is_single_line(text: &str) -> bool {
    !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

/// LF line endings and no blank lines around the text.
pub fn normalize_body(body: &str) -> Result<String, String> {
    if body.contains('\0') {
        return Err("text contains a NUL character".into());
    }
    Ok(trim_blank_lines(&body.replace("\r\n", "\n")).to_owned())
}

/// Drop blank lines around the text but keep the first line's indentation.
fn trim_blank_lines(text: &str) -> &str {
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if !line.trim().is_empty() {
            break;
        }
        start += line.len();
    }
    text[start..].trim_end()
}

fn strip_newline(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// YAML double-quoted scalars accept every escape JSON produces.
fn quote(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}
