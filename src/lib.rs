//! Ravel remembers deferred work and brings it back in a later session.
//! See SPEC.md for the command contract.

mod briefing;
mod change;
mod config;
mod env;
mod error;
mod files;
mod hook;
mod listing;
mod overview;
mod record;
mod reference;
mod rewrite;
mod store;
mod text;

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use jiff::Timestamp;
use serde_json::{Value, json};
use uuid::{NoContext, Uuid};

use briefing::Briefing;
use change::Edit;
use config::Config;
use listing::{Closed, Listing};
use overview::Survey;
use record::{Capture, Item, Status};
use reference::Reference;
use store::Project;

pub use env::Env;
pub use error::{Error, Result};

const MAX_INPUT: u64 = 1024 * 1024;

const CAPTURE_HELP: &str = r#"Fields (only title is required):
  title       One line
  kind        follow_up, inbox, reference or decision (default: inbox)
  body        Markdown: the reason, conditions and context
  review_on   YYYY-MM-DD, the first day to bring it up (follow_up only)
  key         Makes a retry of the same request safe
  source_url  A related http or https link

Example:
  ravel capture --json <<'JSON'
  {
    "kind": "follow_up",
    "title": "Review blue deployment before removal",
    "body": "Blue is the rollback target. Check error rates first.",
    "review_on": "2026-12-30",
    "key": "atlas-rollout-42-blue"
  }
  JSON"#;

const EDIT_HELP: &str = r#"Give only the fields to change. Use null to clear one.
  title       One line
  kind        follow_up, inbox, reference or decision
  body        Replaces the whole text
  append      Adds a paragraph to the end of the text
  review_on   YYYY-MM-DD, the first day to bring it up (follow_up only)
  source_url  A related http or https link
  outcome     How it ended (closed items only)

Example:
  ravel edit ATLAS-K7Q2 --json <<'JSON'
  {"review_on": "2027-01-04"}
  JSON"#;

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
    #[command(after_help = CAPTURE_HELP)]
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
        /// ATLAS-K7Q2, K7Q2 in the current project, or a full ID
        #[arg(value_name = "REF")]
        reference: String,
        #[command(flatten)]
        scope: Scope,
    },
    /// Change one item from a JSON object on stdin
    #[command(after_help = EDIT_HELP)]
    Edit {
        /// ATLAS-K7Q2, K7Q2 in the current project, or a full ID
        #[arg(value_name = "REF")]
        reference: String,
        #[command(flatten)]
        scope: Scope,
    },
    /// Mark one item done
    Done {
        /// ATLAS-K7Q2, K7Q2 in the current project, or a full ID
        #[arg(value_name = "REF")]
        reference: String,
        /// How it ended, or - to read the text from stdin
        #[arg(long, value_name = "TEXT")]
        outcome: Option<String>,
        #[command(flatten)]
        scope: Scope,
    },
    /// Bring a done item back
    Reopen {
        /// ATLAS-K7Q2, K7Q2 in the current project, or a full ID
        #[arg(value_name = "REF")]
        reference: String,
        #[command(flatten)]
        scope: Scope,
    },
    /// List every open item in this project, due or not
    List {
        /// List closed items instead, newest first
        #[arg(long)]
        done: bool,
        /// Print one JSON object instead of text
        #[arg(long)]
        json: bool,
        /// Use this project instead of the current directory's
        #[arg(short, long, value_name = "SLUG")]
        project: Option<String>,
    },
    /// List every project with its due and open items
    Projects {
        /// Print one JSON object instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Show what is due in every project
    Review {
        /// Confirm that this looks beyond the current project
        #[arg(long, required = true)]
        all: bool,
        /// Print one JSON object instead of text
        #[arg(long)]
        json: bool,
    },
    /// Answer a coding agent's hook event from stdin
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
}

#[derive(Subcommand)]
enum HookEvent {
    /// Tell a new session how many items are due, without changing anything
    SessionStart,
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
        writeln!(stdout, "{}", output.trim_end())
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
        Command::Show { reference, scope } => {
            let (project, id) = locate(env, &reference, scope, warnings)?;
            show(&project, &id)?
        }
        Command::Edit { reference, scope } => {
            let (project, id) = locate(env, &reference, scope, warnings)?;
            edit(env, &project, &id, stdin)?
        }
        Command::Done {
            reference,
            outcome,
            scope,
        } => {
            let (project, id) = locate(env, &reference, scope, warnings)?;
            done(env, &project, &id, outcome, stdin)?
        }
        Command::Reopen { reference, scope } => {
            let (project, id) = locate(env, &reference, scope, warnings)?;
            reopen(env, &project, &id)?
        }
        Command::List {
            done,
            json,
            project,
        } => return list(env, done, Scope { json, project }, warnings),
        Command::Projects { json } => return projects(env, json, warnings),
        Command::Review { all: _, json } => return review(env, json, warnings),
        Command::Hook {
            event: HookEvent::SessionStart,
        } => session_start(env, stdin, warnings)?,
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
    let content = Capture::from_json(&read_input(stdin)?).map_err(Error::Invalid)?;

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
        id: reference::unused(&project.ids()?, || new_id(now)),
        status: Status::Open,
        created: whole_seconds(now)?,
        completed: None,
        outcome: None,
        content,
    };
    project.add(&item)?;
    Ok(receipt(project, &item, true))
}

fn read_input(stdin: &mut dyn Read) -> Result<Vec<u8>> {
    let mut input = Vec::new();
    stdin
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)
        .map_err(|e| Error::storage(format!("cannot read stdin: {e}")))?;
    if input.len() as u64 > MAX_INPUT {
        return Err(Error::invalid("input is larger than 1 MiB"));
    }
    Ok(input)
}

fn receipt(project: &Project, item: &Item, created_new: bool) -> Value {
    json!({
        "id": item.id,
        "ref": reference::short(&project.slug, &item.id),
        "project": project.slug,
        "created_new": created_new,
        "status": item.status,
        "review_on": item.content.review_on,
    })
}

fn context(env: &Env, scope: Scope, warnings: &mut Vec<String>) -> Result<Value> {
    warn_unknown_zone(env, warnings);
    let briefing = match select_project(env, scope, warnings)? {
        Some(project) => brief(env, &project)?,
        None => Briefing::empty(env.now.date()),
    };
    Ok(json!(briefing))
}

fn brief(env: &Env, project: &Project) -> Result<Briefing> {
    let items = project.scan()?.complete(&project.slug)?;
    Ok(Briefing::select(
        &project.slug,
        &items,
        env.now.date(),
        env.now.time_zone(),
    ))
}

/// Report only a count, for the directory named in the event.
fn session_start(env: &Env, stdin: &mut dyn Read, warnings: &mut Vec<String>) -> Result<Value> {
    let _watchdog = hook::Watchdog::start();
    // Clients can read exit status 2 as a request to block, so never use it.
    let input = read_input(stdin).map_err(|e| Error::storage(e.to_string()))?;
    let dir = hook::session_dir(&input).map_err(Error::Storage)?;
    let dir = fs::canonicalize(&dir).map_err(|e| Error::io("open", &dir, &e))?;

    let due = match project_at(env, &dir, warnings) {
        Ok(Some(project)) => {
            brief(env, &project).map(|briefing| briefing.items.len() + briefing.omitted)
        }
        Ok(None) => Ok(0),
        Err(e) => Err(e),
    };
    Ok(match due {
        Ok(0) => json!({}),
        Ok(count) => hook::reminder(count),
        Err(e) => {
            warnings.push(e.to_string());
            hook::unreadable()
        }
    })
}

fn edit(env: &Env, project: &Project, id: &str, stdin: &mut dyn Read) -> Result<Value> {
    let edit = Edit::from_json(&read_input(stdin)?).map_err(Error::Invalid)?;
    let _lock = files::lock(&env.config_dir)?;
    let (before, after) = project.update(id, |item| edit.apply(item))?;
    Ok(json!({
        "id": id,
        "ref": reference::short(&project.slug, id),
        "status": after.status,
        "review_on": after.content.review_on,
        "changed": change::changed(&before, &after),
    }))
}

fn done(
    env: &Env,
    project: &Project,
    id: &str,
    outcome: Option<String>,
    stdin: &mut dyn Read,
) -> Result<Value> {
    let outcome = match outcome {
        Some(dash) if dash == "-" => Some(
            String::from_utf8(read_input(stdin)?)
                .map_err(|_| Error::invalid("the outcome is not UTF-8 text"))?,
        ),
        given => given,
    };
    let outcome = outcome
        .map(|text| record::check_text("outcome", &text))
        .transpose()
        .map_err(Error::Invalid)?;
    let now = whole_seconds(env.now.timestamp())?;
    let _lock = files::lock(&env.config_dir)?;
    let (_, item) = project.update(id, |item| change::close(item, now, outcome.as_deref()))?;
    Ok(json!({
        "id": id,
        "ref": reference::short(&project.slug, id),
        "status": item.status,
        "completed": item.completed,
        "outcome": item.outcome,
    }))
}

fn reopen(env: &Env, project: &Project, id: &str) -> Result<Value> {
    let _lock = files::lock(&env.config_dir)?;
    let (before, item) = project.update(id, |item| Ok(change::reopen(item)))?;
    let cleared = (before.status == Status::Done)
        .then(|| json!({"completed": before.completed, "outcome": before.outcome}));
    Ok(json!({
        "id": id,
        "ref": reference::short(&project.slug, id),
        "status": item.status,
        "review_on": item.content.review_on,
        "cleared": cleared,
    }))
}

fn list(env: &Env, done: bool, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    warn_unknown_zone(env, warnings);
    let json = scope.json;
    let project = required(env, scope, warnings)?;
    let items = project.scan()?.complete(&project.slug)?;
    let (today, tz) = (env.now.date(), env.now.time_zone());
    if done {
        let closed = Closed::new(&project.slug, &items, today, tz);
        return Ok(if json {
            json!(closed).to_string()
        } else {
            closed.text()
        });
    }
    let listing = Listing::new(&project.slug, &items, today, tz);
    Ok(if json {
        json!(listing.output()).to_string()
    } else {
        listing.text()
    })
}

fn projects(env: &Env, json: bool, warnings: &mut Vec<String>) -> Result<String> {
    let (config, survey) = survey(env, warnings)?;
    let projects = survey.projects(&config, env.now.date(), env.now.time_zone());
    Ok(if json {
        json!(projects).to_string()
    } else {
        projects.text(&resolve(&env.home))
    })
}

fn review(env: &Env, json: bool, warnings: &mut Vec<String>) -> Result<String> {
    let (_, survey) = survey(env, warnings)?;
    let (today, tz) = (env.now.date(), env.now.time_zone());
    Ok(if json {
        json!(survey.review(today, tz)).to_string()
    } else {
        survey.review_text(today, tz)
    })
}

fn survey(env: &Env, warnings: &mut Vec<String>) -> Result<(Config, Survey)> {
    warn_unknown_zone(env, warnings);
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);
    let survey = Survey::read(&env.data_dir, &config, warnings)?;
    Ok((config, survey))
}

fn warn_unknown_zone(env: &Env, warnings: &mut Vec<String>) {
    if env.now.time_zone().is_unknown() {
        warnings.push("cannot detect the local time zone, using UTC dates".into());
    }
}

fn show(project: &Project, id: &str) -> Result<Value> {
    let item = project.get(id)?;
    let content = &item.content;
    Ok(json!({
        "id": item.id,
        "ref": reference::short(&project.slug, &item.id),
        "project": project.slug,
        "kind": content.kind,
        "title": content.title,
        "status": item.status,
        "created": item.created,
        "completed": item.completed,
        "outcome": item.outcome,
        "review_on": content.review_on,
        "key": content.key,
        "source_url": content.source_url,
        "body": content.body,
    }))
}

/// The project and full ID that a reference stands for.
fn locate(
    env: &Env,
    text: &str,
    mut scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<(Project, String)> {
    let reference = Reference::parse(text).map_err(Error::Invalid)?;
    if let Some(named) = reference.project() {
        if scope.project.as_deref().is_some_and(|slug| slug != named) {
            return Err(Error::invalid(format!(
                "{text} belongs to project {named}, not the one given with -p"
            )));
        }
        scope.project = Some(named.to_owned());
    }
    let project = required(env, scope, warnings)?;
    let id = project.find(&reference)?;
    Ok((project, id))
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
    project_at(env, &resolve(&env.cwd), warnings)
}

/// The project bound to a canonical directory or its nearest bound parent.
fn project_at(env: &Env, dir: &Path, warnings: &mut Vec<String>) -> Result<Option<Project>> {
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);
    let Some(slug) = config.project_for(dir) else {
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
