//! The synced data tree: one directory per project, one file per item.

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
}

/// Every readable item in a project, plus a line for each malformed file.
pub struct Scan {
    pub items: Vec<Item>,
    malformed: Vec<String>,
}

impl Scan {
    /// The items, or an error naming every file that could hide one.
    pub fn complete(self, slug: &str) -> Result<Vec<Item>> {
        if self.malformed.is_empty() {
            return Ok(self.items);
        }
        Err(Error::storage(format!(
            "project {slug} has malformed items, fix or remove them:\n  {}",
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
        }))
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
        for entry in fs::read_dir(&dir).map_err(failed)? {
            let path = entry.map_err(failed)?.path();
            let hidden = path
                .file_name()
                .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
            if hidden || path.extension() != Some(OsStr::new("md")) {
                continue;
            }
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
        let Some(dir) = self.items_dir()? else {
            return Ok(Vec::new());
        };
        let failed = |e: io::Error| Error::io("read", &dir, &e);
        let mut ids = Vec::new();
        for entry in fs::read_dir(&dir).map_err(failed)? {
            let name = entry.map_err(failed)?.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".md"));
            ids.extend(id.filter(|id| check_id(id).is_ok()).map(str::to_owned));
        }
        Ok(ids)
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
        files::create(&dir.join(format!("{}.md", item.id)), &bytes)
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
        let path = self
            .items_dir()?
            .ok_or_else(missing)?
            .join(format!("{id}.md"));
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
fn read_real_file(path: &Path) -> Result<Option<Vec<u8>>> {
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
