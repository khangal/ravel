//! What context brings up, in which order, on which local day.

mod common;

use common::{BLUE, TestHome};
use serde_json::{Value, json};
use std::path::Path;

/// Write item number `n`. An empty date leaves review_on out.
fn item(home: &TestHome, n: u32, kind: &str, status: &str, created: &str, review_on: &str) {
    let id = format!("019b1234-aaaa-7000-8000-{n:012}");
    let date = if review_on.is_empty() {
        String::new()
    } else {
        format!("review_on: \"{review_on}\"\n")
    };
    let content = format!(
        "---\nversion: 1\nid: \"{id}\"\nkind: {kind}\nstatus: {status}\ncreated: \"{created}\"\n{date}---\n# item {n}\n"
    );
    home.write_item("atlas", &id, &content);
}

fn context(home: &TestHome, now: &str, dir: &Path) -> Value {
    home.ravel_at(now, dir, &["context", "--json"]).json()
}

fn titles(briefing: &Value) -> Vec<&str> {
    briefing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect()
}

#[test]
fn order_cap_and_exclusions() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let old = "2026-12-01T00:00:00Z";
    item(&home, 1, "inbox", "open", old, "");
    item(&home, 2, "follow_up", "open", "2026-12-28T02:00:00Z", "");
    item(&home, 3, "follow_up", "open", "2026-12-28T01:00:00Z", "");
    item(&home, 5, "follow_up", "open", old, "2026-12-29");
    item(&home, 4, "follow_up", "open", old, "2026-12-29");
    item(&home, 6, "follow_up", "open", old, "2026-12-20");
    item(&home, 7, "follow_up", "open", old, "2026-12-31");
    item(&home, 8, "follow_up", "done", old, "2026-12-20");
    item(&home, 9, "decision", "open", old, "");
    item(&home, 10, "reference", "open", old, "");
    item(&home, 11, "inbox", "done", old, "");

    let briefing = context(&home, "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]", &atlas);
    assert_eq!(
        titles(&briefing),
        ["item 6", "item 4", "item 5", "item 3", "item 2"]
    );
    assert_eq!(
        briefing["omitted"], 1,
        "the inbox entry is counted, not silently dropped"
    );
    assert_eq!(briefing["items"][3]["review_on"], json!(null));
}

#[test]
fn dates_follow_the_local_calendar() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    item(
        &home,
        1,
        "follow_up",
        "open",
        "2026-12-01T00:00:00Z",
        "2026-12-30",
    );
    // 23:30 on the 27th in UTC is already the 28th in Ulaanbaatar.
    item(&home, 2, "inbox", "open", "2026-12-27T23:30:00Z", "");
    let at = |now: &str| context(&home, now, &atlas);

    assert!(titles(&at("2026-12-29T23:59:59+08:00[Asia/Ulaanbaatar]")).is_empty());
    assert_eq!(
        titles(&at("2026-12-30T00:00:00+08:00[Asia/Ulaanbaatar]")),
        ["item 1"]
    );
    assert_eq!(
        titles(&at("2026-12-31T00:00:00+08:00[Asia/Ulaanbaatar]")),
        ["item 1", "item 2"]
    );
    assert_eq!(
        titles(&at("2026-12-29T16:00:00+00:00[UTC]")),
        Vec::<&str>::new(),
        "same instant, other day"
    );
    assert_eq!(
        titles(&at("2026-12-30T00:00:00+00:00[UTC]")),
        ["item 1", "item 2"]
    );
}

#[test]
fn undated_and_overdue_follow_ups_are_due_in_a_fresh_process() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let capture = |input: &str| home.ravel(&atlas, &["capture", "--json"], input).json();
    capture(r#"{"kind":"follow_up","title":"undated"}"#);
    capture(r#"{"kind":"follow_up","title":"overdue","review_on":"2020-01-01"}"#);
    capture(r#"{"kind":"follow_up","title":"far away","review_on":"9999-12-31"}"#);
    capture(r#"{"title":"fresh inbox remark"}"#);
    let briefing = home.ravel(&atlas, &["context", "--json"], "").json();
    assert_eq!(titles(&briefing), ["overdue", "undated"]);
}

#[test]
fn long_titles_are_shortened_only_in_the_briefing() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let capture = |title: &str| {
        let input = json!({"kind": "follow_up", "title": title}).to_string();
        home.ravel(&atlas, &["capture", "--json"], &input).json()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let long = "Ө".repeat(161);
    let id = capture(&long);
    let briefing = home.ravel(&atlas, &["context", "--json"], "").json();
    assert_eq!(titles(&briefing), [format!("{}…", "Ө".repeat(159))]);
    assert_eq!(
        home.ravel(&atlas, &["show", &id, "--json"], "").json()["title"],
        long
    );

    home.ravel(&atlas, &["done", &id, "--json"], "").json();
    let fits = "Ө".repeat(160);
    capture(&fits);
    assert_eq!(
        titles(&home.ravel(&atlas, &["context", "--json"], "").json()),
        [fits]
    );
}

#[test]
fn reading_changes_nothing() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let id = home.ravel(&atlas, &["capture", "--json"], BLUE).json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = &home.item_files("atlas")[0];
    let state = || {
        (
            std::fs::read(path).unwrap(),
            std::fs::metadata(path).unwrap().modified().unwrap(),
        )
    };
    let before = state();
    home.ravel(&atlas, &["context", "--json"], "").json();
    home.ravel(&atlas, &["show", &id, "--json"], "").json();
    assert_eq!(state(), before);
}
