//! Choosing where the items live with `ravel store`, so a service such as
//! Dropbox can carry them between machines.

mod common;

use common::{BLUE, FIXTURE_ID, TestHome};
use serde_json::json;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

const OTHER_ID: &str = "019b1234-bbbb-7000-8000-123456789abd";

/// Every file below a directory with its content.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => pending.push(path),
                false => files.push((path.clone(), fs::read(&path).unwrap())),
            }
        }
    }
    files.sort();
    files
}

fn config(home: &TestHome) -> String {
    fs::read_to_string(home.config().join("config.toml")).unwrap_or_default()
}

/// Like Dropbox on macOS, where ~/Dropbox links to the real folder.
fn dropbox(home: &TestHome, shared: &Path) {
    symlink(shared, home.home().join("Dropbox")).unwrap();
}

#[test]
fn choosing_a_folder_copies_the_items_and_switches_to_it() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let folder = home.dir("Dropbox").join("ravel");
    let before = snapshot(&home.data());

    let out = home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "");
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("~/Dropbox/ravel"), "{}", out.stdout);
    assert!(out.stdout.contains("Copied 1 item"), "{}", out.stdout);

    assert_eq!(
        fs::read(folder.join(format!("projects/atlas/items/{FIXTURE_ID}.md"))).unwrap(),
        fs::read(home.items("atlas").join(format!("{FIXTURE_ID}.md"))).unwrap(),
    );
    let id = home
        .ravel(&atlas, &["capture", "--json"], r#"{"title": "new"}"#)
        .json()["id"]
        .clone();
    let name = format!("projects/atlas/items/{}.md", id.as_str().unwrap());
    assert!(folder.join(name).exists());
    home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
        .json();
    assert_eq!(snapshot(&home.data()), before, "the old folder is a backup");
    assert!(config(&home).contains("[projects.atlas]"));

    let shown = home.ravel(&atlas, &["store"], "");
    assert_eq!(shown.stdout, "~/Dropbox/ravel\n");
}

#[test]
fn a_second_machine_joins_the_folder_and_brings_its_own_items() {
    let (first, second) = (TestHome::with_fixtures(), TestHome::new());
    let shared = first.dir("CloudStorage/Dropbox");
    dropbox(&first, &shared);
    dropbox(&second, &shared);
    let one = first.home().join("dev/atlas");
    let two = second.project("atlas");
    second.project("only-here");
    let own = second
        .ravel(&two, &["capture", "--json"], r#"{"title": "from two"}"#)
        .json()["ref"]
        .clone();

    for (home, dir) in [(&first, &one), (&second, &two)] {
        let out = home.ravel(dir, &["store", "~/Dropbox/ravel"], "");
        assert_eq!(out.code, 0, "{}", out.stderr);
        assert_eq!(
            out.stdout.contains("already had projects"),
            home.root == second.root,
            "{}",
            out.stdout
        );
    }
    let list = |home: &TestHome, dir: &Path| home.ravel(dir, &["list", "--json"], "").json();
    assert_eq!(list(&first, &one), list(&second, &two));
    assert_eq!(
        list(&first, &one)["items"].as_array().unwrap().len(),
        2,
        "one item from each machine"
    );
    let projects = first.ravel(&one, &["projects", "--json"], "").json();
    assert_eq!(projects["projects"][1]["project"], "only-here");

    first
        .ravel(&one, &["done", own.as_str().unwrap(), "--json"], "")
        .json();
    assert_eq!(list(&second, &two)["items"].as_array().unwrap().len(), 1);
}

#[test]
fn a_missing_folder_is_never_an_empty_list() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let folder = home.dir("Dropbox").join("ravel");
    assert_eq!(
        home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "").code,
        0
    );
    fs::rename(&folder, home.home().join("away")).unwrap();

    for args in [
        &["context", "--json"][..],
        &["context", "--json", "-p", "atlas"],
        &["list"],
        &["projects"],
        &["review", "--all"],
        &["show", "ATLAS-H6NW", "--json"],
        &["store"],
        &["init", "atlas"],
    ] {
        home.ravel(&atlas, args, "")
            .fails(1, "~/Dropbox/ravel is missing");
    }
    home.ravel(&atlas, &["capture", "--json"], BLUE)
        .fails(1, "is missing");
    assert!(!folder.exists(), "nothing starts a new empty store");

    let event = json!({"hook_event_name": "SessionStart", "cwd": atlas}).to_string();
    let hook = home.ravel(&atlas, &["hook", "session-start"], &event);
    let text = hook.json()["hookSpecificOutput"]["additionalContext"].to_string();
    assert!(text.contains("could not read"), "{text}");
}

#[test]
fn a_missing_folder_can_be_found_again_but_not_replaced_by_an_empty_one() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let folder = home.dir("Dropbox").join("ravel");
    home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "");
    fs::rename(&folder, home.dir("Dropbox").join("moved")).unwrap();

    home.ravel(&atlas, &["store", "~/Dropbox/new"], "")
        .fails(1, "~/Dropbox/ravel is missing");
    assert!(!home.home().join("Dropbox/new").exists());
    home.dir("Dropbox/empty/projects");
    home.ravel(&atlas, &["store", "~/Dropbox/empty"], "")
        .fails(1, "~/Dropbox/ravel is missing");

    let out = home.ravel(&atlas, &["store", "~/Dropbox/moved"], "");
    assert_eq!(out.code, 0, "{}", out.stderr);
    home.ravel(&atlas, &["show", FIXTURE_ID, "--json"], "")
        .json();
}

#[test]
fn unsuitable_folders_are_refused_and_nothing_changes() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    fs::write(home.dir("Dropbox").join("holiday.jpg"), "x").unwrap();
    fs::write(home.home().join("file"), "x").unwrap();
    // Someone's own folder that happens to be called projects.
    home.dir("Code/projects/website");
    home.dir("Work/projects");
    fs::write(home.dir("Work").join("plan.txt"), "x").unwrap();
    // A store that Dropbox has only partly downloaded.
    home.dir("partial/projects/atlas/items");
    let (before, files) = (config(&home), snapshot(&home.root));

    let inside_store = home.data().join("inner");
    for (folder, code, message) in [
        ("~/Dropbox", 2, "already holds other files"),
        ("~/Dropbx/ravel", 2, "does not exist"),
        ("~/file", 2, "not a folder"),
        ("~/dev/atlas/tasks", 2, "project atlas"),
        ("~", 2, "project atlas"),
        (
            inside_store.to_str().unwrap(),
            2,
            "overlaps the current store",
        ),
        (
            home.root.join("data").to_str().unwrap(),
            2,
            "overlaps the current store",
        ),
        ("~/Work", 2, "already holds other files"),
        ("~/Code", 1, "website is not a complete Ravel project"),
        ("~/partial", 1, "atlas is not a complete Ravel project"),
        ("", 2, "[FOLDER]"),
    ] {
        home.ravel(&atlas, &["store", folder], "")
            .fails(code, message);
    }
    assert_eq!(config(&home), before);
    let mut after = snapshot(&home.root);
    after.retain(|(path, _)| !path.ends_with("ravel.lock"));
    assert_eq!(after, files);
}

#[test]
fn items_that_differ_are_named_and_neither_is_overwritten() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    home.dir("Dropbox");
    assert_eq!(home.ravel(&atlas, &["store", "~/Dropbox/a"], "").code, 0);
    home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
        .json();
    home.ravel(&atlas, &["capture", "--json"], r#"{"title": "new"}"#)
        .json();
    let (before, files) = (config(&home), snapshot(&home.root));

    // The old folder still has the item as it was before.
    let old = home.data();
    let out = home.ravel(&atlas, &["store", old.to_str().unwrap()], "");
    out.fails(1, "ATLAS-H6NW");
    assert!(out.stderr.contains("Nothing was changed"), "{}", out.stderr);
    assert_eq!(config(&home), before);
    assert_eq!(snapshot(&home.root), files, "not even the new item");
}

#[test]
fn a_copy_that_stopped_halfway_can_be_repeated() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let other = fs::read_to_string(home.items("atlas").join(format!("{FIXTURE_ID}.md")))
        .unwrap()
        .replace(FIXTURE_ID, OTHER_ID);
    home.write_item("atlas", OTHER_ID, &other);
    let items = home.dir("Dropbox/ravel/projects/atlas/items");
    let project = home.data().join("projects/atlas/project.toml");
    fs::copy(project, items.join("../project.toml")).unwrap();
    fs::write(items.join(format!("{OTHER_ID}.md")), other).unwrap();

    let out = home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "");
    assert!(
        out.stdout.contains("Copied 1 item, 1 was already there"),
        "{} {}",
        out.stdout,
        out.stderr
    );
    let saved = config(&home);
    let again = home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "");
    assert!(
        again.stdout.starts_with("Already using"),
        "{}",
        again.stdout
    );
    assert_eq!(config(&home), saved);
}

#[test]
fn nothing_the_user_wrote_is_left_behind_silently() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    home.dir("Dropbox");
    let items = home.items("atlas");
    for (name, text) in [
        ("notes.md", "broken"),
        ("backup.txt", "mine"),
        (".DS_Store", "junk"),
    ] {
        fs::write(items.join(name), text).unwrap();
    }
    fs::write(items.join(format!("{OTHER_ID} 2.md")), "a copy").unwrap();
    assert_eq!(
        home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "").code,
        0
    );
    let copied = home.home().join("Dropbox/ravel/projects/atlas/items");
    assert_eq!(fs::read(copied.join("notes.md")).unwrap(), b"broken");
    assert_eq!(fs::read(copied.join("backup.txt")).unwrap(), b"mine");
    assert!(copied.join(format!("{OTHER_ID} 2.md")).exists());
    assert!(!copied.join(".DS_Store").exists());

    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    home.dir("Dropbox");
    symlink(home.dir("outside"), home.items("atlas").join("link")).unwrap();
    home.ravel(&atlas, &["store", "~/Dropbox/ravel"], "")
        .fails(1, "not a regular file");
    assert!(!home.home().join("Dropbox/ravel").exists());
}

#[test]
fn a_new_user_can_choose_the_folder_first() {
    let home = TestHome::new();
    let synced = home.dir("Dropbox");
    let out = home.ravel(&synced, &["store", "ravel"], "");
    assert_eq!(
        out.code, 0,
        "a path from the current directory: {}",
        out.stderr
    );
    assert!(!home.data().exists());
    let atlas = home.project("atlas");
    home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    assert!(!home.data().exists());
    assert_eq!(
        fs::read_dir(synced.join("ravel/projects/atlas/items"))
            .unwrap()
            .count(),
        1
    );
    home.ravel(&synced.join("ravel/projects"), &["init", "store"], "")
        .fails(2, "overlaps the data store");
}

#[test]
fn a_store_setting_must_be_usable() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    for (line, message) in [
        ("store = 1", "store must be a string"),
        ("store = \"Dropbox/ravel\"", "must be absolute"),
    ] {
        fs::write(
            home.config().join("config.toml"),
            format!("version = 1\n{line}\n"),
        )
        .unwrap();
        home.ravel(&atlas, &["projects"], "").fails(1, message);
    }
}
