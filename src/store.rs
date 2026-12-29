//! The synced data tree: one directory per project, one file per item.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::error::{Error, Result};
use crate::files;
use crate::record::{Item, check_id};
use crate::reference::{self, Reference};
use crate::rewrite::rewrite;

/// Slugs name directories, so this also keeps paths inside the store.
pub fn check_slug(slug: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if slug.starts_with(plain) && slug.chars().all(|c| plain(c) || c == '_' || c == '-') {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "{slug:?} is not a valid project slug: use lowercase letters, digits, - and _"
    )))
}

/// The names of all project directories, readable or not.
pub fn list(data_dir: &Path) -> Result<Vec<String>> {
    let dir = data_dir.join("projects");
    if !is_real_dir(&dir)? {
        return Ok(Vec::new());
    }
    let failed = |e: io::Error| Error::io("read", &dir, &e);
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && !entry.file_type().map_err(failed)?.is_file() {
            names.push(name);
        }
    }
    Ok(names)
}

pub struct Project {
    pub slug: String,
    dir: PathBuf,
    data_dir: PathBuf,
}

/// Every readable item in a project, plus a line for each malformed file.
pub struct Scan {
    pub items: Vec<Item>,
    malformed: Vec<String>,
}

/// One of the files that claim to be the same item.
pub struct Version {
    pub file: String,
    pub bytes: Vec<u8>,
    pub item: std::result::Result<Item, String>,
    path: PathBuf,
}

impl Scan {
    /// The items, or an error naming every file that could hide one.
    pub fn complete(self, slug: &str) -> Result<Vec<Item>> {
        if self.malformed.is_empty() {
            return Ok(self.items);
        }
        Err(Error::storage(format!(
            "project {slug} has items that cannot be read:\n  {}",
            self.malformed.join("\n  ")
        )))
    }
}

impl Project {
    /// Open an existing project. None means the store does not have it.
    pub fn open(data_dir: &Path, slug: &str) -> Result<Option<Self>> {
        check_slug(slug)?;
        let projects = data_dir.join("projects");
        let dir = projects.join(slug);
        if !is_real_dir(&projects)? || !is_real_dir(&dir)? {
            return Ok(None);
        }
        let path = dir.join("project.toml");
        let Some(bytes) = read_real_file(&path)? else {
            return Ok(None);
        };
        let bad = |problem: &str| Error::storage(format!("invalid {}: {problem}", path.display()));
        let document: DocumentMut = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| text.parse().ok())
            .ok_or_else(|| bad("not a TOML file"))?;
        if document.get("version").and_then(|v| v.as_integer()) != Some(1) {
            return Err(bad("version must be 1"));
        }
        if document.get("slug").and_then(|v| v.as_str()) != Some(slug) {
            return Err(bad("slug does not match its directory"));
        }
        Ok(Some(Self {
            slug: slug.to_owned(),
            dir,
            data_dir: data_dir.to_owned(),
        }))
    }

    /// Another project in the same store. None means the store does not have it.
    pub fn sibling(&self, slug: &str) -> Result<Option<Self>> {
        Self::open(&self.data_dir, slug)
    }

    /// Create a project that `open` did not find.
    pub fn create(data_dir: &Path, slug: &str) -> Result<Self> {
        check_slug(slug)?;
        let dir = data_dir.join("projects").join(slug);
        files::create_dir(&dir.join("items"))?;
        let identity = format!("version = 1\nslug = \"{slug}\"\n");
        files::create(&dir.join("project.toml"), identity.as_bytes())?;
        Self::open(data_dir, slug)?
            .ok_or_else(|| Error::storage(format!("project {slug} disappeared while creating it")))
    }

    pub fn scan(&self) -> Result<Scan> {
        let mut scan = Scan {
            items: Vec::new(),
            malformed: Vec::new(),
        };
        // Git does not keep an empty items directory, so it may be absent.
        let Some(dir) = self.items_dir()? else {
            return Ok(scan);
        };
        let failed = |e: io::Error| Error::io("read", &dir, &e);
        let mut paths = Vec::new();
        for entry in fs::read_dir(&dir).map_err(failed)? {
            let path = entry.map_err(failed)?.path();
            let hidden = path
                .file_name()
                .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
            if hidden || path.extension() != Some(OsStr::new("md")) {
                continue;
            }
            // Reported by `conflicts`, so it does not hide everything else.
            if let Some(id) = path.file_name().and_then(OsStr::to_str).and_then(copy_of)
                && file_type(&dir.join(file_name(id)))?.is_some()
            {
                continue;
            }
            paths.push(path);
        }
        // Said right away, because the wait would look like a hang.
        if let Some(notice) = download_notice(&self.slug, files::online_only(&paths)) {
            eprintln!("ravel: {notice}");
        }
        for path in paths {
            match read_item(&path) {
                Ok(Some((_, item))) => scan.items.push(item),
                Ok(None) => {} // removed since the listing
                Err(problem) => scan.malformed.push(problem),
            }
        }
        scan.malformed.sort();
        Ok(scan)
    }

    /// The full ID a reference stands for. Reads file names only, so a broken
    /// item cannot get in the way of another one.
    pub fn find(&self, reference: &Reference) -> Result<String> {
        let code = match reference {
            Reference::Id(id) => return Ok(id.clone()),
            Reference::Code { code, .. } => code,
        };
        let mut ids = self.ids()?;
        ids.retain(|id| reference::code(id) == *code);
        ids.sort();
        let name = reference::label(&self.slug, code);
        match ids.as_slice() {
            [id] => Ok(id.clone()),
            [] => Err(Error::invalid(format!(
                "project {} has no item {name}",
                self.slug
            ))),
            _ => Err(Error::invalid(format!(
                "{name} matches more than one item, use a full ID:\n  {}",
                ids.join("\n  ")
            ))),
        }
    }

    /// The ID of every item file, readable or not.
    pub fn ids(&self) -> Result<Vec<String>> {
        let id = |name: String| {
            let id = name.strip_suffix(".md")?;
            check_id(id).is_ok().then(|| id.to_owned())
        };
        Ok(self.names()?.into_iter().filter_map(id).collect())
    }

    /// The items that a sync service holds more than one version of.
    pub fn conflicts(&self) -> Result<Vec<String>> {
        let names = self.names()?;
        let ids: BTreeSet<_> = names.iter().filter_map(|name| copy_of(name)).collect();
        Ok(ids
            .into_iter()
            .filter(|id| names.contains(&file_name(id)))
            .map(str::to_owned)
            .collect())
    }

    /// One line for each item that needs a decision.
    pub fn conflict_warnings(&self) -> Result<Vec<String>> {
        let ids = self.conflicts()?;
        Ok(ids.iter().map(|id| self.conflict_warning(id)).collect())
    }

    pub fn conflict_warning(&self, id: &str) -> String {
        let name = reference::short(&self.slug, id);
        format!("{name} has more than one version, run ravel resolve {name}")
    }

    /// Every version of one item. The first is the one all commands use.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let mut names = self.names()?;
        names.retain(|name| copy_of(name) == Some(id));
        names.sort();
        names.insert(0, file_name(id));
        let dir = self.dir.join("items");
        let mut versions = Vec::new();
        for file in names {
            let path = dir.join(&file);
            match read_real_file(&path)? {
                Some(bytes) => versions.push(Version {
                    item: Item::parse(&bytes, id),
                    file,
                    path,
                    bytes,
                }),
                None if versions.is_empty() => {
                    return Err(Error::invalid(format!(
                        "project {} has no item {id}",
                        self.slug
                    )));
                }
                None => {} // removed since the listing
            }
        }
        Ok(versions)
    }

    /// Make one version the item and remove the others. The caller holds the
    /// lock and has checked that the version can be read.
    pub fn keep(&self, versions: &[Version], chosen: usize) -> Result<()> {
        let (item, copies) = versions.split_first().expect("an item has a version");
        if chosen > 0 {
            files::replace(&item.path, &item.bytes, &versions[chosen].bytes)?;
        }
        for copy in copies {
            files::remove(&copy.path, &copy.bytes)?;
        }
        Ok(())
    }

    fn names(&self) -> Result<Vec<String>> {
        let Some(dir) = self.items_dir()? else {
            return Ok(Vec::new());
        };
        let failed = |e: io::Error| Error::io("read", &dir, &e);
        let mut names = Vec::new();
        for entry in fs::read_dir(&dir).map_err(failed)? {
            names.extend(entry.map_err(failed)?.file_name().into_string().ok());
        }
        Ok(names)
    }

    pub fn get(&self, id: &str) -> Result<Item> {
        Ok(self.load(id)?.2)
    }

    /// Save a new item. It must read back as written before it is stored.
    pub fn add(&self, item: &Item) -> Result<()> {
        let bytes = item.render().into_bytes();
        if Item::parse(&bytes, &item.id).as_ref() != Ok(item) {
            return Err(Error::invalid(
                "this capture cannot be stored without changing its text",
            ));
        }
        let dir = self.dir.join("items");
        if self.items_dir()?.is_none() {
            files::create_dir(&dir)?;
        }
        files::create(&dir.join(file_name(&item.id)), &bytes)
    }

    /// Change one item and return it before and after. The caller holds the lock.
    pub fn update(
        &self,
        id: &str,
        change: impl FnOnce(&Item) -> std::result::Result<Item, String>,
    ) -> Result<(Item, Item)> {
        let (path, bytes, before) = self.load(id)?;
        let after = change(&before).map_err(|problem| {
            Error::invalid(format!("{}: {problem}", reference::short(&self.slug, id)))
        })?;
        if !after.same_as(&before) {
            let edited = rewrite(&bytes, &after)
                .map_err(|problem| Error::storage(format!("{}: {problem}", path.display())))?;
            files::replace(&path, &bytes, &edited)?;
        }
        Ok((before, after))
    }

    fn load(&self, id: &str) -> Result<(PathBuf, Vec<u8>, Item)> {
        check_id(id).map_err(Error::Invalid)?;
        let missing = || Error::invalid(format!("project {} has no item {id}", self.slug));
        let path = self.items_dir()?.ok_or_else(missing)?.join(file_name(id));
        let found = read_item(&path)
            .map_err(|problem| Error::storage(format!("malformed item {problem}")))?;
        let (bytes, item) = found.ok_or_else(missing)?;
        Ok((path, bytes, item))
    }

    fn items_dir(&self) -> Result<Option<PathBuf>> {
        let dir = self.dir.join("items");
        Ok(is_real_dir(&dir)?.then_some(dir))
    }
}

fn download_notice(slug: &str, files: usize) -> Option<String> {
    let items = match files {
        0 => return None,
        1 => "1 item".to_owned(),
        n => format!("{n} items"),
    };
    Some(format!(
        "downloading {items} of {slug}, which your sync service keeps online only. \
         Make the folder available offline to avoid this wait"
    ))
}

pub fn file_name(id: &str) -> String {
    format!("{id}.md")
}

/// The item that a sync service's extra file belongs to. Each service adds its
/// own text after the name: `ID (Ana's conflicted copy 2026-12-29).md`,
/// `ID 2.md`, `ID.sync-conflict-20261229-183600-ABCDEFG.md`.
fn copy_of(name: &str) -> Option<&str> {
    let (id, added) = name.strip_suffix(".md")?.split_at_checked(36)?;
    let separate = added.starts_with(|c: char| !c.is_alphanumeric());
    (separate && check_id(id).is_ok()).then_some(id)
}

fn read_item(path: &Path) -> std::result::Result<Option<(Vec<u8>, Item)>, String> {
    let describe = |problem: String| format!("{}: {problem}", path.display());
    let id = path.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    check_id(id).map_err(|_| describe("the file name is not a UUIDv7 item ID".into()))?;
    let Some(bytes) = read_real_file(path).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let item = Item::parse(&bytes, id).map_err(describe)?;
    Ok(Some((bytes, item)))
}

/// True for a directory, false when missing, an error for anything else.
fn is_real_dir(path: &Path) -> Result<bool> {
    match file_type(path)? {
        None => Ok(false),
        Some(kind) if kind.is_dir() => Ok(true),
        Some(_) => Err(Error::storage(format!(
            "{} is not a real directory",
            path.display()
        ))),
    }
}

/// Read a regular file without following a symlink out of the store.
pub fn read_real_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match file_type(path)? {
        None => Ok(None),
        Some(kind) if kind.is_file() => files::read(path),
        Some(_) => Err(Error::storage(format!(
            "{}: not a regular file",
            path.display()
        ))),
    }
}

fn file_type(path: &Path) -> Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path, &e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_announced_only_when_there_is_one() {
        assert_eq!(download_notice("atlas", 0), None);
        let notice = |files| download_notice("atlas", files).unwrap();
        assert!(notice(1).starts_with("downloading 1 item of atlas,"));
        assert!(notice(36).starts_with("downloading 36 items of atlas,"));
    }

    #[test]
    fn ordinary_and_missing_files_need_no_download() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("item.md");
        fs::write(&file, "text").unwrap();
        assert_eq!(files::online_only(&[file, dir.path().join("missing")]), 0);
    }
}
