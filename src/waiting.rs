//! Follow-ups that wait for something else to happen first.
//!
//! Ravel can tell by itself only when that is another item. A deploy or a
//! person stays plain text, and someone has to say that the wait is over.

use std::collections::BTreeSet;

use crate::error::{Error, Result};
use crate::record::{Item, Kind, Status};
use crate::reference::{self, Reference};
use crate::store::Project;

/// Which items no longer have to wait, because the one they name is done.
#[derive(Default)]
pub struct Waits {
    over: BTreeSet<String>,
}

impl Waits {
    /// Look up the items that these follow-ups name. Another project is asked
    /// only whether its item is done.
    pub fn read(&mut self, project: &Project, items: &[Item], warnings: &mut Vec<String>) {
        for item in items {
            let Some(text) = &item.content.waiting_on else {
                continue;
            };
            if item.status != Status::Open || item.content.kind != Kind::FollowUp {
                continue;
            }
            match is_done(project, text) {
                Ok(true) => {
                    self.over.insert(item.id.clone());
                }
                Ok(false) => {}
                Err(e) => warnings.push(format!(
                    "{} waits for {text}: {e}",
                    reference::short(&project.slug, &item.id)
                )),
            }
        }
    }

    pub fn over(&self, item: &Item) -> bool {
        self.over.contains(&item.id)
    }

    /// Still waiting, with no day to check again, so nothing brings it up.
    pub fn holds(&self, item: &Item) -> bool {
        item.status == Status::Open
            && item.content.kind == Kind::FollowUp
            && item.content.waiting_on.is_some()
            && item.content.review_on.is_none()
            && !self.over(item)
    }
}

/// Check the item that a new waiting_on names, and write its ref the usual way.
/// A typo would wait forever. Text that names no project here is left alone.
pub fn settle(project: &Project, own_id: Option<&str>, text: &str) -> Result<String> {
    let Some((owner, id)) = named(project, text)? else {
        return Ok(text.to_owned());
    };
    if own_id == Some(id.as_str()) {
        return Err(Error::invalid("an item cannot wait for itself"));
    }
    Ok(reference::short(&owner.slug, &id))
}

fn is_done(project: &Project, text: &str) -> Result<bool> {
    match named(project, text)? {
        Some((owner, id)) => Ok(owner.get(&id)?.status == Status::Done),
        None => Ok(false),
    }
}

/// The item a text names, if all of it is a ref such as ATLAS-K7Q2.
pub fn named(project: &Project, text: &str) -> Result<Option<(Project, String)>> {
    let Ok(reference) = Reference::parse(text) else {
        return Ok(None);
    };
    let slug = match (&reference, reference.project()) {
        (_, Some(slug)) => slug,
        (Reference::Id(_), _) => {
            return Err(Error::invalid(
                "name another item by its ref, such as ATLAS-K7Q2, not by its full ID",
            ));
        }
        // Four letters without a project are more likely a word or a name.
        _ => return Ok(None),
    };
    // Other trackers use names of the same shape.
    let Some(owner) = project.sibling(slug)? else {
        return Ok(None);
    };
    let id = owner.find(&reference)?;
    Ok(Some((owner, id)))
}
