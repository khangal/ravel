//! The conversation an item came from.
//!
//! An item holds only the agent's name and the conversation's ID, so it stays
//! valid on every machine. Items can come from anywhere, so the command that
//! reopens one is always built here and never read from an item.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use serde_json::Value;
use uuid::Uuid;

use crate::env::Env;
use crate::text::shell_quoted;

/// The folder is named near the top. Do not read a long conversation for it.
const SEARCHED: u64 = 8 * 1024 * 1024;

/// Everything Ravel knows about one agent. Another one needs only its own row.
struct Agent {
    key: &'static str,
    name: &'static str,
    /// Set by the agent for each command it runs.
    variable: &'static str,
    resume: &'static [&'static str],
    /// Finds the file of a conversation on this machine.
    find: fn(&Env, &str) -> Option<PathBuf>,
}

const AGENTS: [Agent; 2] = [
    Agent {
        key: "claude",
        name: "Claude Code",
        variable: "CLAUDE_CODE_SESSION_ID",
        resume: &["claude", "--resume"],
        find: |env, id| {
            let file = format!("{id}.jsonl");
            let projects = entries(&env.claude_dir.join("projects"));
            projects
                .map(|project| project.join(&file))
                .find(|path| path.is_file())
        },
    },
    Agent {
        key: "codex",
        name: "Codex",
        variable: "CODEX_THREAD_ID",
        resume: &["codex", "resume"],
        find: |env, id| {
            let ending = format!("-{id}.jsonl");
            // One folder each for the year, the month and the day.
            entries(&env.codex_dir.join("sessions"))
                .flat_map(|year| entries(&year))
                .flat_map(|month| entries(&month))
                .flat_map(|day| entries(&day))
                .find(|path| path.to_string_lossy().ends_with(&ending))
        },
    },
];

pub struct Session {
    agent: &'static Agent,
    id: String,
}

impl Session {
    /// Read text such as `claude 3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let (key, id) = (words.next()?, words.next()?);
        if words.next().is_some() {
            return None;
        }
        Self::new(AGENTS.iter().find(|agent| agent.key == key)?, id)
    }

    /// The conversation this process runs in. An agent started by another one
    /// inherits its variable, and then nothing says which of the two it is.
    pub fn current(variable: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let mut set = AGENTS
            .iter()
            .filter_map(|agent| Some((agent, variable(agent.variable)?)))
            .filter(|(_, id)| !id.is_empty());
        let (agent, id) = set.next()?;
        match set.next() {
            Some(_) => None,
            None => Self::new(agent, id.to_str()?),
        }
    }

    /// Both agents use UUIDs. Anything else could be read as an option.
    fn new(agent: &'static Agent, id: &str) -> Option<Self> {
        let id = Uuid::try_parse(id).ok()?.to_string();
        Some(Self { agent, id })
    }

    pub fn agent(&self) -> &'static str {
        self.agent.name
    }

    /// Where the conversation took place, or None if it is not on this machine.
    pub fn folder(&self, env: &Env) -> Option<PathBuf> {
        let file = File::open((self.agent.find)(env, &self.id)?).ok()?;
        BufReader::new(file.take(SEARCHED))
            .lines()
            .map_while(|line| line.ok())
            .filter_map(|line| serde_json::from_str::<Value>(&line).ok())
            .find_map(|line| {
                let cwd = line.get("cwd").or_else(|| line.get("payload")?.get("cwd"));
                Some(PathBuf::from(cwd?.as_str()?))
            })
    }

    /// The program and arguments that reopen it.
    pub fn command(&self) -> Vec<&str> {
        let mut command = self.agent.resume.to_vec();
        command.push(&self.id);
        command
    }

    /// The same as one line for a terminal, from any folder.
    pub fn command_line(&self, folder: &Path) -> String {
        let folder = shell_quoted(&folder.to_string_lossy());
        format!("cd {folder} && {}", self.command().join(" "))
    }
}

impl std::fmt::Display for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.agent.key, self.id)
    }
}

/// What is in a folder, or nothing if it cannot be read.
fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
}
