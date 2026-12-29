//! Connecting Ravel to the coding agents on a machine, and undoing it.

mod common;

use common::{BLUE, Output, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

const SKILL: &str = ".agents/skills/ravel/SKILL.md";
const LINK: &str = ".claude/skills/ravel";
const CLAUDE: &str = ".claude/settings.json";
const CODEX: &str = ".codex/hooks.json";

/// Every file and link below a directory, with its content or target.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_symlink() {
            let target = fs::read_link(&path).unwrap();
            found.push((path, target.into_os_string().into_encoded_bytes()));
        } else if path.is_dir() {
            found.extend(snapshot(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

/// A home where both agents have been used.
fn both() -> TestHome {
    let home = TestHome::new();
    home.dir(".claude");
    home.dir(".codex");
    home
}

fn setup(home: &TestHome, args: &[&str]) -> Output {
    let args: Vec<_> = ["setup"].into_iter().chain(args.iter().copied()).collect();
    home.ravel(&home.home(), &args, "")
}

fn read(home: &TestHome, path: &str) -> String {
    fs::read_to_string(home.home().join(path)).unwrap()
}

fn parsed(home: &TestHome, path: &str) -> Value {
    serde_json::from_str(&read(home, path)).unwrap()
}

fn group(command: &str) -> Value {
    json!({
        "matcher": "startup|resume|clear",
        "hooks": [{
            "type": "command",
            "command": command,
            "timeout": 3,
            "statusMessage": "Checking Ravel for due items",
        }],
    })
}

fn own_command() -> String {
    format!("{} hook session-start", env!("CARGO_BIN_EXE_ravel"))
}

#[test]
fn it_installs_the_skill_and_the_reminder_and_says_where() {
    let home = both();
    let out = setup(&home, &["--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    for path in [SKILL, LINK, CLAUDE, CODEX] {
        assert!(out.stdout.contains(&format!("~/{path}")), "{}", out.stdout);
    }
    assert!(out.stdout.contains("/hooks"), "Codex has to trust it first");

    let skill = include_str!("../integrations/skill/SKILL.md");
    assert_eq!(read(&home, SKILL), skill);
    assert_eq!(read(&home, &format!("{LINK}/SKILL.md")), skill);
    assert!(home.home().join(LINK).is_symlink());
    let expected = json!({"hooks": {"SessionStart": [group(&own_command())]}});
    assert_eq!(parsed(&home, CLAUDE), expected);
    assert_eq!(parsed(&home, CODEX), expected);

    let before = snapshot(&home.home());
    let again = setup(&home, &["--yes"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert!(again.stdout.contains("already"), "{}", again.stdout);
    assert!(again.stdout.contains(&format!("~/{SKILL}")));
    assert_eq!(snapshot(&home.home()), before);
}

#[test]
fn only_agents_on_this_machine_are_set_up() {
    let home = TestHome::new();
    setup(&home, &["--yes"]).fails(2, "neither Claude Code nor Codex");
    assert!(snapshot(&home.home()).is_empty());

    home.dir(".codex");
    let out = setup(&home, &["--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(home.home().join(SKILL).exists());
    assert!(!home.home().join(".claude").exists());

    let home = TestHome::new();
    home.dir(".claude");
    let out = setup(&home, &["--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!home.home().join(".codex").exists());
    assert!(!out.stdout.contains("Codex"), "{}", out.stdout);
}

#[test]
fn other_settings_stay_as_they_are() {
    let home = both();
    let dotfiles = home.dir("dotfiles");
    let before = r#"{
    "model": "opus",
    "hooks": {
        "SessionStart": [
            {
                "hooks": [
                    {
                        "type": "command",
                        "command": "echo \"héllo\" && other hook session-start"
                    }
                ]
            }
        ],
        "Stop": []
    },
    "aNumber": 12345678901234567890,
    "zeta": null
}
"#;
    fs::write(dotfiles.join("settings.json"), before).unwrap();
    symlink(dotfiles.join("settings.json"), home.home().join(CLAUDE)).unwrap();
    let out = setup(&home, &["--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);

    assert!(
        home.home().join(CLAUDE).is_symlink(),
        "a dotfiles link stays"
    );
    let after = read(&home, CLAUDE);
    let kept: Vec<_> = before.lines().collect();
    let mut rest = kept.iter().peekable();
    for line in after.lines() {
        if rest
            .peek()
            .is_some_and(|next| next.trim_end_matches(',') == line.trim_end_matches(','))
        {
            rest.next();
        }
    }
    assert_eq!(rest.next(), None, "a line was lost or moved:\n{after}");
    let groups = &parsed(&home, CLAUDE)["hooks"]["SessionStart"];
    assert_eq!(groups[1], group(&own_command()));

    assert_eq!(setup(&home, &["--remove", "--yes"]).code, 0);
    assert_eq!(read(&home, CLAUDE), before);
}

#[test]
fn a_reminder_added_by_hand_is_not_doubled() {
    let home = both();
    let settings = |group: Value| json!({"hooks": {"SessionStart": [group]}}).to_string();
    let mut old = group("/old/place/ravel hook session-start");
    let hook = old["hooks"][0].as_object_mut().unwrap();
    hook.remove("statusMessage");
    fs::write(home.home().join(CLAUDE), settings(old.clone())).unwrap();
    // Version 0.7.0 gave it no name, and Codex lists it as unnamed.
    old["hooks"][0]["command"] = json!(own_command());
    fs::write(home.home().join(CODEX), settings(old)).unwrap();
    let out = setup(&home, &["--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        parsed(&home, CLAUDE),
        json!({"hooks": {"SessionStart": [group(&own_command())]}}),
        "it now points at this binary"
    );
    assert_eq!(parsed(&home, CODEX), parsed(&home, CLAUDE));

    let mut named = group(&own_command());
    named["hooks"][0]["statusMessage"] = json!("my own words");
    fs::write(home.home().join(CLAUDE), settings(named.clone())).unwrap();
    assert_eq!(setup(&home, &["--yes"]).code, 0);
    assert_eq!(parsed(&home, CLAUDE)["hooks"]["SessionStart"][0], named);
}

#[test]
fn removing_undoes_everything() {
    let home = both();
    fs::write(home.home().join(CLAUDE), "{\n  \"model\": \"opus\"\n}\n").unwrap();
    let before = snapshot(&home.home());
    assert_eq!(setup(&home, &["--yes"]).code, 0);
    assert_ne!(snapshot(&home.home()), before);

    let out = setup(&home, &["--remove", "--yes"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    for path in [SKILL, LINK, CLAUDE, CODEX] {
        assert!(out.stdout.contains(&format!("~/{path}")), "{}", out.stdout);
    }
    assert_eq!(snapshot(&home.home()), before);
    assert!(!home.home().join(".agents/skills/ravel").exists());

    let again = setup(&home, &["--remove", "--yes"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert!(
        again.stdout.contains("nothing to remove"),
        "{}",
        again.stdout
    );
}

#[test]
fn nothing_happens_without_a_yes() {
    let home = both();
    let before = snapshot(&home.home());
    // An agent or a script cannot answer, so it has to say yes up front.
    let out = setup(&home, &[]);
    assert_eq!(out.code, 2);
    assert!(out.stdout.contains(&format!("~/{SKILL}")), "{}", out.stdout);
    assert!(out.stderr.contains("ravel setup --yes"), "{}", out.stderr);
    assert_eq!(snapshot(&home.home()), before);

    let answer = |text: &str| home.ravel_answering(text, &["setup"]);
    for no in ["n\n", "no\n", "what\n", ""] {
        let out = answer(no);
        assert_eq!(out.code, 0, "{no:?} {}", out.stderr);
        assert!(out.stdout.contains("Nothing was changed"), "{no:?}");
        assert_eq!(snapshot(&home.home()), before, "{no:?}");
    }
    let out = answer("\n");
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("Continue? [Y/n]"), "{}", out.stdout);
    assert!(home.home().join(SKILL).exists());
}

#[test]
fn what_ravel_did_not_install_is_never_replaced() {
    type Prepare = fn(&TestHome);
    let cases: [(Prepare, i32, &str); 6] = [
        (
            |home| {
                home.dir(".agents/skills/ravel");
                fs::write(home.home().join(SKILL), "my own notes").unwrap();
            },
            2,
            SKILL,
        ),
        (
            |home| {
                home.dir(LINK);
                fs::write(home.home().join(LINK).join("SKILL.md"), "mine").unwrap();
            },
            2,
            LINK,
        ),
        (
            |home| {
                home.dir(".claude/skills");
                symlink("/somewhere/else", home.home().join(LINK)).unwrap();
            },
            2,
            LINK,
        ),
        (
            |home| fs::write(home.home().join(CLAUDE), "{ // comment\n}").unwrap(),
            1,
            CLAUDE,
        ),
        (
            |home| fs::write(home.home().join(CODEX), "[]").unwrap(),
            1,
            CODEX,
        ),
        (
            |home| {
                fs::write(
                    home.home().join(CODEX),
                    r#"{"hooks": {"SessionStart": {}}}"#,
                )
                .unwrap()
            },
            1,
            CODEX,
        ),
    ];
    for (prepare, code, path) in cases {
        let home = both();
        prepare(&home);
        let before = snapshot(&home.home());
        let out = setup(&home, &["--yes"]);
        assert_eq!(out.code, code, "{path}: {}", out.stderr);
        assert!(out.stderr.contains(&format!("~/{path}")), "{}", out.stderr);
        assert_eq!(snapshot(&home.home()), before, "{path}");
    }
}

#[test]
fn an_update_refreshes_only_an_installed_skill() {
    let home = both();
    let out = setup(&home, &["--refresh"]);
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);
    assert!(snapshot(&home.home()).is_empty());

    setup(&home, &["--yes"]);
    let current = read(&home, SKILL);
    fs::write(
        home.home().join(SKILL),
        current.replace("# Ravel", "# Older"),
    )
    .unwrap();
    fs::write(home.home().join(CLAUDE), "{}").unwrap();
    let out = setup(&home, &["--refresh"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains(&format!("~/{SKILL}")), "{}", out.stdout);
    assert_eq!(read(&home, SKILL), current);
    assert_eq!(
        read(&home, CLAUDE),
        "{}",
        "a removed reminder stays removed"
    );
    assert_eq!(setup(&home, &["--refresh"]).stdout, "");
}

#[test]
fn agents_can_keep_their_settings_elsewhere() {
    let home = TestHome::new();
    let claude = home.dir("conf/claude");
    let codex = home.dir("conf/codex");
    let out = home
        .command(&home.home(), &["setup", "--yes"])
        .env("CLAUDE_CONFIG_DIR", &claude)
        .env("CODEX_HOME", &codex)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(claude.join("skills/ravel/SKILL.md").exists());
    assert!(claude.join("settings.json").exists());
    assert!(codex.join("hooks.json").exists());
    assert!(!home.home().join(".claude").exists());
}

#[test]
fn one_skills_folder_for_both_agents_needs_no_link() {
    let home = both();
    let shared = home.dir(".agents/skills");
    symlink(&shared, home.home().join(".claude/skills")).unwrap();
    for _ in 0..2 {
        let out = setup(&home, &["--yes"]);
        assert_eq!(out.code, 0, "{}", out.stderr);
    }
    assert!(!shared.join("ravel").is_symlink());
    assert!(home.home().join(LINK).join("SKILL.md").exists());
    assert_eq!(setup(&home, &["--remove", "--yes"]).code, 0);
    assert!(!home.home().join(LINK).exists());
}

/// Clients hand the command to a shell and the event to its stdin.
#[test]
fn the_installed_reminder_runs_even_from_a_folder_with_a_space() {
    let home = both();
    let atlas = home.project("atlas");
    let due = BLUE.replace("2026-12-30", "2020-01-01");
    home.ravel(&atlas, &["capture", "--json"], &due).json();
    let program = home.dir("my 'own' tools").join("ravel");
    fs::copy(env!("CARGO_BIN_EXE_ravel"), &program).unwrap();
    let env: Vec<_> = home
        .command(&atlas, &[])
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_owned(), v?.to_owned())))
        .collect();
    let out = Command::new(&program)
        .args(["setup", "--yes"])
        .env_clear()
        .envs(env.clone())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let settings = parsed(&home, CLAUDE);
    let command = &settings["hooks"]["SessionStart"][0]["hooks"][0]["command"];
    let event = home.root.join("event.json");
    let input = json!({"hook_event_name": "SessionStart", "cwd": atlas, "source": "startup"});
    fs::write(&event, input.to_string()).unwrap();
    let out = Command::new("sh")
        .args(["-c", command.as_str().unwrap()])
        .env_clear()
        .envs(env)
        .stdin(fs::File::open(event).unwrap())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("Ravel has 1 pending item"),
        "{command} {text}"
    );
}

#[test]
fn the_skill_is_only_for_requests_that_name_ravel() {
    let skill = include_str!("../integrations/skill/SKILL.md");
    let front = skill.split("---\n").nth(1).unwrap();
    let field = |name: &str| {
        let line = front.lines().find_map(|line| line.strip_prefix(name));
        line.unwrap().trim().to_owned()
    };
    assert_eq!(field("name:"), "ravel");
    let description = field("description:");
    // Agents cut off a longer one in their list of skills.
    assert!(description.chars().count() <= 1024);
    assert!(!description.contains(": "), "it would not be plain YAML");
    assert!(description.contains("does not name Ravel is not a request"));
}
