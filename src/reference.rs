//! Short references such as ATLAS-K7Q2 that people and agents can say aloud.
//!
//! The code comes from the item's own ID, so nothing extra is stored and every
//! machine shows the same one.

use uuid::Uuid;

use crate::record::check_id;
use crate::store::check_slug;

/// Crockford's base 32: no I, L, O or U, so codes are hard to misread.
const DIGITS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 4;
const ATTEMPTS: usize = 100;

/// How a caller names one item.
#[derive(Debug, PartialEq, Eq)]
pub enum Reference {
    Id(String),
    Code {
        project: Option<String>,
        code: String,
    },
}

impl Reference {
    /// Accept a full ID, ATLAS-K7Q2 or K7Q2, in any case.
    pub fn parse(text: &str) -> Result<Self, String> {
        if check_id(text).is_ok() {
            return Ok(Self::Id(text.to_owned()));
        }
        let (project, code) = match text.rsplit_once('-') {
            Some((slug, code)) => (Some(slug.to_ascii_lowercase()), code),
            None => (None, text),
        };
        let valid_project = project.as_deref().is_none_or(|p| check_slug(p).is_ok());
        match normalize(code) {
            Some(code) if valid_project => Ok(Self::Code { project, code }),
            _ => Err(format!(
                "{text:?} is not an item reference like ATLAS-K7Q2 or a full item ID"
            )),
        }
    }

    /// The project this reference names by itself.
    pub fn project(&self) -> Option<&str> {
        match self {
            Self::Id(_) => None,
            Self::Code { project, .. } => project.as_deref(),
        }
    }
}

/// The reference to show for an item.
pub fn short(project: &str, id: &str) -> String {
    label(project, &code(id))
}

pub fn label(project: &str, code: &str) -> String {
    format!("{}-{code}", project.to_ascii_uppercase())
}

/// The last 20 bits of the ID, which are random in a UUIDv7.
pub fn code(id: &str) -> String {
    let bits = Uuid::try_parse(id).map_or(0, |uuid| uuid.as_u128());
    (0..LENGTH)
        .rev()
        .map(|place| char::from(DIGITS[(bits >> (5 * place)) as usize & 31]))
        .collect()
}

/// Make an ID whose code no saved item uses. Only another machine can then
/// introduce a duplicate.
pub fn unused(taken: &[String], mut new_id: impl FnMut() -> String) -> String {
    let taken: Vec<_> = taken.iter().map(|id| code(id)).collect();
    let mut id = new_id();
    for _ in 1..ATTEMPTS {
        if !taken.contains(&code(&id)) {
            break;
        }
        id = new_id();
    }
    id
}

fn normalize(code: &str) -> Option<String> {
    let digit = |c: char| match c.to_ascii_uppercase() {
        'O' => Some('0'),
        'I' | 'L' => Some('1'),
        c => DIGITS.contains(&u8::try_from(c).ok()?).then_some(c),
    };
    let code: String = code.chars().map(digit).collect::<Option<_>>()?;
    (code.len() == LENGTH).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(tail: &str) -> String {
        format!("019b1234-aaaa-7000-8000-{tail}")
    }

    #[test]
    fn a_new_id_never_reuses_a_code() {
        let taken = [id("0000000abcde"), id("000000012345")];
        // Same last 20 bits as each saved item, then a free one.
        let mut next = ["fffffffabcde", "fffffff12345", "00000009abcd"].iter();
        let picked = unused(&taken, || id(next.next().unwrap()));
        assert_eq!(picked, id("00000009abcd"));
    }

    #[test]
    fn a_full_project_still_accepts_new_items() {
        let taken = [id("0000000abcde")];
        assert_eq!(unused(&taken, || taken[0].clone()), taken[0]);
    }
}
