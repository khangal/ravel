//! Changing an item's file while leaving every byte that did not change alone.
//!
//! People edit these files too. Comments, unknown fields, spacing and line
//! endings are theirs, so a change touches only the lines it is about.

use std::ops::Range;

use crate::record::{Item, front_fields, split, split_title};

/// Return the file with its content changed to `target`, or explain which
/// field is written in a way that cannot be changed safely.
pub fn rewrite(bytes: &[u8], target: &Item) -> Result<Vec<u8>, String> {
    let before = Item::parse(bytes, &target.id)?;
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    let parts = split(text)?;

    let mut yaml = parts.yaml.to_owned();
    let mut changed = Vec::new();
    // New fields go right after `created`, so the last one written comes first.
    let fields = front_fields(&before).into_iter().zip(front_fields(target));
    for ((name, old), (_, new)) in fields.rev() {
        if old != new {
            set_field(&mut yaml, name, new.as_deref()).ok_or_else(|| unsafe_to_edit(name))?;
            changed.push(name);
        }
    }
    let markdown = rewrite_markdown(parts.markdown, &before, target)?;

    let yaml_end = parts.yaml_start + parts.yaml.len();
    let markdown_start = text.len() - parts.markdown.len();
    let edited = [
        &text[..parts.yaml_start],
        &yaml,
        &text[yaml_end..markdown_start],
        &markdown,
    ]
    .concat();

    // Prove that the file now says exactly what was asked for.
    match Item::parse(edited.as_bytes(), &target.id) {
        Ok(after) if after.same_as(target) => Ok(edited.into_bytes()),
        _ => Err(unsafe_to_edit(if changed.is_empty() {
            "the text"
        } else {
            changed[0]
        })),
    }
}

fn unsafe_to_edit(name: &str) -> String {
    format!("cannot change {name} safely, nothing was saved: write it on one plain line")
}

/// Set, add or remove one top-level field.
fn set_field(yaml: &mut String, name: &str, value: Option<&str>) -> Option<()> {
    let mut lines = field_lines(yaml, name);
    let line = lines.next();
    if lines.next().is_some() {
        return None;
    }
    drop(lines);
    match (line, value) {
        (None, None) => {}
        (None, Some(value)) => {
            let anchor = ["created", "status"].iter().find_map(|anchor| {
                let line = field_lines(yaml, anchor).next()?;
                value_in(yaml, &line, anchor)?;
                Some(line)
            })?;
            let newline = newline_of(&yaml[anchor.clone()]);
            yaml.insert_str(anchor.end, &format!("{name}: {value}{newline}"));
        }
        (Some(line), value) => {
            let old = value_in(yaml, &line, name)?;
            let has_comment = !yaml[old.end..line.end].trim().is_empty();
            match value {
                Some(value) => {
                    let value = quoted_like(&yaml[old.clone()], value);
                    yaml.replace_range(old, &value);
                }
                None if has_comment => yaml.replace_range(old, "null"),
                None => yaml.replace_range(line, ""),
            }
        }
    }
    Some(())
}

/// Keep the quotes someone put around a plain word such as `open`.
fn quoted_like(old: &str, new: &str) -> String {
    match old.chars().next() {
        Some(mark @ ('"' | '\'')) if !new.starts_with('"') => format!("{mark}{new}{mark}"),
        _ => new.to_owned(),
    }
}

/// Lines that start with `name:` in the first column, newline included.
fn field_lines<'a>(yaml: &'a str, name: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut end = 0;
    yaml.split_inclusive('\n').filter_map(move |line| {
        let start = end;
        end += line.len();
        let rest = line.strip_prefix(name)?.strip_prefix(':')?;
        rest.starts_with([' ', '\t', '\r', '\n'])
            .then_some(start..end)
    })
}

/// Where a line's value is, if it is a simple value that ends on that line.
fn value_in(yaml: &str, line: &Range<usize>, name: &str) -> Option<Range<usize>> {
    let continues = yaml[line.end..]
        .lines()
        .find(|next| !next.trim().is_empty() && !next.trim_start().starts_with('#'))
        .is_some_and(|next| next.starts_with([' ', '\t']));
    if continues {
        return None;
    }
    let after_name = &yaml[line.start + name.len() + 1..line.end];
    let value = after_name.trim_start();
    let length = match value.chars().next()? {
        '"' => double_quoted(value)?,
        '\'' => single_quoted(value)?,
        c if "|>&*!%@`[]{}#,?".contains(c) => return None,
        _ => value
            .find(" #")
            .unwrap_or(value.len())
            .min(value.find("\t#").unwrap_or(value.len())),
    };
    let rest = &value[length..];
    let comment = rest.trim_start();
    let ends_here = comment.is_empty() || (comment.starts_with('#') && comment.len() < rest.len());
    let start = line.end - value.len();
    let length = value[..length].trim_end().len();
    ends_here.then_some(start..start + length)
}

fn double_quoted(value: &str) -> Option<usize> {
    let mut escaped = false;
    value.char_indices().skip(1).find_map(|(at, c)| {
        let closes = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        closes.then_some(at + 1)
    })
}

fn single_quoted(value: &str) -> Option<usize> {
    // A doubled quote inside the text stands for one quote.
    let inner = value[1..].replace("''", "__");
    inner.find('\'').map(|at| at + 2)
}

fn rewrite_markdown(markdown: &str, before: &Item, target: &Item) -> Result<String, String> {
    let (title, body_start) = split_title(markdown)?;
    let newline = newline_of(&markdown[..body_start]);
    let mut head = markdown[..body_start].to_owned();
    if before.content.title != target.content.title {
        head.replace_range(title, &target.content.title);
    }
    let (old, new) = (before.content.plain_body(), target.content.plain_body());
    if old == new {
        return Ok(head + &markdown[body_start..]);
    }
    let native = |text: &str| text.replace('\n', newline);
    if let Some(added) = new.strip_prefix(&old).filter(|_| !old.is_empty()) {
        return Ok(head + markdown[body_start..].trim_end() + &native(added) + newline);
    }
    if !new.is_empty() {
        if !head.ends_with('\n') {
            head.push_str(newline);
        }
        head += &format!("{newline}{}{newline}", native(&new));
    }
    Ok(head)
}

fn newline_of(line: &str) -> &'static str {
    if line.ends_with("\r\n") { "\r\n" } else { "\n" }
}
