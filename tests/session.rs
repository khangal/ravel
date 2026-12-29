//! Which conversation an item came from, and reopening it.

mod common;

use common::{Output, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CLAUDE_ID: &str = "3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460";
const CODEX_ID: &str = "019b0c5e-7d21-7a3c-8f46-2e9d5b7a1c08";
const CLAUDE: (&str, &str) = ("CLAUDE_CODE_SESSION_ID", CLAUDE_ID);
const CODEX: (&str, &str) = ("CODEX_THREAD_ID", CODEX_ID);

struct Atlas {
    home: TestHome,
    dir: PathBuf,
}

impl Atlas {
    fn new() -> Self {
        let home = TestHome::new();
        let dir = home.project("atlas");
        Self { home, dir }
    }

    fn run(&self, args: &[&str], stdin: &str, vars: &[(&str, &str)]) -> Output {
        self.home.ravel_with(&self.dir, args, stdin, vars)
    }

    /// Save an item from a conversation and return its receipt.
    #[track_caller]
    fn save(&self, title: &str, vars: &[(&str, &str)]) -> Value {
        let input = json!({"title": title, "body": "Why it matters."}).to_string();
        self.run(&["capture", "--json"], &input, vars).json()
    }

    fn show(&self, item: &Value) -> Value {
        self.run(&["show", reference(item), "--json"], "", &[])
            .json()
    }

    #[track_caller]
    fn resume(&self, item: &Value) -> String {
        let out = self.run(&["resume", reference(item)], "", &[]);
        assert_eq!(out.code, 0, "{}", out.stderr);
        out.stdout
    }

    /// A conversation as Claude Code keeps it.
    fn claude_file(&self, id: &str, cwd: &Path) -> PathBuf {
        let dir = self.home.dir(".claude/projects/-some-folder");
        let path = dir.join(format!("{id}.jsonl"));
        let lines = [
            json!({"type": "summary", "summary": "hello"}),
            json!({"type": "user", "cwd": cwd, "sessionId": id}),
            json!({"type": "user", "cwd": "/moved/later", "sessionId": id}),
        ];
        fs::write(&path, lines.map(|line| line.to_string()).join("\n")).unwrap();
        path
    }

    /// A conversation as Codex keeps it.
    fn codex_file(&self, id: &str, cwd: &Path) {
        let dir = self.home.dir(".codex/sessions/2026/12/29");
        let line = json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd}});
        let name = format!("rollout-2026-12-29T21-34-00-{id}.jsonl");
        fs::write(dir.join(name), format!("{line}\n{{}}\n")).unwrap();
    }
}

fn reference(item: &Value) -> &str {
    item["ref"].as_str().unwrap()
}

#[test]
fn an_item_remembers_the_conversation_it_came_from() {
    let atlas = Atlas::new();
    for (var, expected) in [
        (CLAUDE, format!("claude {CLAUDE_ID}")),
        (CODEX, format!("codex {CODEX_ID}")),
    ] {
        let saved = atlas.save(var.0, &[var]);
        assert_eq!(saved["session"], expected);
        assert_eq!(atlas.show(&saved)["session"], expected);
    }
    let cleared = atlas.save("empty is not set", &[CLAUDE, (CODEX.0, "")]);
    assert_eq!(cleared["session"], format!("claude {CLAUDE_ID}"));
    // One agent started by the other passes both on, and either may be wrong.
    for vars in [
        &[][..],
        &[CLAUDE, CODEX],
        &[(CLAUDE.0, "")],
        &[(CLAUDE.0, "--help")],
    ] {
        let saved = atlas.save(&format!("{vars:?}"), vars);
        assert_eq!(saved["session"], Value::Null, "{vars:?}");
    }
}

#[test]
fn a_retry_from_another_conversation_is_the_same_request() {
    let atlas = Atlas::new();
    let input = r#"{"title": "x", "key": "k"}"#;
    let first = atlas.run(&["capture", "--json"], input, &[CLAUDE]).json();
    let retry = atlas.run(&["capture", "--json"], input, &[CODEX]).json();
    assert_eq!(retry["id"], first["id"]);
    assert_eq!(retry["created_new"], false);
    assert_eq!(retry["session"], first["session"], "the first one stays");
}

#[test]
fn the_conversation_can_be_set_and_cleared_later() {
    let atlas = Atlas::new();
    let item = atlas.save("x", &[]);
    let edit = |change: Value| {
        let args = ["edit", reference(&item), "--json"];
        atlas.run(&args, &change.to_string(), &[CODEX])
    };
    let session = format!("claude {CLAUDE_ID}");
    let changed = edit(json!({"session": format!(" claude  {CLAUDE_ID} ")})).json();
    assert_eq!(changed["changed"], json!(["session"]));
    assert_eq!(atlas.show(&item)["session"], session);
    edit(json!({"title": "y"})).json();
    assert_eq!(
        atlas.show(&item)["session"],
        session,
        "edits do not claim it"
    );

    for bad in [
        CLAUDE_ID,
        "claude",
        "claude --dangerously-skip-permissions",
        "gemini 3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460",
        "claude 3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460 --help",
        "",
    ] {
        edit(json!({"session": bad})).fails(2, "session");
    }
    edit(json!({"session": null})).json();
    assert_eq!(atlas.show(&item)["session"], Value::Null);
}

#[test]
fn resume_prints_the_command_when_there_is_no_terminal() {
    let atlas = Atlas::new();
    let folder = atlas.home.dir("dev/atlas/it's here");
    atlas.claude_file(CLAUDE_ID, &folder);
    atlas.codex_file(CODEX_ID, &atlas.dir);

    let out = atlas.resume(&atlas.save("one", &[CLAUDE]));
    let quoted = folder.to_str().unwrap().replace('\'', r"'\''");
    let expected = format!("cd '{quoted}' && claude --resume {CLAUDE_ID}");
    assert!(out.contains(&expected), "{expected}\nnot in\n{out}");

    let out = atlas.resume(&atlas.save("two", &[CODEX]));
    let expected = format!("cd {} && codex resume {CODEX_ID}", atlas.dir.display());
    assert!(out.contains(&expected), "{expected}\nnot in\n{out}");
}

#[test]
fn without_the_conversation_the_item_is_shown() {
    let atlas = Atlas::new();
    let elsewhere = atlas.save("from the other machine", &[CLAUDE]);
    let out = atlas.resume(&elsewhere);
    for part in [
        "not on this computer",
        reference(&elsewhere),
        "from the other machine",
        "Why it matters.",
    ] {
        assert!(out.contains(part), "{part:?} not in {out}");
    }
    assert!(!out.contains("claude --resume"), "{out}");

    let by_hand = atlas.resume(&atlas.save("typed by hand", &[]));
    assert!(
        by_hand.contains("does not say which conversation"),
        "{by_hand}"
    );
    assert!(by_hand.contains("Why it matters."), "{by_hand}");

    atlas.claude_file(CLAUDE_ID, Path::new("/gone/for/good"));
    let gone = atlas.resume(&elsewhere);
    assert!(gone.contains("/gone/for/good"), "{gone}");
    assert!(gone.contains("Why it matters."), "{gone}");

    // Conversations are never searched by a name that came from an item.
    let file = &atlas.home.item_files("atlas")[0];
    let id = file.file_stem().unwrap().to_str().unwrap().to_owned();
    let text = "---\nversion: 1\nid: \"ID\"\nkind: inbox\nstatus: open\ncreated: \"2026-12-01T00:00:00Z\"\nsession: \"claude ../../x\"\n---\n# odd\n";
    atlas
        .home
        .write_item("atlas", &id, &text.replace("ID", &id));
    let out = atlas.run(&["resume", &id], "", &[]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("cannot reopen"), "{}", out.stdout);
}

#[test]
fn agents_that_keep_their_files_elsewhere_are_found() {
    let atlas = Atlas::new();
    let saved = atlas.save("x", &[CLAUDE]);
    atlas.claude_file(CLAUDE_ID, &atlas.dir);
    let moved = atlas.home.home().join("claude-files");
    fs::rename(atlas.home.home().join(".claude"), &moved).unwrap();
    assert!(atlas.resume(&saved).contains("not on this computer"));
    let vars = [("CLAUDE_CONFIG_DIR", moved.to_str().unwrap())];
    let out = atlas.run(&["resume", reference(&saved)], "", &vars);
    assert!(out.stdout.contains("claude --resume"), "{}", out.stdout);
}

/// In a terminal the agent takes over, in the conversation's own folder.
#[test]
fn resume_opens_the_conversation_in_a_terminal() {
    let atlas = Atlas::new();
    let folder = atlas.home.dir("dev/atlas/api");
    atlas.claude_file(CLAUDE_ID, &folder);
    let saved = atlas.save("x", &[CLAUDE]);
    let bin = atlas.home.dir("bin");
    let log = atlas.home.root.join("started.txt");
    let fake = bin.join("claude");
    fs::write(
        &fake,
        format!(
            "#!/bin/sh\necho \"$PWD $*\" > '{}'\nexit 7\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();

    let ravel = atlas
        .home
        .command(&atlas.dir, &["resume", reference(&saved)]);
    let mut script = Command::new("/usr/bin/script");
    if cfg!(target_os = "macos") {
        script.args(["-q", "/dev/null"]);
        script.arg(ravel.get_program()).args(ravel.get_args());
    } else {
        let line = format!(
            "{} resume {}",
            env!("CARGO_BIN_EXE_ravel"),
            reference(&saved)
        );
        script.args(["-qec", &line, "/dev/null"]);
    }
    let out = script
        .current_dir(&atlas.dir)
        .env_clear()
        .envs(ravel.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let screen = String::from_utf8_lossy(&out.stdout);
    let started = fs::read_to_string(&log).unwrap_or_else(|_| panic!("not started: {screen}"));
    assert_eq!(
        started.trim(),
        format!("{} --resume {CLAUDE_ID}", folder.display())
    );
    assert!(screen.contains("~/dev/atlas/api"), "{screen}");
    assert_eq!(out.status.code(), Some(7), "the agent's own exit status");
}

#[test]
fn a_person_can_read_an_item() {
    let atlas = Atlas::new();
    let input = json!({
        "kind": "follow_up", "title": "Check \u{1f41f}", "next": "read the log",
        "waiting_on": "Bob", "body": "First line.\n\n- a list",
    });
    let args = ["capture", "--json"];
    let saved = atlas.run(&args, &input.to_string(), &[CLAUDE]).json();
    let name = reference(&saved);
    let out = atlas.run(&["show", name], "", &[]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "{name}  Check \u{1f41f}\n\n  \
             kind        follow_up\n  \
             status      open\n  \
             next        read the log\n  \
             waiting_on  Bob\n  \
             session     claude {CLAUDE_ID}\n\n\
             First line.\n\n- a list\n\n\
             To reopen the conversation it came from, run: ravel resume {name}\n"
        )
    );
    let id = saved["id"].as_str().unwrap();
    let path = atlas.home.items("atlas").join(format!("{id}.md"));
    let hostile = fs::read_to_string(&path)
        .unwrap()
        .replace("First", "\u{1b}[31mFirst");
    fs::write(&path, hostile).unwrap();
    assert!(
        !atlas
            .run(&["show", name], "", &[])
            .stdout
            .contains('\u{1b}')
    );
}
