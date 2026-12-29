use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;

use crate::error::{Error, Result};

/// Everything a command takes from its surroundings, so tests can supply it.
pub struct Env {
    pub home: PathBuf,
    pub config_dir: PathBuf,
    /// Where the items are, unless the config names another folder.
    pub data_dir: PathBuf,
    pub cwd: PathBuf,
    pub now: ZonedDateTime,
}

impl Env {
    pub fn from_process() -> Result<Self> {
        let absolute = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let home =
            absolute("HOME").ok_or_else(|| Error::storage("HOME is not an absolute path"))?;
        let base = |name: &str, fallback: &str| {
            absolute(name)
                .unwrap_or_else(|| home.join(fallback))
                .join("ravel")
        };
        Ok(Self {
            config_dir: base("XDG_CONFIG_HOME", ".config"),
            data_dir: base("XDG_DATA_HOME", ".local/share"),
            cwd: std::env::current_dir().map_err(|e| Error::io("open", Path::new("."), &e))?,
            now: ZonedDateTime::now(),
            home,
        })
    }
}
