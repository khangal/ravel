//! Commands named after what they are for: singular saves, plural lists, and
//! a command that takes a ref works on tasks and ideas alike.

mod common;

use common::TestHome;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const WEDNESDAY: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const MONDAY: &str = "2027-01-04T09:00:00+08:00[Asia/Ulaanbaatar]";

fn atlas() -> (TestHome, PathBuf) {
    let home = TestHome::new();
    let dir = home.project("atlas");
    (home, dir)
}

/// Save with `task` or `idea` and return the ref.
#[track_caller]
fn save(home: &TestHome, dir: &Path, args: &[&str]) -> String {
    let args = [args, &["--json"]].concat();
    let saved = home.ravel(dir, &args, "").json();
    saved["ref"].as_str().unwrap().to_owned()
}

fn titles(listed: &Value) -> Vec<&str> {
    let items = listed["items"].as_array().unwrap().iter();
    items.map(|item| item["title"].as_str().unwrap()).collect()
}

#[test]
fn a_task_is_saved_in_a_few_words() {
    let (home, dir) = atlas();
    let args = ["task", "rotate", "the", "log", "--review-on", "2027-01-04"];
    let out = home.ravel_at(WEDNESDAY, &dir, &args);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.starts_with("Saved ATLAS-"), "{}", out.stdout);
    assert!(
        out.stdout
            .ends_with(" as a task: rotate the log\nIt comes up on 2027-01-04.\n"),
        "{}",
        out.stdout
    );
    let listed = home.ravel_at(WEDNESDAY, &dir, &["tasks", "--json"]).json();
    assert_eq!(titles(&listed), ["rotate the log"]);
    assert_eq!(listed["items"][0]["kind"], "task");
    assert_eq!(listed["items"][0]["review_on"], "2027-01-04");
    assert_eq!(listed["items"][0]["due"], false);
}

#[test]
fn a_task_without_a_date_says_when_it_comes_up() {
    let (home, dir) = atlas();
    let out = home.ravel(&dir, &["task", "Rotate the log"], "");
    assert!(
        out.stdout
            .ends_with("It has no date, so it comes up in every new session until it is done.\n"),
        "{}",
        out.stdout
    );
    home.ravel(&dir, &["task", "Rotate", "--review-on", "Monday"], "")
        .fails(2, "not a valid YYYY-MM-DD date");
    home.ravel(&dir, &["task", "--review-on", "2027-01-04"], "")
        .fails(2, "TEXT");
    assert_eq!(home.item_files("atlas").len(), 1);
}

#[test]
fn the_plural_lists_only_its_own_kind_and_saves_nothing() {
    let (home, dir) = atlas();
    save(&home, &dir, &["task", "Rotate the log"]);
    save(&home, &dir, &["idea", "Add dark mode"]);
    let list = |name: &str| home.ravel(&dir, &[name, "--json"], "").json();
    assert_eq!(titles(&list("tasks")), ["Rotate the log"]);
    assert_eq!(titles(&list("ideas")), ["Add dark mode"]);
    // Leaving out the text is a slip that has one sensible meaning.
    assert_eq!(list("task"), list("tasks"));
    assert_eq!(list("idea"), list("ideas"));

    for args in [["tasks", "Rotate"], ["ideas", "Rotate"]] {
        home.ravel(&dir, &args, "").fails(2, "unexpected argument");
    }
    home.ravel(&dir, &["task", "list"], "")
        .fails(2, "run ravel tasks");
    home.ravel(&dir, &["idea", "list"], "")
        .fails(2, "run ravel ideas");
    assert_eq!(home.item_files("atlas").len(), 2);
}

#[test]
fn people_read_task_and_the_files_keep_the_word_that_older_versions_know() {
    let (home, dir) = atlas();
    let reference = save(&home, &dir, &["task", "Rotate the log"]);
    let file = fs::read_to_string(&home.item_files("atlas")[0]).unwrap();
    assert!(file.contains("\nkind: follow_up\n"), "{file}");

    let text = home.ravel(&dir, &["show", &reference], "").stdout;
    assert!(text.contains("  kind        task\n"), "{text}");
    let shown = home.ravel(&dir, &["show", &reference, "--json"], "").json();
    assert_eq!(shown["kind"], "task");

    // Both words are understood, so old instructions keep working.
    for kind in ["task", "follow_up"] {
        let input = json!({"kind": kind, "title": "Same", "key": "same"}).to_string();
        home.ravel(&dir, &["capture", "--json"], &input).json();
        let input = json!({"kind": kind}).to_string();
        let edited = home.ravel(&dir, &["edit", &reference, "--json"], &input);
        assert_eq!(edited.json()["changed"], json!([]));
    }
    assert_eq!(home.item_files("atlas").len(), 2);
}

#[test]
fn due_shows_this_project_or_all_of_them() {
    let (home, dir) = atlas();
    let iris = home.project("iris");
    let day = ["--review-on", "2027-01-04"];
    let log = save(&home, &dir, &["task", "Rotate the log", day[0], day[1]]);
    save(&home, &iris, &["task", "Renew the domain", day[0], day[1]]);
    save(&home, &dir, &["idea", "Add dark mode"]);
    let wait = json!({"kind": "task", "title": "Check retries", "waiting_on": "the deploy"});
    home.ravel(&dir, &["capture", "--json"], &wait.to_string())
        .json();

    let text = home.ravel_at(MONDAY, &dir, &["due"]).stdout;
    assert_eq!(
        text,
        format!(
            "1 due in atlas on 2027-01-04\n\n  2027-01-04  {log}  Rotate the log\n\n\
             Waiting without a date: 1\n"
        )
    );
    let text = home.ravel_at(WEDNESDAY, &iris, &["due"]).stdout;
    assert_eq!(text, "Nothing due in iris on 2026-12-30\n");

    let due = home.ravel_at(MONDAY, &dir, &["due", "--json"]).json();
    assert_eq!(titles(&due), ["Rotate the log"]);
    let all = home
        .ravel_at(MONDAY, &dir, &["due", "--all", "--json"])
        .json();
    assert_eq!(titles(&all), ["Rotate the log", "Renew the domain"]);
    home.ravel(&dir, &["due", "--all", "-p", "iris"], "")
        .fails(2, "cannot be used with");
}

#[test]
fn due_without_a_project_says_what_to_do() {
    let (home, _) = atlas();
    let elsewhere = home.dir("dev/other");
    let out = home.ravel(&elsewhere, &["due"], "");
    assert_eq!(out.code, 0);
    assert_eq!(
        out.stdout,
        "No project is linked to this folder. Run ravel init NAME to link one, or ravel due --all \
         to see every project.\n"
    );
    let due = home.ravel(&elsewhere, &["due", "--json"], "").json();
    assert_eq!(due["project"], Value::Null);
}

#[test]
fn a_task_is_done_and_an_idea_is_dropped() {
    let (home, dir) = atlas();
    let task = save(&home, &dir, &["task", "Rotate the log"]);
    let idea = save(&home, &dir, &["idea", "Add dark mode"]);

    // The wrong word changes nothing and names the right one.
    home.ravel(&dir, &["done", &idea], "")
        .fails(2, &format!("run ravel drop {idea}"));
    home.ravel(&dir, &["drop", &task], "")
        .fails(2, &format!("run ravel done {task}"));

    let out = home.ravel_at(MONDAY, &dir, &["done", &task, "--outcome", "Weekly now"]);
    assert_eq!(out.stdout, format!("Closed {task}  Rotate the log\n"));
    let out = home.ravel_at(MONDAY, &dir, &["drop", &idea, "--reason", "Nobody asked"]);
    assert_eq!(out.stdout, format!("Dropped {idea}  Add dark mode\n"));

    let list = |args: &[&str]| home.ravel_at(MONDAY, &dir, args).stdout;
    assert_eq!(
        list(&["tasks", "--done"]),
        format!(
            "1 done in atlas\n\n  2027-01-04  {task}  Rotate the log\n              Weekly now\n"
        )
    );
    assert_eq!(
        list(&["ideas", "--dropped"]),
        format!(
            "1 dropped in atlas\n\n  2027-01-04  {idea}  Add dark mode\n              Nobody asked\n"
        )
    );
    assert_eq!(list(&["tasks"]), "No open tasks in atlas\n");

    let text = list(&["show", &idea]);
    assert!(text.contains("  status      dropped\n"), "{text}");
    let found = list(&["search", "dark"]);
    assert!(
        found.contains(&format!("  dropped     {idea}  Add dark mode (idea)\n")),
        "{found}"
    );

    let out = home.ravel(&dir, &["reopen", &idea], "");
    assert_eq!(out.stdout, format!("Reopened {idea}  Add dark mode\n"));
    let ideas = home.ravel(&dir, &["ideas", "--json"], "").json();
    assert_eq!(titles(&ideas), ["Add dark mode"]);
}

#[test]
fn a_reason_can_come_from_stdin_and_dropping_twice_is_safe() {
    let (home, dir) = atlas();
    let idea = save(&home, &dir, &["idea", "Add dark mode"]);
    let args = ["drop", &idea, "--json", "--reason", "-"];
    let dropped = home.ravel(&dir, &args, "Nobody asked\n").json();
    assert_eq!(dropped["status"], "done");
    assert_eq!(dropped["outcome"], "Nobody asked");
    assert_eq!(home.ravel(&dir, &args, "Nobody asked\n").json(), dropped);
    home.ravel(&dir, &args, "  ").fails(2, "reason is empty");
    home.ravel(&dir, &args, "Changed my mind")
        .fails(2, "different");
}

#[test]
fn the_old_names_still_work_but_help_does_not_show_them() {
    let (home, dir) = atlas();
    save(&home, &dir, &["task", "Rotate the log"]);
    let done = save(&home, &dir, &["task", "Old work"]);
    home.ravel(&dir, &["done", &done, "--json"], "").json();
    for (old, new) in [
        (&["list"][..], &["tasks"][..]),
        (&["list", "--json"], &["tasks", "--json"]),
        (&["list", "--done"], &["tasks", "--done"]),
        (&["context", "--json"], &["due", "--json"]),
        (&["review", "--all"], &["due", "--all"]),
        (&["review", "--all", "--json"], &["due", "--all", "--json"]),
    ] {
        let (old_out, new_out) = (
            home.ravel_at(MONDAY, &dir, old),
            home.ravel_at(MONDAY, &dir, new),
        );
        assert_eq!(old_out.code, 0, "{old:?}: {}", old_out.stderr);
        assert_eq!(old_out.stdout, new_out.stdout, "{old:?}");
    }
    let help = home.ravel(&dir, &["--help"], "").stdout;
    for old in ["  list ", "  context ", "  review "] {
        assert!(!help.contains(old), "{old:?} in {help}");
    }
    for new in [
        "  task ", "  tasks ", "  idea ", "  ideas ", "  due ", "  drop ",
    ] {
        assert!(help.contains(new), "{new:?} not in {help}");
    }
}
