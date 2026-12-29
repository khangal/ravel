//! Which checkout on this machine belongs to which project.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, Item, Table, value};

use crate::error::{Error, Result};
use crate::files;
use crate::store::check_slug;
use crate::text::short_path;

pub struct Config {
    /// The real file, so saving keeps a symlink from a dotfiles setup intact.
    path: PathBuf,
    original: Option<Vec<u8>>,
    document: DocumentMut,
    bindings: Vec<Binding>,
    /// The folder chosen with `ravel store`, if any.
    store: Option<PathBuf>,
    pub warnings: Vec<String>,
}

struct Binding {
    root: PathBuf,
    slug: String,
}

impl Config {
    pub fn load(config_dir: &Path, home: &Path) -> Result<Self> {
        let path = config_dir.join("config.toml");
        let path = fs::canonicalize(&path).unwrap_or(path);
        let original = files::read(&path)?;
        let mut config = Self {
            path,
            original,
            document: DocumentMut::new(),
            bindings: Vec::new(),
            store: None,
            warnings: Vec::new(),
        };
        if let Some(bytes) = &config.original {
            let bad = |problem: String| {
                Error::storage(format!(
                    "invalid config {}: {problem}",
                    config.path.display()
                ))
            };
            let text = std::str::from_utf8(bytes).map_err(|e| bad(e.to_string()))?;
            let document: DocumentMut = text.parse().map_err(|e| bad(format!("{e}")))?;
            let (bindings, warnings) = read_bindings(&document, home).map_err(bad)?;
            config.store = read_store(&document, home).map_err(bad)?;
            (config.document, config.bindings, config.warnings) = (document, bindings, warnings);
        } else {
            config.document["version"] = value(1);
        }
        Ok(config)
    }

    /// The folder that should hold the items, present or not.
    pub fn store<'a>(&'a self, default: &'a Path) -> &'a Path {
        self.store.as_deref().unwrap_or(default)
    }

    /// The folder that holds the items. A chosen folder has to be there: an
    /// empty list would look like finished work when Dropbox is not running.
    pub fn data_dir<'a>(&'a self, default: &'a Path, home: &Path) -> Result<&'a Path> {
        let dir = self.store(default);
        if self.store.is_some() {
            let projects = dir.join("projects");
            match fs::metadata(&projects) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(Error::storage(format!(
                        "the item folder {} is missing. If Dropbox or a similar service \
                         syncs it, check that it is running and up to date. If the folder \
                         has moved, run ravel store with its new place",
                        short_path(dir, home)
                    )));
                }
                Err(e) => return Err(Error::io("open", &projects, &e)),
            }
        }
        Ok(dir)
    }

    /// Keep the items in `dir` from now on.
    pub fn set_store(&mut self, dir: &Path) -> Result<()> {
        self.document["store"] = value(utf8(dir)?);
        self.save()?;
        self.store = Some(dir.to_owned());
        Ok(())
    }

    /// The project of the deepest bound directory containing `dir`.
    pub fn project_for(&self, dir: &Path) -> Option<&str> {
        self.bindings
            .iter()
            .filter(|binding| dir.starts_with(&binding.root))
            .max_by_key(|binding| binding.root.components().count())
            .map(|binding| binding.slug.as_str())
    }

    /// The project bound to exactly `root`.
    pub fn bound_to(&self, root: &Path) -> Option<&str> {
        self.bindings
            .iter()
            .find(|b| b.root == root)
            .map(|b| b.slug.as_str())
    }

    /// Every bound directory that exists on this machine.
    pub fn bindings(&self) -> impl Iterator<Item = (&str, &Path)> {
        self.bindings
            .iter()
            .map(|b| (b.slug.as_str(), b.root.as_path()))
    }

    /// Add a binding and save, leaving comments and unknown settings alone.
    pub fn bind(&mut self, slug: &str, root: &Path) -> Result<()> {
        let text = utf8(root)?;
        let mut projects = Table::new();
        projects.set_implicit(true);
        self.document
            .entry("projects")
            .or_insert(Item::Table(projects))
            .as_table_like_mut()
            .and_then(|projects| {
                projects
                    .entry(slug)
                    .or_insert(Item::Table(Table::new()))
                    .as_table_like_mut()
            })
            .and_then(|project| {
                project
                    .entry("paths")
                    .or_insert(value(Array::new()))
                    .as_array_mut()
            })
            .ok_or_else(|| Error::storage(format!("cannot add a path to {}", self.path.display())))?
            .push(text);
        self.save()?;
        self.bindings.push(Binding {
            root: root.to_owned(),
            slug: slug.to_owned(),
        });
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        let bytes = self.document.to_string().into_bytes();
        match &self.original {
            Some(before) => files::replace(&self.path, before, &bytes)?,
            None => files::create(&self.path, &bytes)?,
        }
        self.original = Some(bytes);
        Ok(())
    }
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::invalid(format!("{} is not valid UTF-8", path.display())))
}

/// Replace a leading ~/ with the home directory.
pub fn expand(path: &Path, home: &Path) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => path.to_owned(),
    }
}

fn read_store(document: &DocumentMut, home: &Path) -> std::result::Result<Option<PathBuf>, String> {
    let Some(setting) = document.get("store") else {
        return Ok(None);
    };
    let text = setting.as_str().ok_or("store must be a string")?;
    let path = expand(Path::new(text), home);
    match path.is_absolute() {
        true => Ok(Some(path)),
        false => Err(format!("store {text:?} must be absolute or start with ~/")),
    }
}

fn read_bindings(
    document: &DocumentMut,
    home: &Path,
) -> std::result::Result<(Vec<Binding>, Vec<String>), String> {
    if document.get("version").and_then(Item::as_integer) != Some(1) {
        return Err("version must be 1".into());
    }
    let (mut bindings, mut warnings) = (Vec::<Binding>::new(), Vec::new());
    let Some(projects) = document.get("projects") else {
        return Ok((bindings, warnings));
    };
    for (slug, project) in projects
        .as_table_like()
        .ok_or("projects must be a table")?
        .iter()
    {
        check_slug(slug).map_err(|e| e.to_string())?;
        let project = project
            .as_table_like()
            .ok_or(format!("project {slug} must be a table"))?;
        let Some(paths) = project.get("paths") else {
            continue;
        };
        for path in paths
            .as_array()
            .ok_or(format!("paths of {slug} must be an array"))?
        {
            let text = path
                .as_str()
                .ok_or(format!("paths of {slug} must be strings"))?;
            let path = match text.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(text),
            };
            if !path.is_absolute() {
                return Err(format!(
                    "path {text:?} of {slug} must be absolute or start with ~/"
                ));
            }
            let root = match fs::canonicalize(&path) {
                Ok(root) => root,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    warnings.push(format!(
                        "ignoring missing directory {text} of project {slug}"
                    ));
                    continue;
                }
                Err(e) => return Err(format!("cannot resolve path {text:?} of {slug}: {e}")),
            };
            match bindings.iter().find(|binding| binding.root == root) {
                Some(other) if other.slug != slug => {
                    return Err(format!(
                        "{} is bound to both {} and {slug}",
                        root.display(),
                        other.slug
                    ));
                }
                Some(_) => {}
                None => bindings.push(Binding {
                    root,
                    slug: slug.to_owned(),
                }),
            }
        }
    }
    Ok((bindings, warnings))
}
