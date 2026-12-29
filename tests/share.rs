//! An item as a message for someone who does not use Ravel.

mod common;

use common::{Output, TestHome};
use serde_json::{Value, json};

fn save(home: &TestHome, input: &Value) -> String {
    let atlas = home.project("atlas");
    let vars = [(
        "CLAUDE_CODE_SESSION_ID",
        "3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460",
    )];
    let args = ["capture", "--json"];
    let out = home.ravel_with(&atlas, &args, &input.to_string(), &vars);
    out.json()["ref"].as_str().unwrap().to_owned()
}

/// From a folder without a project, as when someone looks an item up at home.
#[track_caller]
fn share(home: &TestHome, reference: &str) -> Output {
    let out = home.ravel(&home.home(), &["share", reference], "");
    assert_eq!(out.code, 0, "{}", out.stderr);
    out
}

#[test]
fn only_what_the_other_person_needs_is_printed() {
    let home = TestHome::new();
    let item = save(
        &home,
        &json!({
            "kind": "follow_up",
            "title": "Is the old audit log backup needed?",
            "body": "It covers July to December.\n\n## Verified\n\n- 12 GB\n\n```\nall:\n\tdu -sh\n```",
            "next": "Ask Bob",
            "waiting_on": "an answer from Bob",
            "review_on": "2027-01-04",
            "key": "audit-backup",
            "source_url": "https://gitlab.example/ops/7",
        }),
    );
    let out = share(&home, &item);
    assert_eq!(
        out.stdout,
        "**Is the old audit log backup needed?**\n\n\
         It covers July to December.\n\n## Verified\n\n- 12 GB\n\n```\nall:\n\tdu -sh\n```\n\n\
         https://gitlab.example/ops/7\n"
    );
    assert_eq!(out.stderr, "");
}

#[test]
fn a_title_alone_is_a_message() {
    let home = TestHome::new();
    let item = save(&home, &json!({"title": "Who owns staging?"}));
    assert_eq!(share(&home, &item).stdout, "**Who owns staging?**\n");
}

#[test]
fn a_message_too_long_for_discord_is_complete_but_mentioned() {
    let home = TestHome::new();
    // Characters count, not bytes. The title adds four stars, and a blank line.
    let body = |length: usize| "\u{4e16}".repeat(length - "**t**\n\n".len());
    let fits = save(&home, &json!({"title": "t", "body": body(2000)}));
    assert_eq!(share(&home, &fits).stderr, "");

    let long = save(&home, &json!({"title": "t", "body": body(2001)}));
    let out = share(&home, &long);
    assert!(out.stdout.contains(&body(2001)), "nothing is cut off");
    assert!(out.stderr.contains("2001 characters"), "{}", out.stderr);
}

#[test]
fn an_unknown_item_is_an_error() {
    let home = TestHome::new();
    home.project("atlas");
    let out = home.ravel(&home.home(), &["share", "ATLAS-ZZZZ"], "");
    assert_eq!((out.code, out.stdout.as_str()), (2, ""));
}

/// Share with extra options and return the item as it is afterwards.
#[track_caller]
fn share_to(home: &TestHome, reference: &str, options: &[&str]) -> (Output, Value) {
    let args = [&["share", reference], options].concat();
    let out = home.ravel(&home.home(), &args, "");
    let item = home.ravel(&home.home(), &["show", reference, "--json"], "");
    (out, item.json())
}

#[test]
fn sharing_to_someone_makes_the_item_wait_for_them() {
    let home = TestHome::new();
    let item = save(
        &home,
        &json!({"kind": "follow_up", "title": "Set up rotation", "body": "100 MB a day.",
                "next": "Check the size", "waiting_on": "the 2.4 deploy"}),
    );
    let message = "**Set up rotation**\n\n100 MB a day.\n";
    let now = jiff::ZonedDateTime::now().in_tz("Asia/Ulaanbaatar");
    let today = now.unwrap().date();
    let note =
        format!("Shared with Bob Lee on {today}. Before that, it waited for the 2.4 deploy.");

    let (out, after) = share_to(
        &home,
        &item,
        &["--to", " Bob Lee ", "--review-on", "2999-01-04"],
    );
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, message),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("waits for Bob Lee"), "{}", out.stderr);
    assert!(out.stderr.contains("2999-01-04"), "{}", out.stderr);
    assert!(!out.stderr.contains("warning"), "{}", out.stderr);
    assert_eq!(after["waiting_on"], "Bob Lee");
    assert_eq!(after["review_on"], "2999-01-04");
    assert_eq!(after["next"], "Check the size");
    assert_eq!(after["body"], format!("100 MB a day.\n\n{note}"));

    // Again, because the clipboard was lost.
    let (out, again) = share_to(&home, &item, &["--to", "Bob Lee"]);
    assert_eq!(out.stdout, message, "the note is not for the reader");
    assert_eq!(again["body"], after["body"]);
    assert_eq!(again["review_on"], after["review_on"], "a date is kept");

    // More notes, then someone else.
    let more = json!({"append": "Shared with care on Monday."}).to_string();
    home.ravel(&home.home(), &["edit", &item, "--json"], &more)
        .json();
    let (out, _) = share_to(&home, &item, &["--to", "#devops"]);
    let expected = "**Set up rotation**\n\n100 MB a day.\n\nShared with care on Monday.\n";
    assert_eq!(out.stdout, expected);
}

#[test]
fn a_wait_that_nothing_ends_is_mentioned() {
    let home = TestHome::new();
    let follow_up = |more: Value| {
        let mut input = json!({"kind": "follow_up", "title": "x"});
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        save(&home, &input)
    };
    let (out, _) = share_to(&home, &follow_up(json!({})), &["--to", "Bob"]);
    assert!(out.stderr.contains("--review-on"), "{}", out.stderr);

    let overdue = follow_up(json!({"review_on": "2020-01-01"}));
    let (out, after) = share_to(&home, &overdue, &["--to", "Bob"]);
    assert!(out.stderr.contains("still due"), "{}", out.stderr);
    assert_eq!(after["review_on"], "2020-01-01", "never dropped silently");
}

#[test]
fn nothing_is_printed_or_changed_when_it_cannot_wait() {
    let home = TestHome::new();
    let link = save(&home, &json!({"kind": "reference", "title": "x"}));
    let open = save(&home, &json!({"kind": "follow_up", "title": "y"}));
    let closed = save(&home, &json!({"kind": "follow_up", "title": "z"}));
    home.ravel(&home.home(), &["done", &closed, "--json"], "")
        .json();
    for (item, options, reason) in [
        (&link, &["--to", "Bob"][..], "follow_up"),
        (&closed, &["--to", "Bob"], "reopen"),
        (&open, &["--to", " "], "empty"),
        (
            &open,
            &["--to", "Bob", "--review-on", "Monday"],
            "YYYY-MM-DD",
        ),
        (&open, &["--review-on", "2027-01-04"], "--to"),
    ] {
        let before = home
            .ravel(&home.home(), &["show", item, "--json"], "")
            .stdout;
        let (out, _) = share_to(&home, item, options);
        assert_eq!((out.code, out.stdout.as_str()), (2, ""), "{options:?}");
        assert!(out.stderr.contains(reason), "{options:?}: {}", out.stderr);
        let after = home
            .ravel(&home.home(), &["show", item, "--json"], "")
            .stdout;
        assert_eq!(after, before, "{options:?}");
    }
}
