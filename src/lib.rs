//! Ravel remembers deferred work and brings it back in a later session.
//! See SPEC.md for the command contract.

mod briefing;
mod config;
mod env;
mod error;
mod files;
mod record;
mod store;

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use jiff::Timestamp;
use serde_json::{Value, json};
use uuid::{NoContext, Uuid};

use briefing::Briefing;
use config::Config;
use record::{Capture, Item, Status};
use store::Project;

pub use env::Env;
pub use error::{Error, Result};

const MAX_CAPTURE: u64 = 1024 * 1024;

/// Remember deferred work and bring it back in the next session.
#[derive(Parser)]
#[command(name = "ravel", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a project if absent and bind the current directory to it
    Init { slug: String },
    /// Save one item from a JSON object on stdin
    Capture {
        #[command(flatten)]
        scope: Scope,
    },
    /// Show what is due in this project
    Context {
        #[command(flatten)]
        scope: Scope,
    },
    /// Show one item in full
    Show {
        id: String,
        #[command(flatten)]
        scope: Scope,
    },
    /// Mark one item done
    Done {
        id: String,
        #[command(flatten)]
        scope: Scope,
    },
}

#[derive(clap::Args)]
struct Scope {
    /// Print one JSON object
    #[arg(long, required = true)]
    json: bool,
    /// Use this project instead of the current directory's
    #[arg(short, long, value_name = "SLUG")]
    project: Option<String>,
}

/// Run one command and return its exit status.
pub fn run(
    args: impl IntoIterator<Item = OsString>,
    env: impl FnOnce() -> Result<Env>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let command = match Cli::try_parse_from(args) {
        Ok(cli) => cli.command,
        Err(e) => {
            let text = e.render();
            let _ = if e.use_stderr() {
                write!(stderr, "{text}")
            } else {
                write!(stdout, "{text}")
            };
            return u8::try_from(e.exit_code()).unwrap_or(2);
        }
    };
    let mut warnings = Vec::new();
    let result = env().and_then(|env| execute(command, &env, stdin, &mut warnings));
    for warning in warnings {
        let _ = writeln!(stderr, "ravel: warning: {warning}");
    }
    let result = result.and_then(|output| {
        writeln!(stdout, "{output}")
            .and_then(|()| stdout.flush())
            .map_err(|e| Error::storage(format!("cannot write output: {e}")))
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(stderr, "ravel: {e}");
            e.exit_code()
        }
    }
}

fn execute(
    command: Command,
    env: &Env,
    stdin: &mut dyn Read,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let output = match command {
        Command::Init { slug } => return init(env, &slug, warnings),
        Command::Capture { scope } => capture(env, &required(env, scope, warnings)?, stdin)?,
        Command::Context { scope } => context(env, scope, warnings)?,
        Command::Show { id, scope } => show(&required(env, scope, warnings)?, &id)?,
        Command::Done { id, scope } => {
            let project = required(env, scope, warnings)?;
            let _lock = files::lock(&env.config_dir)?;
            project.complete(&id)?;
            json!({"id": id, "status": Status::Done})
        }
    };
    Ok(output.to_string())
}

fn init(env: &Env, slug: &str, warnings: &mut Vec<String>) -> Result<String> {
    store::check_slug(slug)?;
    let root = resolve(&env.cwd);
    let data_dir = resolve(&env.data_dir);
    if resolve(&env.home).starts_with(&root) {
        return Err(Error::invalid(format!(
            "refusing to bind {}: every project below it would share these items",
            root.display()
        )));
    }
    if data_dir.starts_with(&root) || root.starts_with(&data_dir) {
        return Err(Error::invalid(format!(
            "refusing to bind {}: it overlaps the data store",
            root.display()
        )));
    }

    let _lock = files::lock(&env.config_dir)?;
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);
    let bound = config.bound_to(&root).map(str::to_owned);
    if let Some(other) = bound.as_deref().filter(|other| *other != slug) {
        return Err(Error::invalid(format!(
            "{} is already bound to project {other}",
            root.display()
        )));
    }
    let origin = match Project::open(&env.data_dir, slug)? {
        Some(_) => "Using existing",
        None => {
            Project::create(&env.data_dir, slug)?;
            "Created"
        }
    };
    if bound.is_none() {
        config.bind(slug, &root)?;
    }
    Ok(format!("{origin} project {slug} for {}", root.display()))
}

fn capture(env: &Env, project: &Project, stdin: &mut dyn Read) -> Result<Value> {
    let mut input = Vec::new();
    stdin
        .take(MAX_CAPTURE + 1)
        .read_to_end(&mut input)
        .map_err(|e| Error::storage(format!("cannot read stdin: {e}")))?;
    if input.len() as u64 > MAX_CAPTURE {
        return Err(Error::invalid("capture is larger than 1 MiB"));
    }
    let content = Capture::from_json(&input).map_err(Error::Invalid)?;

    let _lock = files::lock(&env.config_dir)?;
    if let Some(key) = &content.key {
        let mut items = project.scan()?.complete(&project.slug)?;
        items.retain(|item| item.content.key.as_ref() == Some(key));
        if let Some(saved) = items.iter().find(|item| content.same_as(&item.content)) {
            return Ok(receipt(project, saved, false));
        }
        if let Some(saved) = items.first() {
            return Err(Error::invalid(format!(
                "key {key:?} already belongs to item {} with different content",
                saved.id
            )));
        }
    }
    let now = env.now.timestamp();
    let item = Item {
        id: new_id(now),
        status: Status::Open,
        created: whole_seconds(now)?,
        content,
    };
    project.add(&item)?;
    Ok(receipt(project, &item, true))
}

fn receipt(project: &Project, item: &Item, created_new: bool) -> Value {
    json!({
        "id": item.id,
        "project": project.slug,
        "created_new": created_new,
        "status": item.status,
        "review_on": item.content.review_on,
    })
}

fn context(env: &Env, scope: Scope, warnings: &mut Vec<String>) -> Result<Value> {
    let (today, tz) = (env.now.date(), env.now.time_zone());
    if tz.is_unknown() {
        warnings.push("cannot detect the local time zone, using UTC dates".into());
    }
    let briefing = match select_project(env, scope, warnings)? {
        Some(project) => {
            let items = project.scan()?.complete(&project.slug)?;
            Briefing::select(&project.slug, &items, today, tz)
        }
        None => Briefing::empty(today),
    };
    Ok(json!(briefing))
}

fn show(project: &Project, id: &str) -> Result<Value> {
    let item = project.get(id)?;
    let content = &item.content;
    Ok(json!({
        "id": item.id,
        "project": project.slug,
        "kind": content.kind,
        "title": content.title,
        "status": item.status,
        "created": item.created,
        "review_on": content.review_on,
        "key": content.key,
        "source_url": content.source_url,
        "body": content.body,
    }))
}

fn required(env: &Env, scope: Scope, warnings: &mut Vec<String>) -> Result<Project> {
    select_project(env, scope, warnings)?.ok_or_else(|| {
        Error::invalid("no project is bound to this directory, run ravel init SLUG or pass -p SLUG")
    })
}

/// The project named by -p, or the one bound to the current directory.
fn select_project(env: &Env, scope: Scope, warnings: &mut Vec<String>) -> Result<Option<Project>> {
    if let Some(slug) = scope.project {
        return match Project::open(&env.data_dir, &slug)? {
            Some(project) => Ok(Some(project)),
            None => Err(Error::invalid(format!("no project named {slug}"))),
        };
    }
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);
    let Some(slug) = config.project_for(&resolve(&env.cwd)) else {
        return Ok(None);
    };
    match Project::open(&env.data_dir, slug)? {
        Some(project) => Ok(Some(project)),
        None => Err(Error::storage(format!(
            "this directory is bound to {slug}, but the store has no such project. \
             Sync the store, or run ravel init {slug} here to create it"
        ))),
    }
}

/// Resolve symlinks in the part of the path that exists.
fn resolve(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            return match path.strip_prefix(ancestor) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_owned()
}

fn new_id(now: Timestamp) -> String {
    let seconds = u64::try_from(now.as_second()).unwrap_or_default();
    let nanos = u32::try_from(now.subsec_nanosecond()).unwrap_or_default();
    Uuid::new_v7(uuid::Timestamp::from_unix(NoContext, seconds, nanos)).to_string()
}

fn whole_seconds(now: Timestamp) -> Result<Timestamp> {
    Timestamp::from_second(now.as_second())
        .map_err(|e| Error::storage(format!("invalid clock: {e}")))
}
