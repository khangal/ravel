use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;

use crate::error::{Error, Result};
use crate::session::Session;

/// Everything a command takes from its surroundings, so tests can supply it.
pub struct Env {
    pub home: PathBuf,
    pub config_dir: PathBuf,
    /// Where the items are, unless the config names another folder.
    pub data_dir: PathBuf,
    /// Where each coding agent keeps its settings, present or not.
    pub claude_dir: PathBuf,
    pub codex_dir: PathBuf,
    /// This executable, so an agent's hook can start the same one.
    pub program: PathBuf,
    /// Whether a person can answer a question on stdin.
    pub interactive: bool,
    /// The conversation of the agent that runs this command, if any.
    pub session: Option<String>,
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
            claude_dir: absolute("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            codex_dir: absolute("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            program: std::env::current_exe().unwrap_or_else(|_| "ravel".into()),
            interactive: std::io::stdin().is_terminal(),
            session: Session::current(|name| std::env::var_os(name)).map(|s| s.to_string()),
            cwd: std::env::current_dir().map_err(|e| Error::io("open", Path::new("."), &e))?,
            now: ZonedDateTime::now(),
            home,
        })
    }
}
