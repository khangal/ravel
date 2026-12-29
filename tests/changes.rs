//! Closing, reopening and editing an item that is already saved.

mod common;

use common::{BLUE, FIXTURE_ID, Output, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const FIXTURE: &str =
    include_str!("../fixtures/store/projects/atlas/items/019b1234-aaaa-7000-8000-123456789abc.md");
const REF: &str = "ATLAS-H6NW";
const WEDNESDAY: &str = "2026-12-30T07:00:00+08:00[Asia/Ulaanbaatar]";

struct Atlas {
    home: TestHome,
    dir: PathBuf,
}

impl Atlas {
    fn new() -> Self {
        let home = TestHome::with_fixtures();
        let dir = home.home().join("dev/atlas");
        Self { home, dir }
    }

    fn holding(content: &str) -> Self {
        let atlas = Self::new();
        atlas.home.write_item("atlas", FIXTURE_ID, content);
        atlas
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        self.home.ravel(&self.dir, args, stdin)
    }

    fn edit(&self, change: Value) -> Output {
        self.run(&["edit", REF, "--json"], &change.to_string())
    }

    fn show(&self) -> Value {
        self.run(&["show", REF, "--json"], "").json()
    }

    fn file(&self) -> String {
        let path = self.home.items("atlas").join(format!("{FIXTURE_ID}.md"));
        fs::read_to_string(path).unwrap()
    }

    #[track_caller]
    fn refuses(&self, change: Value, code: i32, needle: &str) {
        let before = self.file();
        self.edit(change).fails(code, needle);
        assert_eq!(self.file(), before, "a refused edit writes nothing");
    }
}

/// Every line of `after` that is not in `before`, and the reverse.
fn line_changes(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let missing = |a: &str, b: &str| {
        let mut rest: Vec<_> = b.split_inclusive('\n').collect();
        a.split_inclusive('\n')
            .filter(|line| match rest.iter().position(|other| other == line) {
                Some(at) => {
                    rest.remove(at);
                    false
                }
                None => true,
            })
            .map(str::to_owned)
            .collect()
    };
    (missing(before, after), missing(after, before))
}

/// The fixture with comments, unknown fields and Unicode a rewrite would lose.
fn rich() -> String {
    let rich = FIXTURE
        .replace(
            "kind: follow_up\n",
            "# тэмдэглэл 🚀\nowner: \"Болд\"\nkind: follow_up # why\nnested:\n  review_on: x\n  kind: y\n",
        )
        .replace("remove blue.\n", "remove blue.\n\n- kind: z\n\tтаб\u{a0}x\n\n\n");
    assert_ne!(rich, FIXTURE);
    rich
}

#[test]
fn closing_records_when_and_how_it_ended() {
    let atlas = Atlas::new();
    let done = atlas
        .home
        .ravel_at(
            WEDNESDAY,
            &atlas.dir,
            &[
                "done",
                REF,
                "--json",
                "--outcome",
                "Removed blue, no errors",
            ],
        )
        .json();
    // 07:00 on Wednesday in Ulaanbaatar is still Tuesday in UTC.
    let expected = json!({
        "id": FIXTURE_ID, "ref": REF, "status": "done",
        "completed": "2026-12-29T23:00:00Z", "outcome": "Removed blue, no errors",
    });
    assert_eq!(done, expected);

    // A repeat keeps the first closing time.
    let again = atlas.run(&["done", REF, "--json"], "").json();
    assert_eq!(again, expected);
    let shown = atlas.show();
    assert_eq!(shown["completed"], expected["completed"]);
    assert_eq!(shown["outcome"], expected["outcome"]);

    let list = atlas
        .home
        .ravel_at(WEDNESDAY, &atlas.dir, &["list", "--done", "--json"])
        .json();
    assert_eq!(
        list,
        json!({"project": "atlas", "as_of": "2026-12-30", "items": [{
            "id": FIXTURE_ID, "ref": REF, "kind": "follow_up",
            "title": "Review blue deployment before removal", "next": null,
            "waiting_on": null, "wait_over": false, "review_on": "2026-12-30",
            "completed_on": "2026-12-30", "outcome": "Removed blue, no errors",
        }]})
    );
}

#[test]
fn an_outcome_can_come_from_stdin_and_is_never_replaced_silently() {
    let atlas = Atlas::new();
    let text = "Kept `blue` $(whoami) \"for now\"\n\nBob disagreed";
    let close = |stdin: &str| atlas.run(&["done", REF, "--json", "--outcome", "-"], stdin);
    assert_eq!(close(&format!("{text}\n")).json()["outcome"], text);
    assert_eq!(close(text).json()["outcome"], text, "a retry is safe");
    let before = atlas.file();
    close("something else").fails(2, "ravel edit");
    assert_eq!(atlas.file(), before);

    atlas.edit(json!({"outcome": "corrected"})).json();
    assert_eq!(atlas.show()["outcome"], "corrected");
    atlas.edit(json!({"outcome": null})).json();
    assert_eq!(atlas.show()["outcome"], Value::Null);
}

#[test]
fn a_blank_outcome_is_refused() {
    let atlas = Atlas::new();
    atlas
        .run(&["done", REF, "--json", "--outcome", "  "], "")
        .fails(2, "outcome is empty");
    assert_eq!(atlas.show()["status"], "open");
}

#[test]
fn items_closed_by_an_older_version_stay_undated() {
    let atlas = Atlas::holding(&FIXTURE.replace("status: open", "status: done"));
    let before = atlas.file();
    let done = atlas.run(&["done", REF, "--json"], "").json();
    assert_eq!(done["completed"], Value::Null);
    assert_eq!(
        atlas.file(),
        before,
        "the real time is unknown, so none is made up"
    );

    atlas
        .run(&["done", REF, "--json", "--outcome", "it worked"], "")
        .json();
    let shown = atlas.show();
    assert_eq!(
        (&shown["completed"], &shown["outcome"]),
        (&Value::Null, &json!("it worked"))
    );
}

#[test]
fn closed_items_are_listed_newest_first() {
    let atlas = Atlas::new();
    let write = |n: u32, title: &str, fields: &str| {
        let id = format!("019b1234-aaaa-7000-8000-{n:012}");
        atlas.home.write_item(
            "atlas",
            &id,
            &format!(
                "---\nversion: 1\nid: \"{id}\"\nkind: inbox\nstatus: done\ncreated: \"2026-12-01T00:00:00Z\"\n{fields}---\n# {title}\n"
            ),
        );
    };
    write(1, "older", "completed: \"2026-12-20T03:00:00Z\"\n");
    write(2, "unknown", "");
    write(
        3,
        "newer",
        "completed: \"2026-12-28T20:00:00Z\"\noutcome: \"red \\e[31m flip\\nsecond line\"\n",
    );
    let text = atlas
        .home
        .ravel_at(WEDNESDAY, &atlas.dir, &["list", "--done"])
        .stdout;
    assert_eq!(
        text,
        "3 closed in atlas\n\n  \
         2026-12-29  ATLAS-0003  newer\n              \
         red \u{fffd}[31m flip …\n  \
         2026-12-20  ATLAS-0001  older\n  \
         no date     ATLAS-0002  unknown\n"
    );
    // The open list is unchanged by any of this.
    let open = atlas.run(&["list", "--json"], "").json();
    assert_eq!(open["items"].as_array().unwrap().len(), 1);

    let empty = atlas.home.project("empty");
    assert_eq!(
        atlas.home.ravel(&empty, &["list", "--done"], "").stdout,
        "Nothing closed in empty\n"
    );
}

#[test]
fn a_new_date_keeps_the_item_and_everything_else_in_its_file() {
    for before in [
        rich(),
        rich().replace('\n', "\r\n"),
        rich().trim_end().to_owned(),
    ] {
        let atlas = Atlas::holding(&before);
        let receipt = atlas.edit(json!({"review_on": "2027-01-04"})).json();
        assert_eq!(
            receipt,
            json!({
                "id": FIXTURE_ID, "ref": REF, "status": "open", "waiting_on": null,
                "review_on": "2027-01-04", "changed": ["review_on"],
            })
        );
        assert_eq!(
            atlas.file(),
            before.replace("review_on: \"2026-12-30\"", "review_on: \"2027-01-04\"")
        );
        let after = atlas.file();
        let repeat = atlas.edit(json!({"review_on": "2027-01-04"})).json();
        assert_eq!(repeat["changed"], json!([]));
        assert_eq!(atlas.file(), after);
    }
}

#[test]
fn each_field_can_be_changed_without_touching_the_rest() {
    let newline_variants = [("\n", rich()), ("\r\n", rich().replace('\n', "\r\n"))];
    for (nl, before) in newline_variants {
        let cases = [
            (
                json!({"title": "Remove \"blue\" # now"}),
                vec!["# Review blue deployment before removal"],
                vec!["# Remove \"blue\" # now"],
            ),
            (
                json!({"kind": "decision", "review_on": null}),
                vec!["kind: follow_up # why", "review_on: \"2026-12-30\""],
                vec!["kind: decision # why"],
            ),
            (
                json!({"source_url": "https://example.com/a#b"}),
                vec![],
                vec!["source_url: \"https://example.com/a#b\""],
            ),
        ];
        for (change, removed, added) in cases {
            let atlas = Atlas::holding(&before);
            atlas.edit(change.clone()).json();
            let lines = |lines: Vec<&str>| -> Vec<String> {
                lines.iter().map(|line| format!("{line}{nl}")).collect()
            };
            assert_eq!(
                line_changes(&before, &atlas.file()),
                (lines(removed), lines(added)),
                "{change}"
            );
            let shown = atlas.show();
            for (name, value) in change.as_object().unwrap() {
                assert_eq!(&shown[name], value);
            }
        }
    }
}

#[test]
fn a_comment_survives_when_its_value_is_cleared() {
    let before = FIXTURE.replace("\"2026-12-30\"", "'2026-12-30'  # Bold asked");
    let atlas = Atlas::holding(&before);
    atlas.edit(json!({"review_on": null})).json();
    assert!(
        atlas.file().contains("  # Bold asked\n"),
        "{}",
        atlas.file()
    );
    assert_eq!(atlas.show()["review_on"], Value::Null);
    atlas.edit(json!({"review_on": "2027-01-04"})).json();
    assert_eq!(
        atlas.file(),
        before.replace("'2026-12-30'", "\"2027-01-04\"")
    );
}

#[test]
fn text_can_be_appended_or_replaced() {
    for nl in ["\n", "\r\n"] {
        let before = rich().replace('\n', nl);
        let atlas = Atlas::holding(&before);
        let note = json!({"append": "Needs Bob's approval.\nAsk on Monday."});
        atlas.edit(note.clone()).json();
        let expected = format!(
            "{}{nl}{nl}Needs Bob's approval.{nl}Ask on Monday.{nl}",
            before.trim_end()
        );
        assert_eq!(atlas.file(), expected);
        assert_eq!(
            atlas.edit(note).json()["changed"],
            json!([]),
            "a retry is safe"
        );
        assert_eq!(atlas.file(), expected);

        atlas.edit(json!({"body": "---\nAll new"})).json();
        assert_eq!(atlas.show()["body"], format!("---{nl}All new"));
        atlas.edit(json!({"body": null})).json();
        assert_eq!(atlas.show()["body"], "");
        atlas.edit(json!({"append": "first"})).json();
        assert_eq!(atlas.show()["body"], "first");
    }
}

#[test]
fn a_loose_note_can_become_a_dated_follow_up() {
    let atlas = Atlas::new();
    let saved = atlas
        .run(&["capture", "--json"], r#"{"title": "migration risk"}"#)
        .json();
    let reference = saved["ref"].as_str().unwrap();
    let edit = |change: Value| atlas.run(&["edit", reference, "--json"], &change.to_string());
    edit(json!({"review_on": "2026-12-30"})).fails(2, "kind follow_up");
    edit(json!({"kind": "follow_up", "review_on": "2026-12-30"})).json();
    edit(json!({"kind": "inbox"})).fails(2, "kind follow_up");

    let context = atlas
        .home
        .ravel_at(WEDNESDAY, &atlas.dir, &["context", "--json"])
        .json();
    assert!(
        context["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["ref"] == reference)
    );
}

#[test]
fn invalid_edits_are_refused() {
    let atlas = Atlas::new();
    for (change, needle) in [
        (json!({}), "nothing to change"),
        (json!({"append": null}), "nothing to change"),
        (json!([]), "one JSON object"),
        (json!({"key": "new"}), "unknown field"),
        (json!({"status": "done"}), "unknown field"),
        (json!({"title": null}), "title"),
        (json!({"title": " "}), "title is empty"),
        (json!({"title": "two\nlines"}), "single line"),
        (json!({"kind": null}), "kind"),
        (json!({"kind": "task"}), "unknown variant"),
        (json!({"review_on": "Monday"}), "YYYY-MM-DD"),
        (json!({"source_url": "ftp://x"}), "http or https"),
        (json!({"body": "a", "append": "b"}), "not both"),
        (json!({"append": " \n"}), "append is empty"),
        (json!({"body": "nul \u{0}"}), "NUL"),
        (json!({"outcome": "early"}), "still open"),
    ] {
        atlas.refuses(change, 2, needle);
    }
    atlas.run(&["done", REF, "--json"], "").json();
    atlas.refuses(json!({"review_on": "2027-01-04"}), 2, "ravel reopen");
    atlas.edit(json!({"title": "Clearer title"})).json();
}

#[test]
fn an_unusual_file_is_left_alone() {
    for (from, to) in [
        ("review_on: \"2026-12-30\"", "\"review_on\": \"2026-12-30\""),
        (
            "review_on: \"2026-12-30\"",
            "review_on: &day \"2026-12-30\"",
        ),
        ("review_on: \"2026-12-30\"", "review_on: !!str 2026-12-30"),
        ("review_on: \"2026-12-30\"", "review_on:\n  2026-12-30"),
        ("review_on: \"2026-12-30\"", "review_on: >-\n  2026-12-30"),
    ] {
        assert!(FIXTURE.contains(from));
        let atlas = Atlas::holding(&FIXTURE.replace(from, to));
        assert_eq!(atlas.show()["review_on"], "2026-12-30", "{to}");
        atlas.refuses(json!({"review_on": "2027-01-04"}), 1, "review_on");
        atlas.refuses(json!({"review_on": null}), 1, "review_on");
        atlas.edit(json!({"title": "still editable"})).json();
    }
}

/// Removing only the first line would glue the second onto `owner`.
#[test]
fn a_value_on_two_lines_never_leaks_into_another_field() {
    let two_lines = "owner: Bold\nsource_url: https://example.com/a\n  second line\n---\n# ";
    let atlas = Atlas::holding(&FIXTURE.replacen("---\n# ", two_lines, 1));
    assert_eq!(
        atlas.show()["source_url"],
        "https://example.com/a second line"
    );
    for url in [Value::Null, json!("https://example.com/b")] {
        atlas.refuses(json!({"source_url": url}), 1, "source_url");
    }
}

#[test]
fn reopening_brings_an_item_back_and_reports_what_it_cleared() {
    let atlas = Atlas::holding(&rich());
    atlas
        .home
        .ravel_at(
            WEDNESDAY,
            &atlas.dir,
            &["done", REF, "--json", "--outcome", "by mistake"],
        )
        .json();
    let due = |atlas: &Atlas| {
        atlas
            .home
            .ravel_at(WEDNESDAY, &atlas.dir, &["context", "--json"])
            .json()["items"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(due(&atlas), 0);

    let reopened = atlas.run(&["reopen", REF, "--json"], "").json();
    assert_eq!(
        reopened,
        json!({
            "id": FIXTURE_ID, "ref": REF, "status": "open", "review_on": "2026-12-30",
            "cleared": {"completed": "2026-12-29T23:00:00Z", "outcome": "by mistake"},
        })
    );
    assert_eq!(atlas.file(), rich(), "the file is back to what it was");
    assert_eq!(due(&atlas), 1);

    let again = atlas.run(&["reopen", REF, "--json"], "").json();
    assert_eq!(again["cleared"], Value::Null);
    assert_eq!(atlas.file(), rich());
}

#[test]
fn simultaneous_edits_all_survive() {
    let atlas = Atlas::new();
    let children: Vec<_> = (0..8)
        .map(|n| {
            let mut child = atlas
                .home
                .command(&atlas.dir, &["edit", REF, "--json"])
                .spawn()
                .unwrap();
            let change = json!({"append": format!("note {n}")}).to_string();
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(change.as_bytes()).unwrap();
            child
        })
        .collect();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let shown = atlas.show();
    let body = shown["body"].as_str().unwrap();
    for n in 0..8 {
        assert_eq!(body.matches(&format!("note {n}")).count(), 1, "{body}");
    }
}

#[test]
fn the_edit_example_given_to_agents_is_accepted() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let saved = home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    let instructions = include_str!("../integrations/agent-instructions.md");
    let (_, rest) = instructions
        .split_once("ravel edit ATLAS-K7Q2 --json <<'JSON'\n")
        .unwrap();
    let (example, _) = rest.split_once("\nJSON\n").unwrap();
    let args = ["edit", saved["ref"].as_str().unwrap(), "--json"];
    let changed = &home.ravel(Path::new(&atlas), &args, example).json()["changed"];
    assert_ne!(changed, &json!([]));
}
