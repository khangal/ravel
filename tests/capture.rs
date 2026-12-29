//! Input validation, retries and concurrency.

mod common;

use common::{BLUE, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;

#[test]
fn text_survives_the_round_trip() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let title = r##"# "Quoted": yes & no → 🚀 Улаанбаатар $(touch pwned) `x` \n"##;
    let body = "    indented first line\n\n---\nstatus: done\n---\n\n# Another heading\n\ttab \"quote\" \\ end";
    let input = json!({
        "kind": "reference", "title": title, "body": format!("\n\n{body}\n\n"),
        "key": "k: \"v\" # \\ 🚀", "source_url": "https://gitlab.example/a/-/issues/1?x=1&y=#note",
    });
    let receipt = home
        .ravel(&atlas, &["capture", "--json"], &input.to_string())
        .json();
    let shown = home
        .ravel(
            &atlas,
            &["show", receipt["id"].as_str().unwrap(), "--json"],
            "",
        )
        .json();
    for field in ["kind", "title", "key", "source_url"] {
        assert_eq!(shown[field], input[field], "{field}");
    }
    assert_eq!(shown["body"], body);
    assert_eq!(
        (&shown["status"], &shown["review_on"]),
        (&json!("open"), &json!(null))
    );
    assert!(shown["created"].as_str().unwrap().ends_with('Z'));
}

#[test]
fn defaults_are_an_undated_inbox_item() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let input = r#"{"title": "  someone mentioned a risk ", "body": null, "review_on": null}"#;
    let receipt = home.ravel(&atlas, &["capture", "--json"], input).json();
    let shown = home
        .ravel(
            &atlas,
            &["show", receipt["id"].as_str().unwrap(), "--json"],
            "",
        )
        .json();
    assert_eq!(shown["kind"], "inbox");
    assert_eq!(shown["title"], "someone mentioned a risk");
    assert_eq!(shown["body"], "");
}

#[test]
fn invalid_input_saves_nothing() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let huge = json!({"title": "x", "body": "y".repeat(1024 * 1024)}).to_string();
    let cases = [
        ("", "expected one JSON object"),
        (
            "[\"follow_up\",\"x\",null,null,null,null]",
            "expected one JSON object",
        ),
        ("{\"title\": \"x\"", "invalid capture"),
        ("{\"title\": \"x\"} {}", "trailing characters"),
        ("{\"body\": \"x\"}", "missing field `title`"),
        ("{\"title\": \"x\", \"title\": \"y\"}", "duplicate field"),
        (
            "{\"title\": \"x\", \"reviewon\": \"2026-12-30\"}",
            "unknown field `reviewon`",
        ),
        (
            "{\"title\": \"x\", \"status\": \"done\"}",
            "unknown field `status`",
        ),
        ("{\"title\": \"x\", \"kind\": \"task\"}", "unknown variant"),
        ("{\"title\": \"  \"}", "title is empty"),
        ("{\"title\": \"a\\nb\"}", "single line"),
        ("{\"title\": \"a\\u001b[31mb\"}", "single line"),
        ("{\"title\": \"x\", \"body\": \"a\\u0000b\"}", "NUL"),
        ("{\"title\": \"x\", \"key\": \" \"}", "key must be"),
        (
            "{\"title\": \"x\", \"source_url\": \"javascript:alert(1)\"}",
            "not an http or https URL",
        ),
        (
            "{\"title\": \"x\", \"source_url\": \"https://\"}",
            "not an http or https URL",
        ),
        (
            "{\"title\": \"x\", \"review_on\": \"2026-12-30\"}",
            "review_on needs kind follow_up",
        ),
        (&huge, "larger than 1 MiB"),
    ];
    for (input, message) in cases {
        home.ravel(&atlas, &["capture", "--json"], input)
            .fails(2, message);
    }
    for date in [
        "2026-02-30",
        "2026-13-01",
        "20261230",
        "2026-12-30T00:00:00",
        "+02026-12-30",
        "tomorrow",
        "",
    ] {
        let input = json!({"kind": "follow_up", "title": "x", "review_on": date}).to_string();
        home.ravel(&atlas, &["capture", "--json"], &input)
            .fails(2, "not a valid YYYY-MM-DD date");
    }
    home.ravel(&atlas, &["capture"], BLUE).fails(2, "--json");
    assert_eq!(home.item_files("atlas").len(), 0);
}

#[test]
fn retries_match_on_normalized_content() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let first = home
        .ravel(
            &atlas,
            &["capture", "--json"],
            r#"{"title":"x","body":"a\nb","key":"k"}"#,
        )
        .json();
    let same =
        r#"{"title":" x ","body":"\na\r\nb\r\n\r\n","key":"k","kind":"inbox","source_url":null}"#;
    let retry = home.ravel(&atlas, &["capture", "--json"], same).json();
    assert_eq!(
        (&retry["id"], &retry["created_new"]),
        (&first["id"], &json!(false))
    );

    // The same key in another project is a different item.
    let other = home.project("other");
    let elsewhere = home.ravel(&other, &["capture", "--json"], same).json();
    assert_eq!(elsewhere["created_new"], true);

    // A file saved with CRLF by another editor still matches.
    let path = &home.item_files("atlas")[0];
    fs::write(
        path,
        fs::read_to_string(path).unwrap().replace('\n', "\r\n"),
    )
    .unwrap();
    assert_eq!(
        home.ravel(&atlas, &["capture", "--json"], same).json()["id"],
        first["id"]
    );
}

#[test]
fn concurrent_captures_neither_duplicate_nor_lose_items() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let run_all = |input: &str| -> Vec<Value> {
        let children: Vec<_> = (0..8)
            .map(|_| {
                let mut child = home
                    .command(&atlas, &["capture", "--json"])
                    .spawn()
                    .unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.as_bytes())
                    .unwrap();
                child
            })
            .collect();
        children
            .into_iter()
            .map(|child| {
                let out = child.wait_with_output().unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                serde_json::from_slice(&out.stdout).unwrap()
            })
            .collect()
    };

    let keyed = run_all(BLUE);
    assert_eq!(keyed.iter().filter(|r| r["created_new"] == true).count(), 1);
    assert!(keyed.iter().all(|r| r["id"] == keyed[0]["id"]));
    assert_eq!(home.item_files("atlas").len(), 1);

    let unkeyed = run_all(r#"{"title": "same words, separate items"}"#);
    assert!(unkeyed.iter().all(|r| r["created_new"] == true));
    assert_eq!(home.item_files("atlas").len(), 9);
}

#[test]
fn a_held_lock_fails_instead_of_writing() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let lock = fs::File::options()
        .write(true)
        .open(home.config().join("ravel.lock"))
        .unwrap();
    lock.lock().unwrap();
    home.ravel(&atlas, &["capture", "--json"], BLUE)
        .fails(1, "still writing");
    assert_eq!(home.item_files("atlas").len(), 0);
    assert_eq!(
        home.ravel(&atlas, &["context", "--json"], "").code,
        0,
        "reading needs no lock"
    );
}

#[test]
fn the_examples_given_to_agents_are_accepted() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let instructions = include_str!("../integrations/agent-instructions.md");
    let examples: Vec<_> = instructions
        .split("ravel capture --json <<'JSON'\n")
        .skip(1)
        .map(|rest| rest.split_once("\nJSON\n").unwrap().0)
        .collect();
    assert_eq!(examples.len(), 2);
    for example in examples {
        assert_eq!(
            home.ravel(&atlas, &["capture", "--json"], example).json()["created_new"],
            true
        );
    }
}
