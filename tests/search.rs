//! Finding saved items again by a few words.

mod common;

use common::{BLUE, Output, TestHome};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";

/// Write item `n`, created on day `n` of December.
fn item(home: &TestHome, slug: &str, n: u32, status: &str, fields: &str, markdown: &str) {
    let id = format!("019b1234-aaaa-7000-8000-{n:012}");
    let content = format!(
        "---\nversion: 1\nid: \"{id}\"\nkind: follow_up\nstatus: {status}\n\
         created: \"2026-12-{n:02}T00:00:00Z\"\n{fields}---\n# {markdown}\n"
    );
    home.write_item(slug, &id, &content);
}

fn world() -> (TestHome, PathBuf) {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    home.project("iris");
    item(
        &home,
        "atlas",
        1,
        "open",
        "source_url: \"https://gitlab.example.com/a/issues/812\"\n",
        "Fix the retry loop\n\nIt spins when the queue is empty.\nSee src/queue/worker.rs:42 for the loop.",
    );
    item(
        &home,
        "atlas",
        2,
        "done",
        "outcome: \"Moved to a new Queue library\"\n",
        "Replace the scheduler",
    );
    item(
        &home,
        "atlas",
        3,
        "open",
        "next: \"compare queue depth\"\nwaiting_on: \"the 2.4 deploy\"\n",
        "Check metrics",
    );
    item(&home, "iris", 4, "open", "", "Queue for iris");
    (home, atlas)
}

fn refs(out: &Value) -> Vec<&str> {
    let items = out["items"].as_array().unwrap();
    items.iter().map(|i| i["ref"].as_str().unwrap()).collect()
}

fn search(home: &TestHome, dir: &Path, words: &[&str]) -> Output {
    let args: Vec<_> = ["search", "--json"]
        .into_iter()
        .chain(words.iter().copied())
        .collect();
    home.ravel_at(NOW, dir, &args)
}

#[test]
fn every_word_must_appear_somewhere_in_the_item() {
    let (home, atlas) = world();
    for (words, expected) in [
        (
            &["queue"][..],
            &["ATLAS-0003", "ATLAS-0001", "ATLAS-0002"][..],
        ),
        (&["QUEUE", "retry"], &["ATLAS-0001"]),
        (&["empty retry"], &["ATLAS-0001"]),
        (&["src/queue/worker.rs"], &["ATLAS-0001"]),
        (&["worker.rs"], &["ATLAS-0001"]),
        (&["issues/812"], &["ATLAS-0001"]),
        (&["library"], &["ATLAS-0002"]),
        (&["2.4", "depth"], &["ATLAS-0003"]),
        (&["atlas-0002"], &["ATLAS-0002"]),
        (&["retry", "nowhere"], &[]),
        // The name of a project is in every ref, so only a whole ref counts.
        (&["atlas"], &[]),
        (&["iris"], &[]),
        // The words are plain text, never a pattern.
        (&["q.eue"], &[]),
        (&["*"], &[]),
        (&["[", "retry"], &[]),
        // Front matter that says nothing about the work is not searched.
        (&["follow_up"], &[]),
        (&["2026-12-01"], &[]),
    ] {
        let out = search(&home, &atlas, words).json();
        assert_eq!(refs(&out), expected, "{words:?}");
    }
}

#[test]
fn a_result_says_enough_to_recognize_it() {
    let (home, atlas) = world();
    let out = search(&home, &atlas, &["retry", "worker"]).json();
    assert_eq!(
        out,
        json!({
            "project": "atlas",
            "items": [{
                "id": "019b1234-aaaa-7000-8000-000000000001",
                "ref": "ATLAS-0001",
                "kind": "follow_up",
                "status": "open",
                "title": "Fix the retry loop",
                "next": null,
                "source_url": "https://gitlab.example.com/a/issues/812",
                "excerpt": "See src/queue/worker.rs:42 for the loop.",
            }],
            "unreadable": [],
        })
    );
    let titled = search(&home, &atlas, &["metrics"]).json();
    assert_eq!(titled["items"][0]["excerpt"], Value::Null);
}

#[test]
fn a_long_paragraph_is_cut_around_the_match() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let filler = "word ".repeat(100);
    let body = format!("{filler}the needle sits here {filler}");
    let input = json!({"title": "long", "body": body}).to_string();
    home.ravel(&atlas, &["capture", "--json"], &input).json();
    let out = search(&home, &atlas, &["needle"]).json();
    let excerpt = out["items"][0]["excerpt"].as_str().unwrap();
    assert!(excerpt.starts_with("… word"), "{excerpt}");
    assert!(excerpt.contains("the needle sits here"), "{excerpt}");
    assert!(excerpt.ends_with('…'), "{excerpt}");
    assert_eq!(excerpt.chars().count(), 160);
}

#[test]
fn case_is_ignored_in_every_alphabet() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let input = r#"{"title": "Өгөгдлийн САНГ шалгах"}"#;
    home.ravel(&atlas, &["capture", "--json"], input).json();
    let out = search(&home, &atlas, &["өгөгдлийн", "санг"]).json();
    assert_eq!(out["items"].as_array().unwrap().len(), 1);
}

#[test]
fn other_projects_are_searched_only_when_asked() {
    let (home, atlas) = world();
    let out = search(&home, &atlas, &["queue", "--all"]).json();
    assert_eq!(
        refs(&out),
        ["IRIS-0004", "ATLAS-0003", "ATLAS-0001", "ATLAS-0002"]
    );
    assert_eq!(out["project"], Value::Null);
    let out = search(&home, &atlas, &["queue", "-p", "iris"]).json();
    assert_eq!(refs(&out), ["IRIS-0004"]);
    search(&home, &atlas, &["queue", "--all", "-p", "iris"]).fails(2, "cannot be used with");

    // From a folder without a project, searching needs to know where.
    let root = Path::new("/");
    search(&home, root, &["queue"]).fails(2, "no project is bound");
    assert_eq!(
        refs(&search(&home, root, &["queue", "--all"]).json()).len(),
        4
    );
}

#[test]
fn a_person_reads_text() {
    let (home, atlas) = world();
    let run = |args: &[&str]| home.ravel_at(NOW, &atlas, args).stdout;
    assert_eq!(
        run(&["search", "queue"]),
        "3 found in atlas\n\n  \
         open        ATLAS-0003  Check metrics\n              \
         compare queue depth\n  \
         open        ATLAS-0001  Fix the retry loop\n              \
         It spins when the queue is empty.\n  \
         done        ATLAS-0002  Replace the scheduler\n              \
         Moved to a new Queue library\n"
    );
    assert_eq!(run(&["search", "nowhere"]), "Nothing found in atlas\n");
    assert_eq!(
        run(&["search", "nowhere", "--all"]),
        "Nothing found in any project\n"
    );

    item(
        &home,
        "atlas",
        9,
        "open",
        "",
        "bell \u{7}\n\nalso \u{1b}[31mhere",
    );
    let text = run(&["search", "bell"]) + &run(&["search", "also"]);
    assert!(!text.contains(['\u{7}', '\u{1b}']), "{text:?}");
}

#[test]
fn a_broken_item_is_never_mistaken_for_no_result() {
    let (home, atlas) = world();
    home.write_item("iris", "notes", "broken");
    assert_eq!(
        refs(&search(&home, &atlas, &["retry"]).json()),
        ["ATLAS-0001"]
    );
    search(&home, &atlas, &["queue", "-p", "iris"]).fails(1, "notes.md");

    let out = search(&home, &atlas, &["queue", "--all"]);
    assert_eq!(out.json()["unreadable"], json!(["iris"]));
    assert_eq!(refs(&out.json()).len(), 3);
    assert!(out.stderr.contains("notes.md"), "{}", out.stderr);
    let text = home.ravel_at(NOW, &atlas, &["search", "queue", "--all"]);
    assert!(text.stdout.ends_with("\nCould not read: iris\n"));
}

#[test]
fn a_search_needs_words() {
    let (home, atlas) = world();
    search(&home, &atlas, &[]).fails(2, "WORDS");
    search(&home, &atlas, &["  "]).fails(2, "nothing to search for");
}

/// The scenario from ROADMAP.md, milestone 3.
#[test]
fn a_remark_and_a_linked_issue_are_found_by_a_few_words() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let save = |input: Value| {
        home.ravel(&atlas, &["capture", "--json"], &input.to_string())
            .json()["ref"]
            .clone()
    };
    home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    let remark = save(json!({
        "title": "Sara thinks the migration may lock the orders table",
        "body": "Said in standup, not checked.",
    }));
    let issue = save(json!({
        "kind": "reference",
        "title": "Slow checkout on old phones",
        "source_url": "https://gitlab.example.com/shop/issues/77",
    }));
    let found = |words: &[&str]| search(&home, &atlas, words).json()["items"].clone();
    assert_eq!(found(&["orders", "migration"])[0]["ref"], remark);
    assert_eq!(found(&["gitlab", "issues/77"])[0]["ref"], issue);
    assert_eq!(found(&["checkout"])[0]["ref"], issue);

    // Much later the remark comes up, the reference still does not.
    let later = "9999-01-01T09:00:00+08:00[Asia/Ulaanbaatar]";
    let context = home.ravel_at(later, &atlas, &["context", "--json"]).json();
    assert!(refs(&context).contains(&remark.as_str().unwrap()));
    assert!(!refs(&context).contains(&issue.as_str().unwrap()));
}
