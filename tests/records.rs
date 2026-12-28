//! Files on disk: what is rejected, and what an edit must preserve.

mod common;

use common::{BLUE, FIXTURE_ID, TestHome};
use serde_json::json;
use std::fs;

const FIXTURE: &str =
    include_str!("../fixtures/store/projects/atlas/items/019b1234-aaaa-7000-8000-123456789abc.md");

#[test]
fn done_changes_only_the_status_and_adds_the_time() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let rich = FIXTURE
        .replace(
            "kind: follow_up\n",
            "# тэмдэглэл 🚀\nowner: \"Болд\"\nkind: follow_up\nnested:\n  status: open\n",
        )
        .replace(
            "status: open\ncreated",
            "status:   open   # status: open\ncreated",
        )
        .replace(
            "remove blue.\n",
            "remove blue.  \n\n- status: open\n\n\tтаб 🚀\u{a0}\n\n\n",
        );
    assert_ne!(rich, FIXTURE);
    let variants = [
        rich.clone(),
        rich.replace('\n', "\r\n"),
        rich.replace("open   #", "\"open\"   #"),
        rich.replace("open   #", "'open'   #"),
        rich.trim_end().to_owned(),
        format!(
            "---\nstatus: open\n{}",
            FIXTURE
                .replacen("---\n", "", 1)
                .replace("status: open\n", "")
        ),
    ];
    for before in variants {
        let path = home.write_item("atlas", FIXTURE_ID, &before);
        home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
            .json();
        let saved = fs::read_to_string(&path).unwrap();
        // One new line, in the file's own line ending. Everything else stays.
        let added: Vec<_> = saved
            .split_inclusive('\n')
            .filter(|line| line.starts_with("completed: \""))
            .collect();
        assert_eq!(added.len(), 1, "{saved}");
        assert_eq!(added[0].ends_with("\r\n"), before.contains("\r\n"));
        let after = saved.replace(added[0], "");
        let at = before
            .bytes()
            .zip(after.bytes())
            .position(|(a, b)| a != b)
            .expect("status changed");
        assert_eq!(&before[at..at + 4], "open");
        assert_eq!(after, format!("{}done{}", &before[..at], &before[at + 4..]));
        assert_eq!(
            home.ravel(&atlas, &["show", FIXTURE_ID, "--json"], "")
                .json()["status"],
            "done"
        );

        home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
            .json();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            saved,
            "repeating done changes nothing"
        );
    }
}

#[test]
fn done_refuses_an_ambiguous_status_line() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    for status in [
        "\"status\": open",
        "status: &s open",
        "status: !!str open",
        "status:\n  open",
        "? status\n: open",
    ] {
        let before = FIXTURE.replace("status: open", status);
        let path = home.write_item("atlas", FIXTURE_ID, &before);
        home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
            .fails(1, "");
        assert_eq!(fs::read_to_string(&path).unwrap(), before, "{status}");
    }
}

#[test]
fn malformed_items_are_rejected_and_left_alone() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let edit = |from: &str, to: &str| {
        assert!(FIXTURE.contains(from), "{from}");
        FIXTURE.replacen(from, to, 1)
    };
    let cases = [
        (String::new(), "missing front matter"),
        (edit("---\n", "\n---\n"), "missing front matter"),
        (edit("---\n# ", "# "), "unterminated front matter"),
        (edit("version: 1", "version: 2"), "unsupported version 2"),
        (edit("version: 1\n", ""), "version"),
        (
            edit("status: open", "status: open\nstatus: done"),
            "duplicate mapping key",
        ),
        (
            edit("status: open", "owner: a\nowner: b\nstatus: open"),
            "duplicate mapping key",
        ),
        (
            edit("status: open", "status: closed"),
            "invalid front matter",
        ),
        (edit("status: open\n", ""), "status"),
        (
            edit("kind: follow_up", "kind: task"),
            "invalid front matter",
        ),
        (
            edit("aaaa-7000", "bbbb-7000"),
            "does not match the file name",
        ),
        (
            edit("2026-12-30", "2026-02-30"),
            "not a valid YYYY-MM-DD date",
        ),
        (
            edit("2026-12-28T08:00:00Z", "2026-12-28T08:00:00+08:00"),
            "not a UTC RFC 3339 time",
        ),
        (
            edit("2026-12-28T08:00:00Z", "yesterday"),
            "not a UTC RFC 3339 time",
        ),
        (edit("# Review", "Review"), "must be a # title"),
        (edit("# Review", "## Review"), "must be a # title"),
        (
            edit("# Review blue deployment before removal", "# "),
            "title is empty",
        ),
    ];
    for (content, message) in cases {
        let path = home.write_item("atlas", FIXTURE_ID, &content);
        for args in [
            &["context", "--json"][..],
            &["show", FIXTURE_ID, "--json"],
            &["done", FIXTURE_ID, "--json"],
        ] {
            home.ravel(&atlas, args, "").fails(1, message);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }
    fs::write(
        home.items("atlas").join(format!("{FIXTURE_ID}.md")),
        b"---\n\xff\n---\n# x\n",
    )
    .unwrap();
    home.ravel(&atlas, &["context", "--json"], "")
        .fails(1, "not UTF-8");
}

#[test]
fn one_malformed_item_does_not_block_unrelated_work() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    home.write_item("atlas", "019b1234-bbbb-7000-8000-123456789abc", "broken");
    home.write_item("atlas", "notes", "also broken");

    let context = home.ravel(&atlas, &["context", "--json"], "");
    context.fails(1, "019b1234-bbbb-7000-8000-123456789abc.md");
    context.fails(1, "notes.md");
    home.ravel(&atlas, &["capture", "--json"], BLUE)
        .fails(1, "notes.md");

    home.ravel(
        &atlas,
        &["capture", "--json"],
        r#"{"title": "still saved"}"#,
    )
    .json();
    home.ravel(&atlas, &["show", FIXTURE_ID, "--json"], "")
        .json();
    home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
        .json();
}

#[test]
fn unrelated_files_and_missing_items_directories_are_fine() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    for name in [".DS_Store", ".ravel-tmp123", ".hidden.md", "backup.txt"] {
        fs::write(home.items("atlas").join(name), "junk").unwrap();
    }
    assert_eq!(home.ravel(&atlas, &["context", "--json"], "").code, 0);

    // A fresh clone has no items directory for a project without items.
    fs::remove_dir_all(home.items("atlas")).unwrap();
    assert_eq!(
        home.ravel(&atlas, &["context", "--json"], "").json()["items"],
        json!([])
    );
    home.ravel(&atlas, &["capture", "--json"], BLUE).json();
}

#[test]
fn hand_edited_dates_may_be_unquoted() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let content = FIXTURE
        .replace("\"2026-12-30\"", "2026-12-30")
        .replace("\"2026-12-28T08:00:00Z\"", "2026-12-28T08:00:00Z");
    home.write_item("atlas", FIXTURE_ID, &content);
    let shown = home
        .ravel(&atlas, &["show", FIXTURE_ID, "--json"], "")
        .json();
    assert_eq!(shown["review_on"], "2026-12-30");
    assert_eq!(shown["created"], "2026-12-28T08:00:00Z");
}

#[test]
fn ids_must_be_full_and_safe() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let upper = FIXTURE_ID.to_uppercase();
    let braced = format!("{{{FIXTURE_ID}}}");
    for id in [
        "019b1234",
        "../../project",
        upper.as_str(),
        braced.as_str(),
        "019b1234-aaaa-4000-8000-123456789abc",
        "",
    ] {
        home.ravel(&atlas, &["done", id, "--json"], "")
            .fails(2, "item ID");
        home.ravel(&atlas, &["show", id, "--json"], "")
            .fails(2, "item ID");
    }
    home.ravel(
        &atlas,
        &["show", "019b1234-cccc-7000-8000-123456789abc", "--json"],
        "",
    )
    .fails(2, "has no item");
}
