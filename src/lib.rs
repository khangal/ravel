//! Ravel keeps suggestions and deferred work from coding sessions for later.
//! See SPEC.md for the command contract.

mod briefing;
mod change;
mod config;
mod conflict;
mod env;
mod error;
mod files;
mod hook;
mod listing;
mod location;
mod overview;
mod record;
mod reference;
mod rewrite;
mod search;
mod session;
mod setup;
mod share;
mod store;
mod text;
mod waiting;

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use jiff::Timestamp;
use serde_json::{Value, json};
use uuid::{NoContext, Uuid};

use briefing::Briefing;
use change::{Closing, Edit};
use config::Config;
use conflict::Conflict;
use listing::{Closed, Ideas, Listing};
use overview::Survey;
use record::{Capture, Item, Kind, Status};
use reference::Reference;
use search::{Found, Query};
use session::Session;
use store::Project;
use text::{full_text, printable, short_path};
use waiting::Waits;

pub use env::Env;
pub use error::{Error, Result};

const MAX_INPUT: u64 = 1024 * 1024;

const CAPTURE_HELP: &str = r#"Fields (only title is required):
  title       One line
  kind        task, idea, inbox, reference or decision (default: inbox)
  body        Markdown: the reason, conditions and context
  next        One line: the very next step, if the title does not say it
  waiting_on  One line: what has to happen first (task only). A ref such
              as ATLAS-K7Q2 brings this item back when that one is done
  review_on   YYYY-MM-DD, the first day to bring it up (task only).
              With waiting_on, the day to check again
  key         Makes a retry of the same request safe
  source_url  A related http or https link

Example:
  ravel capture --json <<'JSON'
  {
    "kind": "task",
    "title": "Review blue deployment before removal",
    "body": "Blue is the rollback target. Check error rates first.",
    "review_on": "2026-12-30",
    "key": "atlas-rollout-42-blue"
  }
  JSON"#;

const EDIT_HELP: &str = r#"Give only the fields to change. Use null to clear one.
  title       One line
  kind        task, idea, inbox, reference or decision
  body        Replaces the whole text
  append      Adds a paragraph to the end of the text
  next        One line: the very next step
  waiting_on  One line: what has to happen first, or another item's ref
              (task only)
  review_on   YYYY-MM-DD, the first day to bring it up (task only)
  source_url  A related http or https link
  session     The conversation to reopen: claude or codex, then its ID.
              New items get it by themselves
  outcome     How it ended (closed items only)

Example:
  ravel edit ATLAS-K7Q2 --json <<'JSON'
  {"review_on": "2027-01-04"}
  JSON"#;

const TASK_HELP: &str = "\
A task without a date comes up in every new session until it is done. To save
notes with it, tell your agent to save it in ravel.";

const IDEA_HELP: &str = "\
Nothing reminds you of an idea. Only ravel ideas and ravel search show it. When
you decide on it, tell your agent, and it becomes a task with the same ref. To
decide against it, run ravel drop.";

const SEARCH_HELP: &str = "\
An item matches when it holds every word, in any order and any case. Closed
items are included. A file name or part of a link works too.";

const STORE_HELP: &str = "\
Use a folder that Dropbox or a similar service syncs to share items between
machines. Run the same command on each machine, one after the other, once the
folder has synced. The old folder is copied, never changed.";

const SETUP_HELP: &str = "\
Installs a skill that tells the agents how to use Ravel when you name it, and a
hook that reminds a new session of due items. Your other settings stay as they
are. Run it once per machine. Repeating it is safe.";

/// Keep suggestions and deferred work from coding sessions, and decide later.
#[derive(Parser)]
#[command(name = "ravel", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Save something you will do
    #[command(after_help = TASK_HELP)]
    Task {
        /// The task in one line
        #[arg(value_name = "TEXT")]
        words: Vec<String>,
        /// The first day to bring it up, YYYY-MM-DD
        #[arg(long, value_name = "DATE", requires = "words")]
        review_on: Option<String>,
        #[command(flatten)]
        scope: Scope,
    },
    /// List the open tasks in this project, due or not
    #[command(alias = "list")]
    Tasks {
        /// List finished tasks instead, newest first
        #[arg(long)]
        done: bool,
        #[command(flatten)]
        scope: Scope,
    },
    /// Save something you have not decided on
    #[command(after_help = IDEA_HELP)]
    Idea {
        /// The idea in one line
        #[arg(value_name = "TEXT")]
        words: Vec<String>,
        #[command(flatten)]
        scope: Scope,
    },
    /// List the ideas in this project, newest first
    Ideas {
        /// List the ideas you decided against instead
        #[arg(long)]
        dropped: bool,
        #[command(flatten)]
        scope: Scope,
    },
    /// Show what is due in this project, or in every one
    Due {
        /// Look at every project, not only this one
        #[arg(long, conflicts_with = "project")]
        all: bool,
        #[command(flatten)]
        scope: Scope,
    },
    /// Find tasks and ideas by words in their title, text, link or outcome
    #[command(after_help = SEARCH_HELP)]
    Search {
        /// One or more words, such as retry queue
        #[arg(value_name = "WORDS", required = true)]
        words: Vec<String>,
        /// Search every project, not only this one
        #[arg(long, conflicts_with = "project")]
        all: bool,
        #[command(flatten)]
        scope: Scope,
    },
    /// List every project with its due and open tasks
    Projects {
        /// Print one JSON object instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Show one task or idea in full
    Show {
        #[command(flatten)]
        item: Named,
        #[command(flatten)]
        scope: Scope,
    },
    /// Close a finished task
    Done {
        #[command(flatten)]
        item: Named,
        /// How it ended, or - to read the text from stdin
        #[arg(long, value_name = "TEXT")]
        outcome: Option<String>,
        #[command(flatten)]
        scope: Scope,
    },
    /// Close an idea you decided against
    Drop {
        #[command(flatten)]
        item: Named,
        /// Why, or - to read the text from stdin
        #[arg(long, value_name = "TEXT", alias = "outcome")]
        reason: Option<String>,
        #[command(flatten)]
        scope: Scope,
    },
    /// Bring back a task or idea that was closed
    Reopen {
        #[command(flatten)]
        item: Named,
        #[command(flatten)]
        scope: Scope,
    },
    /// Change a task or idea from a JSON object on stdin
    #[command(after_help = EDIT_HELP)]
    Edit {
        #[command(flatten)]
        item: Named,
        #[command(flatten)]
        scope: JsonScope,
    },
    /// Print a task or idea as a message for someone else, to paste into a chat
    #[command(after_help = "To copy it on a Mac: ravel share ATLAS-K7Q2 | pbcopy")]
    Share {
        #[command(flatten)]
        item: Named,
        /// Who gets it. The task then waits for them, and its notes say so
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
        /// The day to bring it up again if there is no answer, YYYY-MM-DD
        #[arg(long, value_name = "DATE", requires = "to")]
        review_on: Option<String>,
        /// Use this project instead of the current directory's
        #[arg(short, long, value_name = "SLUG")]
        project: Option<String>,
    },
    /// Reopen the conversation a task or idea was saved from, in its own folder
    Resume {
        #[command(flatten)]
        item: Named,
        /// Use this project instead of the current directory's
        #[arg(short, long, value_name = "SLUG")]
        project: Option<String>,
    },
    /// Save a task or idea with its notes from a JSON object on stdin
    #[command(after_help = CAPTURE_HELP)]
    Capture {
        #[command(flatten)]
        scope: JsonScope,
    },
    /// Create a project if absent and link the current directory to it
    Init { slug: String },
    /// Connect Ravel to Claude Code and Codex, printing every file it touches
    #[command(after_help = SETUP_HELP)]
    Setup {
        /// Take out everything that setup added
        #[arg(long)]
        remove: bool,
        /// Go ahead without asking
        #[arg(short, long)]
        yes: bool,
        /// Only update the skill, if it is installed. The installer runs this
        #[arg(long, conflicts_with_all = ["remove", "yes"])]
        refresh: bool,
    },
    /// Show the folder that holds all items, or move them to another one
    #[command(after_help = STORE_HELP)]
    Store {
        /// The new folder, such as ~/Dropbox/ravel
        folder: Option<PathBuf>,
    },
    /// Show the versions of an item that two machines changed, and keep one
    Resolve {
        #[command(flatten)]
        item: Named,
        /// Keep this version, remove the others and print what they said
        #[arg(long, value_name = "N")]
        keep: Option<usize>,
        #[command(flatten)]
        scope: Scope,
    },
    /// Answer a coding agent's hook event from stdin
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
    /// The name of due --json until 0.10
    #[command(hide = true)]
    Context {
        #[command(flatten)]
        scope: JsonScope,
    },
    /// The name of due --all until 0.10
    #[command(hide = true)]
    Review {
        /// Confirm that this looks beyond the current project
        #[arg(long, required = true)]
        all: bool,
        /// Print one JSON object instead of text
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum HookEvent {
    /// Tell a new session how many items are due, without changing anything
    SessionStart,
}

/// The item that a command is about, whatever its kind.
#[derive(clap::Args)]
struct Named {
    /// ATLAS-K7Q2, K7Q2 in the current project, or a full ID
    #[arg(value_name = "REF")]
    reference: String,
}

#[derive(clap::Args)]
struct Scope {
    /// Print one JSON object instead of text
    #[arg(long)]
    json: bool,
    /// Use this project instead of the current directory's
    #[arg(short, long, value_name = "SLUG")]
    project: Option<String>,
}

/// For commands that only an agent runs, which print nothing but JSON.
#[derive(clap::Args)]
struct JsonScope {
    /// Print one JSON object
    #[arg(long, required = true)]
    json: bool,
    /// Use this project instead of the current directory's
    #[arg(short, long, value_name = "SLUG")]
    project: Option<String>,
}

impl From<JsonScope> for Scope {
    fn from(JsonScope { json, project }: JsonScope) -> Self {
        Self { json, project }
    }
}

impl From<Option<String>> for Scope {
    fn from(project: Option<String>) -> Self {
        let json = false;
        Self { json, project }
    }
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
    let result = env().and_then(|env| execute(command, &env, stdin, stdout, &mut warnings));
    for warning in warnings {
        let _ = writeln!(stderr, "ravel: warning: {warning}");
    }
    let result = result.and_then(|output| {
        // Setup has already printed each step as it happened.
        if output.is_empty() {
            return Ok(());
        }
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
    stdout: &mut dyn Write,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let output = match command {
        Command::Task {
            words,
            review_on,
            scope,
        } => {
            return match words.is_empty() {
                true => tasks(env, false, scope, warnings),
                false => save(env, Kind::FollowUp, &words, review_on, scope, warnings),
            };
        }
        Command::Tasks { done, scope } => return tasks(env, done, scope, warnings),
        Command::Idea { words, scope } => {
            return match words.is_empty() {
                true => ideas(env, false, scope, warnings),
                false => save(env, Kind::Idea, &words, None, scope, warnings),
            };
        }
        Command::Ideas { dropped, scope } => return ideas(env, dropped, scope, warnings),
        Command::Due { all: true, scope } => return due_everywhere(env, scope.json, warnings),
        Command::Due { all: false, scope } => return due_here(env, scope, warnings),
        Command::Search { words, all, scope } => return search(env, &words, all, scope, warnings),
        Command::Projects { json } => return projects(env, json, warnings),
        Command::Show { item, scope } => {
            let json = scope.json;
            let (project, id) = locate(env, &item.reference, scope, warnings)?;
            let item = project.get(&id)?;
            if !json {
                return Ok(show_text(&project, &item));
            }
            full(&project, &item)
        }
        Command::Done {
            item,
            outcome,
            scope,
        } => return close(env, &item, Closing::Done, outcome, stdin, scope, warnings),
        Command::Drop {
            item,
            reason,
            scope,
        } => return close(env, &item, Closing::Dropped, reason, stdin, scope, warnings),
        Command::Reopen { item, scope } => return reopen(env, &item, scope, warnings),
        Command::Edit { item, scope } => {
            let (project, id) = locate(env, &item.reference, scope.into(), warnings)?;
            edit(env, &project, &id, stdin)?
        }
        Command::Share {
            item,
            to,
            review_on,
            project,
        } => {
            let (project, id) = locate(env, &item.reference, project.into(), warnings)?;
            let item = project.get(&id)?;
            let (to, review_on) = (to.as_deref(), review_on.as_deref());
            return share(env, &project, &item, to, review_on, warnings);
        }
        Command::Resume { item, project } => {
            let (project, id) = locate(env, &item.reference, project.into(), warnings)?;
            return resume(env, &project, &project.get(&id)?, stdout);
        }
        Command::Capture { scope } => capture(env, &required(env, scope.into(), warnings)?, stdin)?,
        Command::Init { slug } => return init(env, &slug, warnings),
        Command::Setup {
            remove,
            yes,
            refresh,
        } => {
            match (refresh, remove) {
                (true, _) => setup::refresh(env, stdout)?,
                (false, true) => setup::remove(env, yes, stdin, stdout)?,
                (false, false) => setup::install(env, yes, stdin, stdout)?,
            }
            return Ok(String::new());
        }
        Command::Store { folder: None } => {
            let config = Config::load(&env.config_dir, &env.home)?;
            let home = resolve(&env.home);
            return Ok(short_path(config.data_dir(&env.data_dir, &home)?, &home));
        }
        Command::Store {
            folder: Some(folder),
        } => return move_store(env, &folder, warnings),
        Command::Resolve { item, keep, scope } => {
            return resolve_versions(env, &item.reference, keep, scope, warnings);
        }
        Command::Hook {
            event: HookEvent::SessionStart,
        } => session_start(env, stdin, warnings)?,
        Command::Context { scope } => return due_here(env, scope.into(), warnings),
        Command::Review { all: _, json } => return due_everywhere(env, json, warnings),
    };
    Ok(output.to_string())
}

fn init(env: &Env, slug: &str, warnings: &mut Vec<String>) -> Result<String> {
    store::check_slug(slug)?;
    let root = resolve(&env.cwd);
    if resolve(&env.home).starts_with(&root) {
        return Err(Error::invalid(format!(
            "refusing to bind {}: every project below it would share these items",
            root.display()
        )));
    }

    let _lock = files::lock(&env.config_dir)?;
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);
    let data_dir = data_dir(env, &config)?;
    if overlap(&resolve(&data_dir), &root) {
        return Err(Error::invalid(format!(
            "refusing to bind {}: it overlaps the data store",
            root.display()
        )));
    }
    let bound = config.bound_to(&root).map(str::to_owned);
    if let Some(other) = bound.as_deref().filter(|other| *other != slug) {
        return Err(Error::invalid(format!(
            "{} is already bound to project {other}",
            root.display()
        )));
    }
    let origin = match Project::open(&data_dir, slug)? {
        Some(_) => "Using existing",
        None => {
            Project::create(&data_dir, slug)?;
            "Created"
        }
    };
    if bound.is_none() {
        config.bind(slug, &root)?;
    }
    Ok(format!("{origin} project {slug} for {}", root.display()))
}

/// Copy the items to another folder and use that one from now on.
fn move_store(env: &Env, folder: &Path, warnings: &mut Vec<String>) -> Result<String> {
    let home = resolve(&env.home);
    let to = resolve(&env.cwd.join(config::expand(folder, &env.home)));
    let _lock = files::lock(&env.config_dir)?;
    let mut config = Config::load(&env.config_dir, &env.home)?;
    warnings.append(&mut config.warnings);

    let from = resolve(config.store(&env.data_dir));
    let (old, new) = (short_path(&from, &home), short_path(&to, &home));
    if from == to {
        data_dir(env, &config)?;
        return Ok(format!("Already using {new}"));
    }
    if overlap(&from, &to) {
        return Err(Error::invalid(format!(
            "{new} overlaps the current store {old}"
        )));
    }
    if let Some((slug, root)) = config.bindings().find(|(_, root)| overlap(root, &to)) {
        return Err(Error::invalid(format!(
            "{new} overlaps {}, a folder of project {slug}. Keep items out of source code",
            short_path(root, &home)
        )));
    }

    let joined = location::check(&to)?;
    let copied = match data_dir(env, &config) {
        Ok(_) => location::copy(&from, &to)?,
        // The user may have moved the folder. An empty one would hide that.
        Err(_) if joined => {
            config.set_store(&to)?;
            return Ok(format!(
                "Items are now in {new}\n{old} is missing, so nothing was copied from it."
            ));
        }
        Err(e) => return Err(e),
    };
    config.set_store(&to)?;

    let mut out = format!("Items are now in {new}\n");
    out += &match copied.new {
        0 => "No new items to copy".to_owned(),
        1 => "Copied 1 item".to_owned(),
        n => format!("Copied {n} items"),
    };
    match copied.present {
        0 => {}
        1 => out += ", 1 was already there",
        n => out += &format!(", {n} were already there"),
    }
    out += ".\n";
    if from.exists() {
        out += &format!("The old folder {old} is unchanged and no longer used.\n");
    }
    out += match joined {
        true => {
            "It already had projects. Run ravel projects to see them, and ravel init \
             in a project folder to link it.\n"
        }
        false => "On another machine, let the folder sync first, then run ravel store there.\n",
    };
    Ok(out)
}

fn data_dir(env: &Env, config: &Config) -> Result<PathBuf> {
    config
        .data_dir(&env.data_dir, &resolve(&env.home))
        .map(Path::to_owned)
}

/// Whether one directory contains the other or both are the same.
fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn capture(env: &Env, project: &Project, stdin: &mut dyn Read) -> Result<Value> {
    let mut content = Capture::from_json(&read_input(stdin)?).map_err(Error::Invalid)?;

    let _lock = files::lock(&env.config_dir)?;
    if let Some(text) = &mut content.waiting_on {
        *text = waiting::settle(project, None, text)?;
    }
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
        session: env.session.clone(),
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
        "waiting_on": item.content.waiting_on,
        "review_on": item.content.review_on,
        "session": item.session,
    })
}

fn due_here(env: &Env, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    warn_unknown_zone(env, warnings);
    let json = scope.json;
    let today = env.now.date();
    let Some(project) = select_project(env, scope, warnings)? else {
        return Ok(match json {
            true => json!(Briefing::empty(today)).to_string(),
            false => "No project is linked to this folder. Run ravel init NAME to link one, or \
                      ravel due --all to see every project."
                .to_owned(),
        });
    };
    warnings.extend(project.conflict_warnings()?);
    if json {
        return Ok(json!(brief(env, &project, warnings)?).to_string());
    }
    let items = project.scan()?.complete(&project.slug)?;
    let mut waits = Waits::default();
    waits.read(&project, &items, warnings);
    let listing = Listing::new(&project.slug, &items, &waits, today, env.now.time_zone());
    Ok(listing.due_text())
}

fn brief(env: &Env, project: &Project, warnings: &mut Vec<String>) -> Result<Briefing> {
    let items = project.scan()?.complete(&project.slug)?;
    let mut waits = Waits::default();
    waits.read(project, &items, warnings);
    Ok(Briefing::select(
        &project.slug,
        &items,
        &waits,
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
        Ok(Some(project)) => brief(env, &project, warnings).and_then(|briefing| {
            let conflict = !project.conflicts()?.is_empty();
            Ok((briefing.items.len() + briefing.omitted, conflict))
        }),
        Ok(None) => Ok((0, false)),
        Err(e) => Err(e),
    };
    Ok(match due {
        Ok((0, false)) => json!({}),
        Ok((count, conflict)) => hook::reminder(count, conflict),
        Err(e) => {
            warnings.push(e.to_string());
            hook::unreadable()
        }
    })
}

fn edit(env: &Env, project: &Project, id: &str, stdin: &mut dyn Read) -> Result<Value> {
    let mut edit = Edit::from_json(&read_input(stdin)?).map_err(Error::Invalid)?;
    let _lock = files::lock(&env.config_dir)?;
    if let Some(Some(text)) = &mut edit.waiting_on {
        *text = waiting::settle(project, Some(id), text)?;
    }
    let (before, after) = project.update(id, |item| edit.apply(item))?;
    Ok(json!({
        "id": id,
        "ref": reference::short(&project.slug, id),
        "status": after.status,
        "waiting_on": after.content.waiting_on,
        "review_on": after.content.review_on,
        "changed": change::changed(&before, &after),
    }))
}

fn close(
    env: &Env,
    item: &Named,
    closing: Closing,
    outcome: Option<String>,
    stdin: &mut dyn Read,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let json = scope.json;
    let (project, id) = locate(env, &item.reference, scope, warnings)?;
    let name = closing.outcome_name();
    let outcome = match outcome {
        Some(dash) if dash == "-" => Some(
            String::from_utf8(read_input(stdin)?)
                .map_err(|_| Error::invalid(format!("the {name} is not UTF-8 text")))?,
        ),
        given => given,
    };
    let outcome = outcome
        .map(|text| record::check_text(name, &text))
        .transpose()
        .map_err(Error::Invalid)?;
    let now = whole_seconds(env.now.timestamp())?;
    let reference = reference::short(&project.slug, &id);
    let _lock = files::lock(&env.config_dir)?;
    let (_, item) = project.update(&id, |item| {
        closing.check(item, &reference)?;
        change::close(item, now, outcome.as_deref())
    })?;
    if !json {
        let verb = match closing {
            Closing::Done => "Closed",
            Closing::Dropped => "Dropped",
        };
        return Ok(confirmation(verb, &reference, &item));
    }
    Ok(json!({
        "id": id,
        "ref": reference,
        "status": item.status,
        "completed": item.completed,
        "outcome": item.outcome,
    })
    .to_string())
}

fn reopen(env: &Env, item: &Named, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    let json = scope.json;
    let (project, id) = locate(env, &item.reference, scope, warnings)?;
    let _lock = files::lock(&env.config_dir)?;
    let (before, item) = project.update(&id, |item| Ok(change::reopen(item)))?;
    let reference = reference::short(&project.slug, &id);
    if !json {
        return Ok(confirmation("Reopened", &reference, &item));
    }
    let cleared = (before.status == Status::Done)
        .then(|| json!({"completed": before.completed, "outcome": before.outcome}));
    Ok(json!({
        "id": id,
        "ref": reference,
        "status": item.status,
        "review_on": item.content.review_on,
        "cleared": cleared,
    })
    .to_string())
}

fn confirmation(verb: &str, reference: &str, item: &Item) -> String {
    format!("{verb} {reference}  {}", printable(&item.content.title))
}

fn tasks(env: &Env, done: bool, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    warn_unknown_zone(env, warnings);
    if done {
        return closed(env, Closing::Done, scope, warnings);
    }
    let json = scope.json;
    let project = required(env, scope, warnings)?;
    warnings.extend(project.conflict_warnings()?);
    let items = project.scan()?.complete(&project.slug)?;
    let mut waits = Waits::default();
    waits.read(&project, &items, warnings);
    let (today, tz) = (env.now.date(), env.now.time_zone());
    let listing = Listing::new(&project.slug, &items, &waits, today, tz);
    Ok(match json {
        true => json!(listing.output()).to_string(),
        false => listing.text(),
    })
}

fn ideas(env: &Env, dropped: bool, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    warn_unknown_zone(env, warnings);
    if dropped {
        return closed(env, Closing::Dropped, scope, warnings);
    }
    let json = scope.json;
    let project = required(env, scope, warnings)?;
    warnings.extend(project.conflict_warnings()?);
    let items = project.scan()?.complete(&project.slug)?;
    let ideas = Ideas::new(&project.slug, &items, env.now.date(), env.now.time_zone());
    Ok(match json {
        true => json!(ideas).to_string(),
        false => ideas.text(),
    })
}

/// Finished tasks, or the ideas that were dropped.
fn closed(env: &Env, closing: Closing, scope: Scope, warnings: &mut Vec<String>) -> Result<String> {
    let json = scope.json;
    let project = required(env, scope, warnings)?;
    warnings.extend(project.conflict_warnings()?);
    let items = project.scan()?.complete(&project.slug)?;
    let (today, tz) = (env.now.date(), env.now.time_zone());
    let closed = Closed::new(&project.slug, &items, closing, today, tz);
    Ok(match json {
        true => json!(closed).to_string(),
        false => closed.text(),
    })
}

/// Save a task or an idea from the words of a person at a terminal.
fn save(
    env: &Env,
    kind: Kind,
    words: &[String],
    review_on: Option<String>,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let json = scope.json;
    let project = required(env, scope, warnings)?;
    let text = words.join(" ");
    let (text, word) = (text.trim(), kind.word());
    if text == "list" {
        return Err(Error::invalid(format!("to list them, run ravel {word}s")));
    }
    // Someone who types a ref here wants to see or change that item.
    if let Some((owner, id)) = waiting::named(&project, text)? {
        let name = reference::short(&owner.slug, &id);
        return Err(Error::invalid(format!(
            "{name} is an item already: run ravel show {name} to see it, or change its \
             kind with ravel edit"
        )));
    }
    // The same checks as for any other item.
    let input = json!({"kind": word, "title": text, "review_on": review_on}).to_string();
    let saved = capture(env, &project, &mut input.as_bytes())?;
    if json {
        return Ok(saved.to_string());
    }
    let article = if kind == Kind::Idea { "an" } else { "a" };
    let mut out = format!(
        "Saved {} as {article} {word}: {}\n",
        saved["ref"].as_str().unwrap_or_default(),
        printable(text)
    );
    match (kind, review_on) {
        (Kind::Idea, _) => {}
        (_, Some(date)) => out += &format!("It comes up on {date}.\n"),
        (_, None) => {
            out += "It has no date, so it comes up in every new session until it is done.\n";
        }
    }
    Ok(out)
}

fn search(
    env: &Env,
    words: &[String],
    all: bool,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let json = scope.json;
    let query = Query::new(words).map_err(Error::Invalid)?;
    let found = if all {
        let (_, survey) = survey(env, warnings)?;
        Found::new(None, survey.items(), survey.unreadable().to_vec(), &query)
    } else {
        let project = required(env, scope, warnings)?;
        warnings.extend(project.conflict_warnings()?);
        let items = project.scan()?.complete(&project.slug)?;
        let slug = project.slug.as_str();
        let items = items.iter().map(|item| (slug, item));
        Found::new(Some(slug), items, Vec::new(), &query)
    };
    Ok(match json {
        true => json!(found).to_string(),
        false => found.text(),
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

fn due_everywhere(env: &Env, json: bool, warnings: &mut Vec<String>) -> Result<String> {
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
    let survey = Survey::read(&data_dir(env, &config)?, &config, warnings)?;
    Ok((config, survey))
}

fn warn_unknown_zone(env: &Env, warnings: &mut Vec<String>) {
    if env.now.time_zone().is_unknown() {
        warnings.push("cannot detect the local time zone, using UTC dates".into());
    }
}

/// Show every version of an item, or keep one of them.
fn resolve_versions(
    env: &Env,
    reference: &str,
    keep: Option<usize>,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let json = scope.json;
    let (project, id) = find(env, reference, scope, warnings)?;
    let _lock = match keep {
        Some(_) => Some(files::lock(&env.config_dir)?),
        None => None,
    };
    let versions = project.versions(&id)?;
    let conflict = Conflict {
        project: &project.slug,
        id: &id,
        versions: &versions,
    };
    let Some(number) = keep else {
        return Ok(match json {
            true => conflict.json(|item| full(&project, item)).to_string(),
            false => conflict.text(),
        });
    };
    let chosen = number.wrapping_sub(1);
    let version = versions.get(chosen).ok_or_else(|| {
        Error::invalid(format!(
            "there is no version {number}, choose from 1 to {}",
            versions.len()
        ))
    })?;
    let item = version
        .item
        .as_ref()
        .map_err(|problem| Error::storage(format!("version {number} cannot be read: {problem}")))?;
    project.keep(&versions, chosen)?;
    Ok(match json {
        true => conflict.kept_json(chosen, item).to_string(),
        false => conflict.kept_text(chosen),
    })
}

fn show_text(project: &Project, item: &Item) -> String {
    let mut out = full_text(&project.slug, item);
    if item.session.is_some() {
        let name = reference::short(&project.slug, &item.id);
        out += &format!("\nTo reopen the conversation it came from, run: ravel resume {name}\n");
    }
    out
}

/// Print the message. With a name, the item waits for that person from now on.
fn share(
    env: &Env,
    project: &Project,
    item: &Item,
    to: Option<&str>,
    review_on: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let text = share::message(item);
    if let Some(name) = to {
        let name = record::check_line("--to", name).map_err(Error::Invalid)?;
        let kind = item.content.kind;
        if kind != Kind::FollowUp {
            return Err(Error::invalid(format!(
                "only a task can wait for someone, and this has kind {}: leave out --to, or \
                 make it a task first",
                kind.word()
            )));
        }
        let today = env.now.date();
        let mut change = json!({"waiting_on": name});
        if let Some(note) = share::note(item, &name, today) {
            change["append"] = json!(note);
        }
        if let Some(date) = review_on {
            change["review_on"] = json!(date);
        }
        // The same checks as for an edit by hand.
        edit(env, project, &item.id, &mut change.to_string().as_bytes())?;
        let item = project.get(&item.id)?;
        let reference = reference::short(&project.slug, &item.id);
        let returns = match item.content.review_on {
            Some(date) if date > today => format!("and comes back on {date}"),
            Some(date) => {
                format!("but is still due since {date}: add --review-on with a later day")
            }
            None => "with no day to check again: add --review-on to set one".to_owned(),
        };
        // Not a warning. On stderr, because stdout goes to the clipboard.
        eprintln!("ravel: {reference} now waits for {name}, {returns}");
    }
    let length = text.trim_end().chars().count();
    if length > share::CHAT_LIMIT {
        warnings.push(format!(
            "this is {length} characters long, and Discord takes {} in one message, \
             so split or shorten it",
            share::CHAT_LIMIT
        ));
    }
    Ok(text)
}

/// Hand the terminal to the agent, or show the item if that is not possible.
fn resume(env: &Env, project: &Project, item: &Item, stdout: &mut dyn Write) -> Result<String> {
    let name = reference::short(&project.slug, &item.id);
    let instead = |reason: String| Ok(format!("{reason}\n\n{}", full_text(&project.slug, item)));
    let Some(text) = &item.session else {
        return instead(format!(
            "{name} does not say which conversation it came from. This is what it holds:"
        ));
    };
    let Some(session) = Session::parse(text) else {
        return instead(format!(
            "{name} came from a conversation that this version of ravel cannot reopen. \
             This is what it holds:"
        ));
    };
    let agent = session.agent();
    let Some(folder) = session.folder(env) else {
        return instead(format!(
            "The {agent} conversation is not on this computer. It took place on another \
             one, or it was deleted. This is what {name} holds:"
        ));
    };
    let shown = short_path(&folder, &env.home);
    if !folder.is_dir() {
        return instead(format!(
            "The {agent} conversation took place in {shown}, which no longer exists, so it \
             cannot be reopened. This is what {name} holds:"
        ));
    }
    let line = session.command_line(&folder);
    if !env.interactive {
        return Ok(format!(
            "To reopen the {agent} conversation, run this in a terminal:\n\n  {line}\n"
        ));
    }
    writeln!(stdout, "Reopening the {agent} conversation in {shown}")
        .and_then(|()| stdout.flush())
        .map_err(|e| Error::storage(format!("cannot write output: {e}")))?;
    let command = session.command();
    // Replaces this process, so the agent alone owns the terminal.
    let e = std::process::Command::new(command[0])
        .args(&command[1..])
        .current_dir(folder)
        .exec();
    Err(Error::storage(format!(
        "cannot start {}: {e}. To try it yourself, run: {line}",
        command[0]
    )))
}

/// Every field of one item.
fn full(project: &Project, item: &Item) -> Value {
    let content = &item.content;
    json!({
        "id": item.id,
        "ref": reference::short(&project.slug, &item.id),
        "project": project.slug,
        "kind": content.kind,
        "title": content.title,
        "status": item.status,
        "created": item.created,
        "completed": item.completed,
        "outcome": item.outcome,
        "next": content.next,
        "waiting_on": content.waiting_on,
        "review_on": content.review_on,
        "key": content.key,
        "source_url": content.source_url,
        "session": item.session,
        "body": content.body,
    })
}

/// Like `find`, with a warning if the item has more than one version.
fn locate(
    env: &Env,
    text: &str,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Result<(Project, String)> {
    let (project, id) = find(env, text, scope, warnings)?;
    if project.conflicts()?.contains(&id) {
        warnings.push(project.conflict_warning(&id));
    }
    Ok((project, id))
}

/// The project and full ID that a reference stands for.
fn find(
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
        store::check_slug(&slug)?;
        let config = Config::load(&env.config_dir, &env.home)?;
        return match Project::open(&data_dir(env, &config)?, &slug)? {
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
    match Project::open(&data_dir(env, &config)?, slug)? {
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
