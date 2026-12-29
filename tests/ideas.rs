//! Ideas nobody has decided on: kept, found on request and never brought up.

mod common;

use common::{Output, TestHome};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const MUCH_LATER: &str = "2028-01-01T09:00:00+08:00[Asia/Ulaanbaatar]";

fn atlas() -> (TestHome, PathBuf) {
    let home = TestHome::new();
    let dir = home.project("atlas");
    (home, dir)
}

/// Save an idea from the command line and return its ref.
#[track_caller]
fn idea(home: &TestHome, dir: &Path, text: &str) -> String {
    let saved = home.ravel(dir, &["idea", "--json", text], "").json();
    saved["ref"].as_str().unwrap().to_owned()
}

#[track_caller]
fn task(home: &TestHome, dir: &Path, fields: Value) -> String {
    let saved = home.ravel(dir, &["capture", "--json"], &fields.to_string());
    saved.json()["ref"].as_str().unwrap().to_owned()
}

fn edit(home: &TestHome, dir: &Path, reference: &str, change: Value) -> Output {
    home.ravel(dir, &["edit", reference, "--json"], &change.to_string())
}

fn titles(listed: &Value) -> Vec<&str> {
    let items = listed["items"].as_array().unwrap().iter();
    items.map(|item| item["title"].as_str().unwrap()).collect()
}

#[test]
fn an_idea_is_saved_without_quotes_or_json() {
    let (home, dir) = atlas();
    let out = home.ravel(&dir, &["idea", "add", "dark", "mode"], "");
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.starts_with("Saved ATLAS-"), "{}", out.stdout);
    assert!(
        out.stdout.ends_with(" as an idea: add dark mode\n"),
        "{}",
        out.stdout
    );

    let listed = home.ravel(&dir, &["idea", "--json"], "").json();
    let reference = listed["items"][0]["ref"].as_str().unwrap();
    let shown = home.ravel(&dir, &["show", reference, "--json"], "").json();
    assert_eq!(shown["kind"], "idea");
    assert_eq!(shown["title"], "add dark mode");
    assert_eq!(shown["status"], "open");
}

#[test]
fn an_agent_saves_an_idea_with_its_notes() {
    let (home, dir) = atlas();
    let fields = json!({"kind": "idea", "title": "Add dark mode", "body": "Bob asked twice.",
                        "source_url": "https://example.com/7"});
    let reference = task(&home, &dir, fields);
    let shown = home.ravel(&dir, &["show", &reference, "--json"], "").json();
    assert_eq!(shown["body"], "Bob asked twice.");
    assert_eq!(shown["source_url"], "https://example.com/7");
}

#[test]
fn the_pile_is_listed_newest_first_and_holds_only_open_ideas() {
    let (home, dir) = atlas();
    task(
        &home,
        &dir,
        json!({"kind": "follow_up", "title": "Real work"}),
    );
    for (n, created, status, title) in [
        (1, "2026-12-01T00:00:00Z", "open", "Oldest"),
        (2, "2026-12-29T20:00:00Z", "open", "Newest"),
        (3, "2026-12-10T00:00:00Z", "done", "Dropped"),
    ] {
        let id = format!("019b1234-aaaa-7000-8000-{n:012}");
        let text = format!(
            "---\nversion: 1\nid: \"{id}\"\nkind: idea\nstatus: {status}\ncreated: \"{created}\"\n---\n# {title}\n"
        );
        home.write_item("atlas", &id, &text);
    }

    let listed = home.ravel_at(NOW, &dir, &["idea", "--json"]).json();
    assert_eq!(listed["project"], "atlas");
    assert_eq!(listed["as_of"], "2026-12-30");
    assert_eq!(titles(&listed), ["Newest", "Oldest"]);
    // The local day, not the UTC one.
    assert_eq!(listed["items"][0]["created_on"], "2026-12-30");
    assert_eq!(listed["items"][0]["ref"], "ATLAS-0002");

    let text = home.ravel_at(NOW, &dir, &["idea"]).stdout;
    assert_eq!(
        text,
        "2 ideas in atlas\n\n  2026-12-30  ATLAS-0002  Newest\n  2026-12-01  ATLAS-0001  Oldest\n"
    );
    // Both names work, because both get typed.
    assert_eq!(home.ravel_at(NOW, &dir, &["ideas"]).stdout, text);
}

#[test]
fn an_empty_pile_says_how_to_start_one() {
    let (home, dir) = atlas();
    let out = home.ravel(&dir, &["idea"], "");
    assert_eq!(out.code, 0);
    assert_eq!(
        out.stdout,
        "No ideas in atlas. To save one, run: ravel idea \"Add dark mode\"\n"
    );
}

#[test]
fn nothing_brings_an_idea_up_however_old_it_is() {
    let (home, dir) = atlas();
    idea(&home, &dir, "Add dark mode");

    let context = home
        .ravel_at(MUCH_LATER, &dir, &["context", "--json"])
        .json();
    assert_eq!(context["items"], json!([]));
    assert_eq!(context["omitted"], 0);
    assert_eq!(context["waiting"], 0);

    let review = home.ravel_at(MUCH_LATER, &dir, &["review", "--all", "--json"]);
    assert_eq!(review.json()["items"], json!([]));

    let list = home.ravel_at(MUCH_LATER, &dir, &["list"]).stdout;
    assert_eq!(list, "Nothing open in atlas\n");
    let list = home.ravel_at(MUCH_LATER, &dir, &["list", "--json"]).json();
    assert_eq!(list["items"], json!([]));

    let projects = home.ravel_at(MUCH_LATER, &dir, &["projects", "--json"]);
    let row = &projects.json()["projects"][0];
    assert_eq!((&row["due"], &row["open"]), (&json!(0), &json!(0)));

    let event = json!({"hook_event_name": "SessionStart", "cwd": dir}).to_string();
    let hook = home.ravel(&dir, &["hook", "session-start"], &event);
    assert_eq!(hook.json(), json!({}));
}

#[test]
fn search_finds_ideas_and_marks_them() {
    let (home, dir) = atlas();
    let open = idea(&home, &dir, "Add dark mode");
    let dropped = idea(&home, &dir, "Dark icons");
    let done = home.ravel(
        &dir,
        &["done", &dropped, "--json", "--outcome", "Not worth it"],
        "",
    );
    assert_eq!(done.json()["status"], "done");
    let work = task(
        &home,
        &dir,
        json!({"kind": "follow_up", "title": "Dark footer"}),
    );

    let text = home.ravel(&dir, &["search", "dark"], "").stdout;
    for line in [
        format!("  open        {open}  Add dark mode (idea)\n"),
        format!("  done        {dropped}  Dark icons (idea)\n"),
        format!("  open        {work}  Dark footer\n"),
    ] {
        assert!(text.contains(&line), "{line:?} not in {text}");
    }
    let found = home.ravel(&dir, &["search", "dark", "--json"], "").json();
    let rows = found["items"].as_array().unwrap();
    let ideas = rows.iter().filter(|item| item["kind"] == "idea");
    assert_eq!((rows.len(), ideas.count()), (3, 2));

    // A dropped idea was closed too, but it was never work.
    let closed = home.ravel(&dir, &["list", "--done"], "").stdout;
    assert!(closed.contains("Dark icons (idea)\n"), "{closed}");
    assert!(closed.contains("Not worth it"), "{closed}");
}

#[test]
fn deciding_on_an_idea_makes_it_a_task_with_the_same_ref() {
    let (home, dir) = atlas();
    let reference = idea(&home, &dir, "Add dark mode");
    let change = json!({"kind": "follow_up", "review_on": "2027-01-04"});
    let edited = edit(&home, &dir, &reference, change).json();
    assert_eq!(edited["ref"], reference.as_str());
    assert_eq!(edited["changed"], json!(["kind", "review_on"]));

    let listed = home.ravel(&dir, &["list", "--json"], "").json();
    assert_eq!(titles(&listed), ["Add dark mode"]);
    let ideas = home.ravel(&dir, &["idea", "--json"], "").json();
    assert_eq!(ideas["items"], json!([]));
}

#[test]
fn a_task_becomes_an_idea_once_its_date_and_wait_are_cleared() {
    let (home, dir) = atlas();
    let fields = json!({"kind": "follow_up", "title": "Add dark mode", "body": "Bob asked.",
                        "waiting_on": "the redesign", "review_on": "2027-01-04"});
    let reference = task(&home, &dir, fields);

    // Dropping them unasked would lose what it waited for.
    edit(&home, &dir, &reference, json!({"kind": "idea"})).fails(2, "clear it with null");
    let change = json!({"kind": "idea", "review_on": null});
    edit(&home, &dir, &reference, change).fails(2, "waiting_on needs kind follow_up");

    let change = json!({"kind": "idea", "review_on": null, "waiting_on": null});
    let edited = edit(&home, &dir, &reference, change).json();
    assert_eq!(
        edited["changed"],
        json!(["kind", "waiting_on", "review_on"])
    );
    let ideas = home.ravel(&dir, &["idea", "--json"], "").json();
    assert_eq!(titles(&ideas), ["Add dark mode"]);
    let shown = home.ravel(&dir, &["show", &reference, "--json"], "").json();
    assert_eq!(shown["body"], "Bob asked.");
}

#[test]
fn an_idea_has_no_date() {
    let (home, dir) = atlas();
    let fields = json!({"kind": "idea", "title": "Add dark mode", "review_on": "2027-01-04"});
    home.ravel(&dir, &["capture", "--json"], &fields.to_string())
        .fails(2, "review_on needs kind follow_up");
    assert!(home.item_files("atlas").is_empty());
}

#[test]
fn a_ref_is_not_saved_as_an_idea() {
    let (home, dir) = atlas();
    let reference = idea(&home, &dir, "Add dark mode");
    home.ravel(&dir, &["idea", &reference.to_lowercase()], "")
        .fails(2, &format!("ravel show {reference}"));
    assert_eq!(home.item_files("atlas").len(), 1);

    // Other names of the same shape are ordinary text.
    idea(&home, &dir, "JIRA-1234");
    assert_eq!(home.item_files("atlas").len(), 2);
}

#[test]
fn an_idea_needs_words_and_a_project() {
    let (home, dir) = atlas();
    home.ravel(&dir, &["idea", "  "], "")
        .fails(2, "title is empty");
    home.ravel(&dir, &["idea", "one\ntwo"], "")
        .fails(2, "single line");
    assert!(home.item_files("atlas").is_empty());

    let elsewhere = home.dir("dev/other");
    home.ravel(&elsewhere, &["idea", "Add dark mode"], "")
        .fails(2, "no project is bound");
    let saved = home.ravel(
        &elsewhere,
        &["idea", "-p", "atlas", "Add dark mode", "--json"],
        "",
    );
    assert_eq!(saved.json()["project"], "atlas");
}
