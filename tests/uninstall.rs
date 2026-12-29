//! uninstall.sh, run the way the README says: piped into sh.

mod common;

use common::{Output, TestHome};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!("../uninstall.sh");

/// A home where Ravel was installed into `dir` and then set up.
fn installed(dir: &str) -> (TestHome, PathBuf) {
    let home = TestHome::new();
    home.dir(".claude");
    home.dir(".codex");
    let program = home.dir(dir).join("ravel");
    fs::copy(env!("CARGO_BIN_EXE_ravel"), &program).unwrap();
    let out = run(
        &home,
        program.to_str().unwrap(),
        &["setup", "--yes"],
        "",
        &[],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    (home, program)
}

fn run(
    home: &TestHome,
    program: &str,
    args: &[&str],
    stdin: &str,
    vars: &[(&str, &Path)],
) -> Output {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(home.home())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home.home())
        .env("XDG_CONFIG_HOME", home.root.join("config"))
        .env("XDG_DATA_HOME", home.root.join("data"))
        .envs(vars.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    Output {
        code: out.status.code().unwrap(),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn uninstall(home: &TestHome, vars: &[(&str, &Path)]) -> Output {
    run(home, "sh", &[], SCRIPT, vars)
}

#[test]
fn it_takes_ravel_out_and_leaves_the_items() {
    let (home, program) = installed(".local/bin");
    let atlas = home.project("atlas");
    let settings = home.home().join(".claude/settings.json");
    let mut mine: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    mine["model"] = "opus".into();
    fs::write(&settings, mine.to_string()).unwrap();
    home.ravel(&atlas, &["task", "Rotate the log"], "");
    let dropbox = home.dir("Dropbox").join("ravel");
    let moved = home.ravel(&atlas, &["store", dropbox.to_str().unwrap()], "");
    assert_eq!(moved.code, 0, "{}", moved.stderr);

    let out = uninstall(&home, &[]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!program.exists());
    assert!(!home.home().join(".agents/skills/ravel").exists());
    assert!(!home.home().join(".claude/skills/ravel").is_symlink());
    let left = fs::read_to_string(&settings).unwrap();
    assert!(!left.contains("ravel") && left.contains("opus"), "{left}");
    for line in [
        "Removed ~/.local/bin/ravel\n",
        "Your tasks and ideas are still in ~/Dropbox/ravel\n",
        "An older copy is in ",
        "Your linked projects are still in ",
    ] {
        assert!(out.stdout.contains(line), "{line:?} not in {}", out.stdout);
    }

    // Installed again, it carries on where it was.
    let listed = home.ravel(&atlas, &["tasks"], "").stdout;
    assert!(listed.contains("Rotate the log"), "{listed}");
}

#[test]
fn it_finds_another_folder_when_told() {
    let (home, program) = installed("tools");
    let dir = program.parent().unwrap();
    let out = uninstall(&home, &[]);
    out.fails(1, "there is no ravel in ~/.local/bin");
    assert!(program.exists());

    let out = uninstall(&home, &[("RAVEL_INSTALL_DIR", dir)]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!program.exists());
}

#[test]
fn it_names_the_folder_of_a_ravel_that_is_elsewhere() {
    let (home, program) = installed("tools");
    let path = format!("{}:/usr/bin:/bin", program.parent().unwrap().display());
    uninstall(&home, &[("PATH", Path::new(&path))])
        .fails(1, "ravel is in ~/tools, so set RAVEL_INSTALL_DIR");
    assert!(program.exists());

    let cargo = home.dir(".cargo/bin");
    fs::copy(&program, cargo.join("ravel")).unwrap();
    let path = format!("{}:/usr/bin:/bin", cargo.display());
    uninstall(&home, &[("PATH", Path::new(&path))]).fails(1, "cargo uninstall ravel");
}

#[test]
fn it_keeps_the_program_when_the_agents_still_need_it() {
    let (home, program) = installed(".local/bin");
    let settings = home.home().join(".claude/settings.json");
    fs::write(&settings, "{ not json").unwrap();
    let out = uninstall(&home, &[]);
    assert_eq!(out.code, 1);
    assert!(
        out.stderr.contains("ravel is still installed"),
        "{}",
        out.stderr
    );
    assert!(program.exists());
    assert!(home.home().join(".agents/skills/ravel/SKILL.md").exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), "{ not json");
}

#[test]
fn it_does_not_delete_another_program_of_that_name() {
    let home = TestHome::new();
    let program = home.dir(".local/bin").join("ravel");
    fs::write(&program, "#!/bin/sh\necho a composer\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    uninstall(&home, &[]).fails(1, "does not answer like ravel");
    assert!(program.exists());
}
