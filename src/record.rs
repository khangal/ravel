//! Item files: parsing, validation, rendering and the status edit.
//!
//! Nothing here touches the filesystem. Problems are described as plain
//! strings so the caller can attach a path or an exit code.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_saphyr::Spanned;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    FollowUp,
    Inbox,
    Reference,
    Decision,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FollowUp => "follow_up",
            Self::Inbox => "inbox",
            Self::Reference => "reference",
            Self::Decision => "decision",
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
    pub review_on: Option<Date>,
    pub key: Option<String>,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub status: Status,
    pub created: Timestamp,
    pub content: Capture,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureInput {
    kind: Option<Kind>,
    title: String,
    body: Option<String>,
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
        let title = input.title.trim();
        if title.is_empty() {
            return Err("title is empty".into());
        }
        if !is_single_line(title) {
            return Err("title must be a single line without control characters".into());
        }
        let body = input.body.unwrap_or_default();
        if body.contains('\0') {
            return Err("body contains a NUL character".into());
        }
        let review_on = input.review_on.as_deref().map(parse_date).transpose()?;
        if review_on.is_some() && kind != Kind::FollowUp {
            return Err(format!(
                "review_on needs kind follow_up, because a {} is never selected by date",
                kind.as_str()
            ));
        }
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
            title: title.to_owned(),
            body: normalize_body(&body),
            review_on,
            key: input.key,
            source_url: input.source_url,
        })
    }

    /// Whether a retry asks for the same thing, ignoring line-ending style.
    pub fn same_as(&self, saved: &Self) -> bool {
        let saved = Self {
            body: normalize_body(&saved.body),
            ..saved.clone()
        };
        *self == saved
    }
}

#[derive(Deserialize)]
struct FrontMatter {
    version: u32,
    id: String,
    kind: Kind,
    status: Spanned<Status>,
    created: String,
    review_on: Option<String>,
    key: Option<String>,
    source_url: Option<String>,
}

/// A file split into its YAML text, the YAML's byte offset and the Markdown.
struct Parts<'a> {
    yaml: &'a str,
    yaml_start: usize,
    markdown: &'a str,
}

fn split(text: &str) -> Result<Parts<'_>, String> {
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
        let (title, body) = split_title(parts.markdown)?;
        Ok(Self {
            id: front.id,
            status: front.status.value,
            created: parse_created(&front.created)?,
            content: Capture {
                kind: front.kind,
                title: title.to_owned(),
                body: trim_blank_lines(body).to_owned(),
                review_on: front.review_on.as_deref().map(parse_date).transpose()?,
                key: front.key,
                source_url: front.source_url,
            },
        })
    }

    pub fn render(&self) -> String {
        let content = &self.content;
        let status = match self.status {
            Status::Open => "open",
            Status::Done => "done",
        };
        let mut out = format!(
            "---\nversion: 1\nid: {}\nkind: {}\nstatus: {status}\ncreated: {}\n",
            quote(&self.id),
            content.kind.as_str(),
            quote(&self.created.to_string()),
        );
        let review_on = content.review_on.map(|date| date.to_string());
        for (name, value) in [
            ("review_on", &review_on),
            ("key", &content.key),
            ("source_url", &content.source_url),
        ] {
            if let Some(value) = value {
                out.push_str(&format!("{name}: {}\n", quote(value)));
            }
        }
        out.push_str(&format!("---\n# {}\n", content.title));
        if !content.body.is_empty() {
            out.push_str(&format!("\n{}\n", content.body));
        }
        out
    }
}

/// Return the file with its status set to done and every other byte unchanged.
pub fn mark_done(bytes: &[u8], id: &str) -> Result<Vec<u8>, String> {
    let before = Item::parse(bytes, id)?;
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    let parts = split(text)?;
    let ambiguous =
        || "cannot edit status safely: write it as a plain `status: open` line".to_owned();

    let front = parse_front_matter(parts.yaml)?;
    let offset = front
        .status
        .referenced
        .span()
        .byte_offset()
        .ok_or_else(ambiguous)?;
    let offset = usize::try_from(offset).map_err(|_| ambiguous())?;
    let line_start = parts
        .yaml
        .get(..offset)
        .ok_or_else(ambiguous)?
        .rfind('\n')
        .map_or(0, |i| i + 1);
    let line = strip_newline(
        parts.yaml[line_start..]
            .split_inclusive('\n')
            .next()
            .unwrap_or_default(),
    );

    let value = line
        .strip_prefix("status:")
        .ok_or_else(ambiguous)?
        .trim_start();
    let word = value.split([' ', '\t']).next().unwrap_or_default();
    let rest = value[word.len()..].trim_start();
    let plain = matches!(word, "open" | "\"open\"" | "'open'");
    if !plain || !(rest.is_empty() || rest.starts_with('#')) {
        return Err(ambiguous());
    }

    let at =
        parts.yaml_start + line_start + (line.len() - value.len()) + word.find("open").unwrap_or(0);
    let edited = [&text[..at], "done", &text[at + "open".len()..]].concat();

    // Prove the edit changed the status and nothing else we understand.
    let expected = Item {
        status: Status::Done,
        ..before
    };
    if Item::parse(edited.as_bytes(), id)? != expected {
        return Err(ambiguous());
    }
    Ok(edited.into_bytes())
}

/// A canonical lowercase UUIDv7, the only accepted item ID.
pub fn check_id(id: &str) -> Result<(), String> {
    match Uuid::try_parse(id) {
        Ok(uuid) if uuid.get_version_num() == 7 && uuid.to_string() == id => Ok(()),
        _ => Err(format!("{id:?} is not a full lowercase UUIDv7 item ID")),
    }
}

fn split_title(markdown: &str) -> Result<(&str, &str), String> {
    let mut start = 0;
    for line in markdown.split_inclusive('\n') {
        start += line.len();
        if line.trim().is_empty() {
            continue;
        }
        let title = match strip_newline(line).strip_prefix('#') {
            Some(rest) if rest.is_empty() || rest.starts_with([' ', '\t']) => rest.trim(),
            _ => return Err("the first nonblank line must be a # title".into()),
        };
        if title.is_empty() {
            return Err("title is empty".into());
        }
        return Ok((title, &markdown[start..]));
    }
    Err("missing # title".into())
}

fn parse_date(value: &str) -> Result<Date, String> {
    let shaped = value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    let date = if shaped { value.parse().ok() } else { None };
    date.ok_or_else(|| format!("review_on {value:?} is not a valid YYYY-MM-DD date"))
}

fn parse_created(value: &str) -> Result<Timestamp, String> {
    let shaped = value.ends_with('Z') && value.as_bytes().get(10) == Some(&b'T');
    let created = if shaped { value.parse().ok() } else { None };
    created.ok_or_else(|| format!("created {value:?} is not a UTC RFC 3339 time"))
}

fn check_url(url: &str) -> Result<(), String> {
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

fn normalize_body(body: &str) -> String {
    trim_blank_lines(&body.replace("\r\n", "\n")).to_owned()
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
