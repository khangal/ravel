//! One item changed on two machines before they synced. The sync service keeps
//! both files, and a person decides which one is right.

mod common;

use common::{FIXTURE_ID, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

const REF: &str = "ATLAS-H6NW";
const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const DROPBOX: &str = "Ana's conflicted copy 2026-12-29";

fn original(home: &TestHome) -> PathBuf {
    home.items("atlas").join(format!("{FIXTURE_ID}.md"))
}

/// The fixture item plus a second version: another title, closed, no date.
fn conflict(suffix: &str) -> (TestHome, PathBuf, PathBuf) {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let text = fs::read_to_string(original(&home)).unwrap();
    let changed = text
        .replace("status: open", "status: done")
        .replace("# Review blue", "# Remove blue");
    assert_ne!(changed, text);
    let copy = home.write_item("atlas", &format!("{FIXTURE_ID}{suffix}"), &changed);
    (home, atlas, copy)
}

#[test]
fn a_second_version_does_not_block_the_project() {
    for suffix in [
        " (Ana's conflicted copy 2026-12-29)",
        " (Ana's conflicted copy 2026-12-29 (1))",
        " 2",
        " (1)",
        ".sync-conflict-20261229-183600-ABCDEFG",
        "-Anas-MacBook",
    ] {
        let (home, atlas, _) = conflict(suffix);
        for args in [
            &["context", "--json"][..],
            &["list", "--json"],
            &["review", "--all", "--json"],
        ] {
            let out = home.ravel_at(NOW, &atlas, args);
            let items = out.json()["items"].clone();
            assert_eq!(items.as_array().unwrap().len(), 1, "{suffix} {args:?}");
            assert_eq!(items[0]["ref"], REF);
            assert!(
                out.stderr.contains(&format!("ravel resolve {REF}")),
                "{suffix} {args:?} {}",
                out.stderr
            );
        }
        let shown = home.ravel(&atlas, &["show", REF, "--json"], "");
        assert_eq!(shown.json()["status"], "open");
        assert!(
            shown.stderr.contains("more than one version"),
            "{}",
            shown.stderr
        );
    }
}

#[test]
fn both_versions_are_shown_with_what_differs() {
    let (home, atlas, copy) = conflict(&format!(" ({DROPBOX})"));
    let before = fs::read(&copy).unwrap();
    let out = home.ravel(&atlas, &["resolve", REF, "--json"], "").json();
    assert_eq!(out["ref"], REF);
    assert_eq!(out["project"], "atlas");
    assert_eq!(out["differs"], json!(["title", "status"]));
    let versions = out["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["version"], 1);
    assert_eq!(versions[0]["status"], "open");
    assert_eq!(versions[0]["file"], format!("{FIXTURE_ID}.md"));
    assert_eq!(versions[1]["version"], 2);
    assert_eq!(versions[1]["status"], "done");
    assert_eq!(
        versions[1]["title"],
        "Remove blue deployment before removal"
    );
    assert_eq!(versions[1]["problem"], Value::Null);

    let text = home.ravel(&atlas, &["resolve", REF], "").stdout;
    for part in [
        "ATLAS-H6NW has 2 versions",
        "Version 1",
        DROPBOX,
        "Review blue deployment before removal",
        "Remove blue deployment before removal",
        "ravel resolve ATLAS-H6NW --keep 2",
    ] {
        assert!(text.contains(part), "{part:?} not in {text}");
    }
    assert!(!text.contains("review_on"), "only what differs: {text}");
    assert_eq!(fs::read(&copy).unwrap(), before, "looking changes nothing");
}

#[test]
fn keeping_a_version_removes_the_others_and_returns_their_text() {
    for keep in ["1", "2"] {
        let (home, atlas, copy) = conflict(&format!(" ({DROPBOX})"));
        let texts = [
            fs::read_to_string(original(&home)).unwrap(),
            fs::read_to_string(&copy).unwrap(),
        ];
        let (kept, dropped) = match keep {
            "1" => (&texts[0], &texts[1]),
            _ => (&texts[1], &texts[0]),
        };
        let out = home.ravel(&atlas, &["resolve", REF, "--keep", keep, "--json"], "");
        assert_eq!(out.stderr, "", "the conflict is gone");
        let out = out.json();
        assert_eq!(out["ref"], REF);
        assert_eq!(out["kept"], keep.parse::<u32>().unwrap());
        assert_eq!(out["dropped"][0]["text"], *dropped);
        assert_eq!(out["dropped"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read_to_string(original(&home)).unwrap(), *kept);
        assert!(!copy.exists());

        let after = home.ravel(&atlas, &["resolve", REF], "");
        assert!(after.stdout.contains("one version"), "{}", after.stdout);
        assert_eq!(home.ravel(&atlas, &["list"], "").stderr, "");
    }
}

#[test]
fn a_person_sees_what_was_dropped() {
    let (home, atlas, _) = conflict(" 2");
    let out = home.ravel(&atlas, &["resolve", REF, "--keep", "2"], "");
    assert!(
        out.stdout.contains("Kept version 2 of ATLAS-H6NW"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("# Review blue deployment"),
        "{}",
        out.stdout
    );
}

#[test]
fn a_version_that_does_not_exist_or_cannot_be_read_is_never_kept() {
    let (home, atlas, copy) = conflict(" 2");
    for keep in ["0", "3", "x"] {
        home.ravel(&atlas, &["resolve", REF, "--keep", keep, "--json"], "")
            .fails(2, "");
    }
    fs::write(&copy, "broken").unwrap();
    let before = fs::read(original(&home)).unwrap();
    home.ravel(&atlas, &["resolve", REF, "--keep", "2", "--json"], "")
        .fails(1, "missing front matter");
    assert_eq!(fs::read(original(&home)).unwrap(), before);
    let out = home.ravel(&atlas, &["resolve", REF, "--json"], "").json();
    let problem = out["versions"][1]["problem"].as_str().unwrap();
    assert!(problem.contains("missing front matter"), "{problem}");
    let text = home.ravel(&atlas, &["resolve", REF], "").stdout;
    assert!(text.contains("missing front matter"), "{text}");
    assert_eq!(fs::read(&copy).unwrap(), b"broken");
}

#[test]
fn a_good_version_can_replace_a_broken_one() {
    let (home, atlas, copy) = conflict(" 2");
    fs::write(original(&home), "broken").unwrap();
    home.ravel(&atlas, &["list"], "")
        .fails(1, "missing front matter");
    let out = home
        .ravel(&atlas, &["resolve", REF, "--keep", "2", "--json"], "")
        .json();
    assert_eq!(out["dropped"][0]["text"], "broken");
    assert!(!copy.exists());
    assert_eq!(home.ravel(&atlas, &["list"], "").code, 0);
}

#[test]
fn a_copy_without_its_item_is_still_reported() {
    let (home, atlas, _) = conflict(" 2");
    fs::remove_file(original(&home)).unwrap();
    home.ravel(&atlas, &["context", "--json"], "")
        .fails(1, &format!("{FIXTURE_ID} 2.md"));
}

#[test]
fn an_item_with_one_version_needs_nothing() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let before = fs::read(original(&home)).unwrap();
    let out = home.ravel(&atlas, &["resolve", REF, "--json"], "").json();
    assert_eq!(out["versions"].as_array().unwrap().len(), 1);
    assert_eq!(out["differs"], json!([]));
    let kept = home
        .ravel(&atlas, &["resolve", REF, "--keep", "1", "--json"], "")
        .json();
    assert_eq!(kept["dropped"], json!([]));
    assert_eq!(fs::read(original(&home)).unwrap(), before);
}

#[test]
fn the_hook_mentions_a_conflict_in_fixed_text() {
    let (home, atlas, copy) = conflict(&format!(" ({DROPBOX})"));
    let event = json!({"hook_event_name": "SessionStart", "cwd": atlas}).to_string();
    let hook = |home: &TestHome| {
        home.ravel(&atlas, &["hook", "session-start"], &event)
            .json()["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    // Version 1 is closed and version 2 is open, so nothing counts as due.
    let text = fs::read_to_string(&copy).unwrap();
    fs::write(&copy, fs::read_to_string(original(&home)).unwrap()).unwrap();
    fs::write(original(&home), text).unwrap();
    let said = hook(&home);
    assert!(said.contains("more than one version"), "{said}");
    assert!(!said.contains("pending"), "{said}");
    for stored in ["Ana", "blue", FIXTURE_ID, REF] {
        assert!(!said.contains(stored), "{stored} in {said}");
    }
    fs::remove_file(&copy).unwrap();
    assert_eq!(hook(&home), "");
}

#[test]
fn stored_text_cannot_control_the_terminal() {
    let (home, atlas, copy) = conflict(" \u{1b}[2J");
    let text = fs::read_to_string(&copy).unwrap();
    fs::write(&copy, format!("{text}\nbody \u{1b}[31mred\n")).unwrap();
    for args in [&["resolve", REF][..], &["resolve", REF, "--keep", "1"]] {
        let out = home.ravel(&atlas, args, "");
        assert_eq!(out.code, 0, "{}", out.stderr);
        assert!(!out.stdout.contains('\u{1b}'), "{:?}", out.stdout);
        assert!(!out.stderr.contains('\u{1b}'), "{:?}", out.stderr);
    }
}
