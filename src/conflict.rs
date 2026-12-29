//! Showing the versions of one item, so a person can choose between them.

use serde_json::{Value, json};

use crate::record::Item;
use crate::reference;
use crate::store::Version;
use crate::text::{block, printable};

/// The versions of one item. The first is the one all commands use.
pub struct Conflict<'a> {
    pub project: &'a str,
    pub id: &'a str,
    pub versions: &'a [Version],
}

/// What a person can compare, in display order.
fn fields(item: &Item) -> [(&'static str, Option<String>); 11] {
    let content = &item.content;
    let json_name = |value: Value| value.as_str().map(str::to_owned);
    [
        ("title", Some(content.title.clone())),
        ("kind", json_name(json!(content.kind))),
        ("status", json_name(json!(item.status))),
        ("next", content.next.clone()),
        ("waiting_on", content.waiting_on.clone()),
        ("review_on", content.review_on.map(|date| date.to_string())),
        ("source_url", content.source_url.clone()),
        ("key", content.key.clone()),
        ("completed", item.completed.map(|time| time.to_string())),
        ("outcome", item.outcome.clone()),
        ("body", Some(content.plain_body()).filter(|b| !b.is_empty())),
    ]
}

impl Conflict<'_> {
    fn reference(&self) -> String {
        reference::short(self.project, self.id)
    }

    /// The fields that are not the same in every readable version.
    fn differs(&self) -> Vec<&'static str> {
        let all: Vec<_> = self
            .versions
            .iter()
            .filter_map(|version| version.item.as_ref().ok().map(fields))
            .collect();
        let Some(first) = all.first() else {
            return Vec::new();
        };
        (0..first.len())
            .filter(|&n| all.iter().any(|other| other[n].1 != first[n].1))
            .map(|n| first[n].0)
            .collect()
    }

    /// Each version in full. A version that cannot be read has only a problem.
    pub fn json(&self, show: impl Fn(&Item) -> Value) -> Value {
        let version = |(n, version): (usize, &Version)| {
            let mut out = match &version.item {
                Ok(item) => show(item),
                Err(_) => json!({}),
            };
            out["version"] = json!(n + 1);
            out["file"] = json!(version.file);
            out["problem"] = json!(version.item.as_ref().err());
            out
        };
        json!({
            "id": self.id,
            "ref": self.reference(),
            "project": self.project,
            "differs": self.differs(),
            "versions": self.versions.iter().enumerate().map(version).collect::<Vec<_>>(),
        })
    }

    /// Only what differs, for a person at a terminal.
    pub fn text(&self) -> String {
        let name = self.reference();
        let count = self.versions.len();
        if count == 1 {
            return format!("{name} has one version, so there is nothing to resolve\n");
        }
        let differs = self.differs();
        let mut out = format!("{name} has {count} versions\n");
        for (n, version) in self.versions.iter().enumerate() {
            let origin = match n {
                0 => "in use now".to_owned(),
                _ => printable(added_text(&version.file, self.id)),
            };
            out += &format!("\nVersion {} ({origin})\n", n + 1);
            let item = match &version.item {
                Ok(item) => item,
                Err(problem) => {
                    out += &format!("  cannot be read: {}\n", printable(problem));
                    continue;
                }
            };
            if differs.is_empty() {
                out += &format!("  {}\n", printable(&item.content.title));
            }
            for (field, value) in fields(item) {
                if !differs.contains(&field) {
                    continue;
                }
                match value {
                    None => out += &format!("  {field:<10}  none\n"),
                    Some(text) if field == "body" => {
                        out += &format!("  {field}\n{}", block(4, &text));
                    }
                    Some(text) => out += &format!("  {field:<10}  {}\n", printable(&text)),
                }
            }
        }
        if differs.is_empty() {
            out += "\nRavel sees no difference between the versions it can read.\n";
        }
        out + &format!("\nTo keep one, run for example: ravel resolve {name} --keep 2\n")
    }

    /// What was kept, and the full text of what was removed.
    pub fn kept_json(&self, chosen: usize, item: &Item) -> Value {
        let dropped: Vec<_> = self
            .dropped(chosen)
            .map(|(_, version)| {
                json!({"file": version.file, "text": String::from_utf8_lossy(&version.bytes)})
            })
            .collect();
        json!({
            "id": self.id,
            "ref": self.reference(),
            "status": item.status,
            "review_on": item.content.review_on,
            "kept": chosen + 1,
            "dropped": dropped,
        })
    }

    pub fn kept_text(&self, chosen: usize) -> String {
        let mut out = format!("Kept version {} of {}\n", chosen + 1, self.reference());
        for (n, version) in self.dropped(chosen) {
            out += &format!("\nRemoved version {}, which said:\n", n + 1);
            out += &block(4, &String::from_utf8_lossy(&version.bytes));
        }
        out
    }

    fn dropped(&self, chosen: usize) -> impl Iterator<Item = (usize, &Version)> {
        self.versions
            .iter()
            .enumerate()
            .filter(move |(n, _)| *n != chosen)
    }
}

/// The part of the file name that the sync service added, without brackets.
fn added_text<'a>(file: &'a str, id: &str) -> &'a str {
    let added = file.strip_prefix(id).unwrap_or(file).trim();
    let added = added.strip_suffix(".md").unwrap_or(added);
    added
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .unwrap_or(added)
}
