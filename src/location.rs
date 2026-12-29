//! Moving the store to a folder the user chose, such as one Dropbox syncs.
//!
//! Everything is compared before anything is written, and the old folder is
//! never changed. Running it again after a failure picks up where it stopped.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::files;
use crate::record::check_id;
use crate::reference;
use crate::store::{self, Project};

/// How many item files were copied, and how many the new folder already had.
#[derive(Default)]
pub struct Copied {
    pub new: usize,
    pub present: usize,
}

/// Whether `dir` can hold the store. True when it already has projects.
pub fn check(dir: &Path) -> Result<bool> {
    let shown = dir.display();
    match fs::metadata(dir) {
        Ok(found) if !found.is_dir() => {
            return Err(Error::invalid(format!("{shown} is not a folder")));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let parent = dir.parent().unwrap_or(dir);
            return match parent.is_dir() {
                true => Ok(false),
                false => Err(Error::invalid(format!(
                    "{} does not exist, so check the spelling or create it first",
                    parent.display()
                ))),
            };
        }
        Err(e) => return Err(Error::io("open", dir, &e)),
    }

    let names = visible(dir)?;
    if names.is_empty() {
        return Ok(false);
    }
    let slugs = match names.iter().any(|name| name == "projects") {
        true => store::list(dir)?,
        false => Vec::new(),
    };
    if slugs.is_empty() && names != ["projects"] {
        return Err(Error::invalid(format!(
            "{shown} already holds other files, so choose a new folder such as {}",
            dir.join("ravel").display()
        )));
    }
    // Do not mix items into someone's own folder called projects, or into a
    // store that is still arriving.
    for slug in &slugs {
        if !matches!(Project::open(dir, slug), Ok(Some(_))) {
            return Err(Error::storage(format!(
                "{} is not a complete Ravel project. If the folder is still \
                 syncing, wait for it to finish and try again",
                dir.join("projects").join(slug).display()
            )));
        }
    }
    Ok(!slugs.is_empty())
}

/// Copy every project to `to`. A file that differs there stops the copy.
pub fn copy(from: &Path, to: &Path) -> Result<Copied> {
    let (from, to) = (from.join("projects"), to.join("projects"));
    let (mut copied, mut missing, mut differing) = (Copied::default(), Vec::new(), Vec::new());
    for path in tree(&from)? {
        let bytes = store::read_real_file(&from.join(&path))?
            .ok_or_else(|| Error::storage(format!("{} disappeared", path.display())))?;
        let is_item = path.extension() == Some(OsStr::new("md"));
        match store::read_real_file(&to.join(&path))? {
            None => {
                copied.new += usize::from(is_item);
                missing.push((to.join(&path), bytes));
            }
            Some(there) if there == bytes => copied.present += usize::from(is_item),
            Some(_) => differing.push(label(&path)),
        }
    }
    if !differing.is_empty() {
        return Err(Error::storage(format!(
            "both folders have these, but not with the same content:\n  {}\n\
             Nothing was changed. Choose an empty folder, or make them match first",
            differing.join("\n  ")
        )));
    }

    files::create_dir(&to)?;
    for (path, bytes) in &missing {
        files::create_dir(path.parent().unwrap_or(&to))?;
        files::create(path, bytes)?;
    }
    for (path, bytes) in &missing {
        if files::read(path)?.as_ref() != Some(bytes) {
            return Err(Error::storage(format!(
                "{} was not copied correctly, still using the old folder",
                path.display()
            )));
        }
    }
    Ok(copied)
}

/// Every visible file below `root`, as a relative path in a stable order.
fn tree(root: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = match root.symlink_metadata() {
        Ok(_) => vec![PathBuf::new()],
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(Error::io("read", root, &e)),
    };
    while let Some(dir) = pending.pop() {
        for name in visible(&root.join(&dir))? {
            let path = dir.join(name);
            let full = root.join(&path);
            let kind = full
                .symlink_metadata()
                .map_err(|e| Error::io("read", &full, &e))?;
            match kind.is_dir() {
                true => pending.push(path),
                false => found.push(path),
            }
        }
    }
    found.sort();
    Ok(found)
}

fn visible(dir: &Path) -> Result<Vec<OsString>> {
    let failed = |e: io::Error| Error::io("read", dir, &e);
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        if !name.as_encoded_bytes().starts_with(b".") {
            names.push(name);
        }
    }
    Ok(names)
}

/// ATLAS-K7Q2 for an item, or the path of anything else.
fn label(path: &Path) -> String {
    let slug = path.iter().next().and_then(OsStr::to_str);
    let id = path.file_stem().and_then(OsStr::to_str);
    match (slug, id) {
        (Some(slug), Some(id)) if check_id(id).is_ok() => reference::short(slug, id),
        _ => path.display().to_string(),
    }
}
