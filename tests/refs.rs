//! Short references such as ATLAS-K7Q2, used in place of a full item ID.

mod common;

use common::{BLUE, FIXTURE_ID, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
/// The reference of the item in fixtures/, fixed by its ID.
const FIXTURE_REF: &str = "ATLAS-H6NW";
/// Same project, same last 20 bits as the fixture, different item.
const TWIN_ID: &str = "019b1234-bbbb-7000-8000-123456789abc";

fn atlas() -> (TestHome, PathBuf) {
    let home = TestHome::with_fixtures();
    let dir = home.home().join("dev/atlas");
    (home, dir)
}

fn shown(home: &TestHome, dir: &Path, reference: &str) -> Value {
    home.ravel(dir, &["show", reference, "--json"], "").json()
}

fn write_open(home: &TestHome, slug: &str, id: &str, title: &str) {
    home.write_item(
        slug,
        id,
        &format!(
            "---\nversion: 1\nid: \"{id}\"\nkind: follow_up\nstatus: open\ncreated: \"2026-12-01T00:00:00Z\"\n---\n# {title}\n"
        ),
    );
}

#[test]
fn a_new_item_can_be_shown_and_finished_by_its_ref() {
    let home = TestHome::new();
    let dir = home.project("atlas");
    let receipt = home.ravel(&dir, &["capture", "--json"], BLUE).json();
    let reference = receipt["ref"].as_str().unwrap();
    let code = reference.strip_prefix("ATLAS-").unwrap();
    assert_eq!(code.len(), 4, "{reference}");
    assert!(
        code.chars()
            .all(|c| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c)),
        "{reference}"
    );

    let item = shown(&home, &dir, reference);
    assert_eq!(
        (&item["id"], &item["ref"]),
        (&receipt["id"], &receipt["ref"])
    );

    let done = home.ravel(&dir, &["done", reference, "--json"], "").json();
    assert_eq!(
        done,
        json!({
        "id": receipt["id"], "ref": reference, "status": "done",
        "completed": done["completed"], "outcome": null,
        })
    );
    assert_eq!(shown(&home, &dir, reference)["status"], "done");
}

#[test]
fn every_view_carries_the_ref() {
    let (home, dir) = atlas();
    for args in [
        &["context", "--json"][..],
        &["list", "--json"],
        &["review", "--all", "--json"],
    ] {
        let view = home.ravel_at(NOW, &dir, args).json();
        assert_eq!(view["items"][0]["id"], FIXTURE_ID, "{args:?}");
        assert_eq!(view["items"][0]["ref"], FIXTURE_REF, "{args:?}");
    }
    for args in [&["list"][..], &["review", "--all"]] {
        let text = home.ravel_at(NOW, &dir, args).stdout;
        assert!(text.contains(FIXTURE_REF), "{text}");
        assert!(!text.contains(FIXTURE_ID), "{text}");
    }
}

#[test]
fn refs_forgive_case_and_lookalike_characters() {
    let (home, dir) = atlas();
    for reference in [FIXTURE_REF, "atlas-h6nw", "H6NW", "h6nw", FIXTURE_ID] {
        assert_eq!(
            shown(&home, &dir, reference)["id"],
            FIXTURE_ID,
            "{reference}"
        );
    }
    write_open(
        &home,
        "atlas",
        "019b1234-aaaa-7000-8000-000000000001",
        "one",
    );
    for reference in ["ATLAS-0001", "ATLAS-OOOI", "atlas-oool"] {
        assert_eq!(shown(&home, &dir, reference)["title"], "one", "{reference}");
    }
}

#[test]
fn a_ref_names_its_project_from_any_folder() {
    let (home, _) = atlas();
    let iris = home.project("iris");
    let outside = home.dir("elsewhere");
    for dir in [&iris, &outside] {
        assert_eq!(shown(&home, dir, FIXTURE_REF)["project"], "atlas");
    }
    // Without the project name, only the current project is searched.
    let show = |dir: &Path, args: &[&str]| home.ravel(dir, args, "");
    show(&iris, &["show", "H6NW", "--json"]).fails(2, "project iris has no item");
    show(&outside, &["show", "H6NW", "--json"]).fails(2, "no project is bound");
    show(&iris, &["show", FIXTURE_REF, "--json", "-p", "iris"])
        .fails(2, "belongs to project atlas");
    show(&iris, &["show", FIXTURE_REF, "--json", "-p", "atlas"]).json();
}

#[test]
fn a_project_name_with_hyphens_keeps_working() {
    let home = TestHome::new();
    let dir = home.project("my-app_2");
    let receipt = home.ravel(&dir, &["capture", "--json"], BLUE).json();
    let reference = receipt["ref"].as_str().unwrap();
    assert!(reference.starts_with("MY-APP_2-"), "{reference}");
    let outside = home.dir("elsewhere");
    assert_eq!(shown(&home, &outside, reference)["id"], receipt["id"]);
}

#[test]
fn unknown_and_malformed_refs_are_refused() {
    let (home, dir) = atlas();
    for (reference, needle) in [
        ("ATLAS-ZZZZ", "project atlas has no item ATLAS-ZZZZ"),
        ("nowhere-H6NW", "no project named nowhere"),
        ("ATLAS-H6N", "like ATLAS-K7Q2"),
        ("ATLAS-H6NU", "like ATLAS-K7Q2"),
        ("../atlas-H6NW", "like ATLAS-K7Q2"),
        ("", "like ATLAS-K7Q2"),
    ] {
        for command in ["show", "done"] {
            home.ravel(&dir, &[command, reference, "--json"], "")
                .fails(2, needle);
        }
    }
}

/// Two machines can each create an item with the same code before a sync.
#[test]
fn an_ambiguous_ref_names_both_items_and_changes_neither() {
    let (home, dir) = atlas();
    let twin = TWIN_ID;
    write_open(&home, "atlas", twin, "twin");
    let read = || -> Vec<_> {
        let mut files = home.item_files("atlas");
        files.sort();
        files.iter().map(|path| fs::read(path).unwrap()).collect()
    };
    let before = read();
    for command in ["show", "done"] {
        let out = home.ravel(&dir, &[command, FIXTURE_REF, "--json"], "");
        out.fails(2, FIXTURE_ID);
        out.fails(2, twin);
    }
    assert_eq!(read(), before);
    assert_eq!(shown(&home, &dir, twin)["title"], "twin");
}

#[test]
fn a_broken_file_does_not_block_other_refs() {
    let (home, dir) = atlas();
    let broken = "019b1234-aaaa-7000-8000-000000000002";
    home.write_item("atlas", broken, "not an item");
    fs::write(home.items("atlas").join("notes.md"), "stray").unwrap();
    assert_eq!(shown(&home, &dir, FIXTURE_REF)["id"], FIXTURE_ID);
    home.ravel(&dir, &["show", "ATLAS-0002", "--json"], "")
        .fails(1, broken);
    let plain = r#"{"title": "still saved"}"#;
    let receipt = home.ravel(&dir, &["capture", "--json"], plain).json();
    let reference = receipt["ref"].as_str().unwrap();
    assert_eq!(shown(&home, &dir, reference)["title"], "still saved");
}
