//! Connecting Ravel to the coding agents on this machine, and undoing it.
//!
//! Everything is planned before anything is written, so a problem with one
//! file leaves the others alone. Each location is printed as it changes.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Map, Value, json};

use crate::env::Env;
use crate::error::{Error, Result};
use crate::files;
use crate::resolve;
use crate::text::{shell_quoted, short_path};

const SKILL: &str = include_str!("../integrations/skill/SKILL.md");
/// Only a file with this text may be replaced or removed.
const MARK: &str = "Installed by ravel setup";
const HOOK: &str = " hook session-start";
/// Codex lists the hook under this text. Claude Code shows it while it runs.
const LABEL: &str = "Checking Ravel for due items";

/// One location and what has to happen there. None means it is as it should be.
struct Step {
    shown: PathBuf,
    /// The file behind a symlink, so that a dotfiles setup stays intact.
    path: PathBuf,
    purpose: &'static str,
    change: Option<Change>,
}

enum Change {
    Create(Vec<u8>),
    Replace { before: Vec<u8>, after: Vec<u8> },
    Link { target: PathBuf },
    Delete(Vec<u8>),
    Unlink,
}

impl Change {
    /// The word for it before and after it happens.
    fn words(&self) -> (&'static str, &'static str) {
        match self {
            Self::Create(_) => ("create", "created"),
            Self::Replace { .. } => ("update", "updated"),
            Self::Link { .. } => ("link", "linked"),
            Self::Delete(_) | Self::Unlink => ("remove", "removed"),
        }
    }
}

struct Agent {
    name: &'static str,
    dir: PathBuf,
    /// Where it keeps its hooks, inside its own folder.
    settings: &'static str,
}

fn agents(env: &Env) -> [Agent; 2] {
    [
        Agent {
            name: "Claude Code",
            dir: env.claude_dir.clone(),
            settings: "settings.json",
        },
        Agent {
            name: "Codex",
            dir: env.codex_dir.clone(),
            settings: "hooks.json",
        },
    ]
}

/// Codex reads this folder itself. Claude Code gets a link to it.
fn skill_dir(env: &Env) -> PathBuf {
    env.home.join(".agents/skills/ravel")
}

pub fn install(env: &Env, yes: bool, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<()> {
    let agents: Vec<_> = agents(env)
        .into_iter()
        .filter(|agent| agent.dir.is_dir())
        .collect();
    if agents.is_empty() {
        return Err(Error::invalid(
            "found neither Claude Code nor Codex: start one of them once, then run ravel setup again",
        ));
    }
    let names = agents
        .iter()
        .map(|a| a.name)
        .collect::<Vec<_>>()
        .join(" and ");
    let mut steps = vec![skill_step(env)?];
    if agents[0].dir == env.claude_dir {
        steps.extend(link_step(env)?);
    }
    let command = command(&env.program)?;
    for agent in &agents {
        steps.push(hook_step(agent, Some(&command), env)?);
    }

    if steps.iter().all(|step| step.change.is_none()) {
        say(out, &format!("Ravel is already set up for {names}:\n\n"))?;
        return say(out, &table(env, &steps, |_| "in place"));
    }
    say(out, &format!("Setting up Ravel for {names}\n\n"))?;
    if !confirmed(env, &steps, yes, "ravel setup --yes", stdin, out)? {
        return Ok(());
    }
    let codex_changed = steps
        .iter()
        .any(|step| step.shown.starts_with(&env.codex_dir) && step.change.is_some());
    apply(env, &steps, out)?;
    if codex_changed {
        say(
            out,
            "\nIn Codex, run /hooks and trust the new hook. Codex skips it until then.\n",
        )?;
    }
    say(
        out,
        "\nStart a new session and ask “what is due in ravel?”. To link a project, run \
         ravel init NAME in its folder. To undo this, run ravel setup --remove.\n",
    )
}

pub fn remove(env: &Env, yes: bool, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<()> {
    let mut steps = Vec::new();
    for agent in agents(env) {
        steps.push(hook_step(&agent, None, env)?);
    }
    let (dir, link) = (skill_dir(env), env.claude_dir.join("skills/ravel"));
    if link.is_symlink() && points_to(&link, &dir) {
        steps.push(Step {
            shown: link.clone(),
            path: link,
            purpose: "the link to the skill",
            change: Some(Change::Unlink),
        });
    }
    let path = dir.join("SKILL.md");
    if let Some(bytes) = files::read(&path)?.filter(|bytes| is_ours(bytes)) {
        steps.push(Step {
            shown: path.clone(),
            path,
            purpose: "the skill",
            change: Some(Change::Delete(bytes)),
        });
    }
    steps.retain(|step| step.change.is_some());
    if steps.is_empty() {
        return say(
            out,
            "Ravel is not set up here, so there is nothing to remove\n",
        );
    }
    say(out, "Removing the Ravel skill and reminder\n\n")?;
    if !confirmed(env, &steps, yes, "ravel setup --remove --yes", stdin, out)? {
        return Ok(());
    }
    apply(env, &steps, out)?;
    // Fails if someone keeps other files there, and then it should stay.
    let _ = fs::remove_dir(dir);
    say(out, "\nYour items and linked projects are unchanged.\n")
}

/// After an update: bring an installed skill up to date and do nothing else.
pub fn refresh(env: &Env, out: &mut dyn Write) -> Result<()> {
    let path = skill_dir(env).join("SKILL.md");
    match files::read(&path)? {
        Some(before) if is_ours(&before) && before != SKILL.as_bytes() => {
            files::replace(&path, &before, SKILL.as_bytes())?;
            let shown = short_path(&path, &env.home);
            say(out, &format!("Updated the skill in {shown}\n"))
        }
        _ => Ok(()),
    }
}

fn is_ours(skill: &[u8]) -> bool {
    String::from_utf8_lossy(skill).contains(MARK)
}

fn not_ours(env: &Env, path: &Path) -> Error {
    Error::invalid(format!(
        "{} was not installed by ravel, so nothing was changed. Move it away and try again",
        short_path(path, &env.home)
    ))
}

fn skill_step(env: &Env) -> Result<Step> {
    let path = skill_dir(env).join("SKILL.md");
    let after = SKILL.as_bytes().to_vec();
    let change = match files::read(&path)? {
        None => Some(Change::Create(after)),
        Some(before) if before == after => None,
        Some(before) if is_ours(&before) => Some(Change::Replace { before, after }),
        Some(_) => return Err(not_ours(env, &path)),
    };
    Ok(Step {
        shown: path.clone(),
        path,
        purpose: "the skill",
        change,
    })
}

/// None when both agents already share one skills folder.
fn link_step(env: &Env) -> Result<Option<Step>> {
    let (dir, link) = (skill_dir(env), env.claude_dir.join("skills/ravel"));
    let parents = (link.parent(), dir.parent());
    if parents.0.map(resolve) == parents.1.map(resolve) {
        return Ok(None);
    }
    let change = if points_to(&link, &dir) {
        None
    } else if fs::symlink_metadata(&link).is_ok() {
        return Err(not_ours(env, &link));
    } else {
        Some(Change::Link { target: dir })
    };
    Ok(Some(Step {
        shown: link.clone(),
        path: link,
        purpose: "the same skill for Claude Code",
        change,
    }))
}

fn points_to(link: &Path, dir: &Path) -> bool {
    resolve(link) == resolve(dir) || fs::read_link(link).is_ok_and(|target| target == dir)
}

/// Add the reminder to an agent's settings, or take it out without a command.
fn hook_step(agent: &Agent, command: Option<&str>, env: &Env) -> Result<Step> {
    let shown = agent.dir.join(agent.settings);
    let path = resolve(&shown);
    let before = files::read(&path)?;
    let bad = |problem: &str| {
        Error::storage(format!(
            "cannot change {}: {problem}. Nothing was changed",
            short_path(&shown, &env.home)
        ))
    };
    let text = String::from_utf8(before.clone().unwrap_or_default())
        .map_err(|_| bad("it is not UTF-8 text"))?;
    let mut settings = match text.trim().is_empty() {
        true => json!({}),
        false => serde_json::from_str(&text).map_err(|e| bad(&format!("invalid JSON, {e}")))?,
    };
    let changed = match command {
        Some(command) => add_hook(&mut settings, command),
        None => remove_hooks(&mut settings),
    }
    .ok_or_else(|| bad("its hooks have an unexpected form"))?;

    let emptied = settings.as_object().is_some_and(Map::is_empty);
    let change = match (changed, before) {
        (false, _) => None,
        (true, None) => Some(Change::Create(render(&settings, &text))),
        (true, Some(before)) if emptied && !shown.is_symlink() => Some(Change::Delete(before)),
        (true, Some(before)) => Some(Change::Replace {
            after: render(&settings, &text),
            before,
        }),
    };
    Ok(Step {
        shown,
        path,
        purpose: match agent.name {
            "Codex" => "the reminder when a Codex session starts",
            _ => "the reminder when a Claude Code session starts",
        },
        change,
    })
}

/// Returns whether anything changed, or None if the settings make no sense.
fn add_hook(settings: &mut Value, command: &str) -> Option<bool> {
    let groups = settings
        .as_object_mut()?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()?
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()?;
    let mut known = groups.iter_mut().flat_map(own_hooks).peekable();
    if known.peek().is_some() {
        let mut changed = false;
        for hook in known {
            changed |= hook.get("command") != Some(&json!(command));
            hook.insert("command".into(), json!(command));
            // A text that someone chose stays.
            changed |= !hook.contains_key("statusMessage");
            hook.entry("statusMessage").or_insert_with(|| json!(LABEL));
        }
        return Some(changed);
    }
    drop(known);
    groups.push(json!({
        // Compaction is left out, so a long session is not reminded twice.
        "matcher": "startup|resume|clear",
        "hooks": [{
            "type": "command",
            "command": command,
            "timeout": 3,
            "statusMessage": LABEL,
        }],
    }));
    Some(true)
}

/// The hooks in one group that run Ravel, wherever it is.
fn own_hooks(group: &mut Value) -> impl Iterator<Item = &mut Map<String, Value>> {
    let hooks = group.get_mut("hooks").and_then(Value::as_array_mut);
    hooks
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
        .filter(|hook| hook.get("command").is_some_and(runs_ravel))
}

fn runs_ravel(command: &Value) -> bool {
    let program = command.as_str().and_then(|text| text.strip_suffix(HOOK));
    program.is_some_and(|program| {
        let program = program.trim_end_matches(['\'', '"']);
        program == "ravel" || program.ends_with("/ravel")
    })
}

/// Take out Ravel's hook and whatever is empty without it.
fn remove_hooks(settings: &mut Value) -> Option<bool> {
    let settings = settings.as_object_mut()?;
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return Some(false);
    };
    let Some(groups) = hooks.get_mut("SessionStart").and_then(Value::as_array_mut) else {
        return Some(false);
    };
    let mut changed = false;
    groups.retain_mut(|group| {
        let Some(inner) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let count = inner.len();
        inner.retain(|hook| !hook.get("command").is_some_and(runs_ravel));
        changed |= inner.len() != count;
        inner.len() == count || !inner.is_empty()
    });
    if changed && groups.is_empty() {
        // Not remove, which would change the order of what stays.
        hooks.shift_remove("SessionStart");
        if hooks.is_empty() {
            settings.shift_remove("hooks");
        }
    }
    Some(changed)
}

/// Write JSON the way the file was written: same indentation, same ending.
fn render(settings: &Value, original: &str) -> Vec<u8> {
    let indent = original
        .lines()
        .find(|line| line.starts_with([' ', '\t']) && !line.trim().is_empty())
        .map_or("  ", |line| &line[..line.len() - line.trim_start().len()]);
    let mut bytes = Vec::new();
    let format = PrettyFormatter::with_indent(indent.as_bytes());
    settings
        .serialize(&mut Serializer::with_formatter(&mut bytes, format))
        .expect("a JSON value can always be written to memory");
    if original.is_empty() || original.ends_with('\n') {
        bytes.push(b'\n');
    }
    bytes
}

/// What an agent hands to a shell to run this very program.
fn command(program: &Path) -> Result<String> {
    let program = program
        .to_str()
        .ok_or_else(|| Error::invalid(format!("{} is not valid UTF-8", program.display())))?;
    Ok(format!("{}{HOOK}", shell_quoted(program)))
}

/// Show the plan and wait for an answer, unless it was given up front.
fn confirmed(
    env: &Env,
    steps: &[Step],
    yes: bool,
    again: &str,
    stdin: &mut dyn Read,
    out: &mut dyn Write,
) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    say(out, &table(env, steps, |change| change.words().0))?;
    if !env.interactive {
        return Err(Error::invalid(format!(
            "nothing was changed, because nobody can answer here. To go ahead, run {again}"
        )));
    }
    say(out, "\nContinue? [Y/n] ")?;
    let mut answer = String::new();
    BufReader::new(stdin)
        .read_line(&mut answer)
        .map_err(|e| Error::storage(format!("cannot read stdin: {e}")))?;
    // Enter alone means yes. The end of the input is no answer at all.
    let go = !answer.is_empty() && matches!(answer.trim(), "" | "y" | "Y" | "yes");
    say(out, if go { "\n" } else { "\nNothing was changed\n" })?;
    Ok(go)
}

fn apply(env: &Env, steps: &[Step], out: &mut dyn Write) -> Result<()> {
    let width = width(env, steps);
    for step in steps {
        let Some(change) = &step.change else {
            say(out, &row(env, step, "in place", width))?;
            continue;
        };
        let parent = step.path.parent().unwrap_or(Path::new("/"));
        match change {
            Change::Create(bytes) => {
                files::create_dir(parent)?;
                files::create(&step.path, bytes)?;
            }
            Change::Replace { before, after } => files::replace(&step.path, before, after)?,
            Change::Link { target } => {
                files::create_dir(parent)?;
                symlink(target, &step.path).map_err(|e| Error::io("create", &step.path, &e))?;
            }
            Change::Delete(before) => files::remove(&step.path, before)?,
            Change::Unlink => {
                fs::remove_file(&step.path).map_err(|e| Error::io("remove", &step.path, &e))?;
            }
        }
        say(out, &row(env, step, change.words().1, width))?;
    }
    Ok(())
}

fn table(env: &Env, steps: &[Step], word: impl Fn(&Change) -> &'static str) -> String {
    let width = width(env, steps);
    let word = |step: &Step| step.change.as_ref().map_or("in place", &word);
    steps
        .iter()
        .map(|step| row(env, step, word(step), width))
        .collect()
}

fn width(env: &Env, steps: &[Step]) -> usize {
    let lengths = steps
        .iter()
        .map(|step| short_path(&step.shown, &env.home).chars().count());
    lengths.max().unwrap_or(0)
}

fn row(env: &Env, step: &Step, word: &str, width: usize) -> String {
    let path = short_path(&step.shown, &env.home);
    format!("  {word:<8}  {path:<width$}  {}\n", step.purpose)
}

/// Written at once, so a person sees each step as it happens.
fn say(out: &mut dyn Write, text: &str) -> Result<()> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| Error::storage(format!("cannot write output: {e}")))
}
