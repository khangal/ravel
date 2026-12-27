//! Views across every project: `ravel projects` and `ravel review --all`.

mod common;

use common::TestHome;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const OLD: &str = "2026-12-01T00:00:00Z";

/// Write item `n` with the given title. An empty date leaves review_on out.
fn item(
    home: &TestHome,
    slug: &str,
    n: u32,
    kind: &str,
    status: &str,
    review_on: &str,
    title: &str,
) -> String {
    let id = format!("019b1234-aaaa-7000-8000-{n:012}");
    let date = if review_on.is_empty() {
        String::new()
    } else {
        format!("review_on: \"{review_on}\"\n")
    };
    let content = format!(
        "---\nversion: 1\nid: \"{id}\"\nkind: {kind}\nstatus: {status}\ncreated: \"{OLD}\"\n{date}---\n# {title}\n"
    );
    home.write_item(slug, &id, &content);
    id
}

/// Three projects: two with due work, one without.
fn world() -> TestHome {
    let home = TestHome::new();
    for slug in ["iris", "atlas", "quiet"] {
        home.project(slug);
    }
    item(
        &home,
        "atlas",
        1,
        "follow_up",
        "open",
        "2026-12-30",
        "check error rate",
    );
    item(
        &home,
        "atlas",
        2,
        "follow_up",
        "open",
        "2027-01-15",
        "later",
    );
    item(
        &home,
        "atlas",
        3,
        "follow_up",
        "done",
        "2026-12-01",
        "finished",
    );
    item(&home, "atlas", 4, "decision", "open", "", "keep blue");
    item(
        &home,
        "iris",
        5,
        "follow_up",
        "open",
        "2026-12-20",
        "renew certificate",
    );
    item(&home, "iris", 6, "inbox", "open", "", "loose remark");
    home
}

fn json_at(home: &TestHome, now: &str, args: &[&str]) -> Value {
    home.ravel_at(now, Path::new("/"), args).json()
}

#[test]
fn projects_lists_every_project_with_counts_and_folders() {
    let home = world();
    let dir = |slug: &str| json!([home.home().join("dev").join(slug)]);
    assert_eq!(
        json_at(&home, NOW, &["projects", "--json"]),
        json!({
            "as_of": "2026-12-30",
            "projects": [
                {"project": "atlas", "due": 1, "open": 3, "paths": dir("atlas")},
                {"project": "iris", "due": 2, "open": 2, "paths": dir("iris")},
                {"project": "quiet", "due": 0, "open": 0, "paths": dir("quiet")},
            ],
            "unreadable": [],
        })
    );
    let text = home.ravel_at(NOW, Path::new("/"), &["projects"]);
    assert_eq!(text.code, 0);
    assert_eq!(
        text.stdout,
        "PROJECT  DUE  OPEN  FOLDERS\n\
         atlas      1     3  ~/dev/atlas\n\
         iris       2     2  ~/dev/iris\n\
         quiet      0     0  ~/dev/quiet\n"
    );
}

#[test]
fn projects_without_a_folder_here_are_still_listed() {
    let home = world();
    fs::remove_file(home.config().join("config.toml")).unwrap();
    let listed = json_at(&home, NOW, &["projects", "--json"]);
    assert_eq!(
        listed["projects"][0],
        json!({"project": "atlas", "due": 1, "open": 3, "paths": []})
    );
    assert!(
        home.ravel_at(NOW, Path::new("/"), &["projects"])
            .stdout
            .contains("(no folder on this machine)")
    );
}

#[test]
fn review_merges_due_items_from_every_project() {
    let home = world();
    let review = json_at(&home, NOW, &["review", "--all", "--json"]);
    let found: Vec<_> = review["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["project"].as_str().unwrap(), i["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        found,
        [
            ("iris", "renew certificate"),
            ("atlas", "check error rate"),
            ("iris", "loose remark")
        ]
    );
    assert_eq!(
        (&review["omitted"], &review["unreadable"]),
        (&json!(0), &json!([]))
    );
    assert_eq!(
        review["items"][0],
        json!({
            "project": "iris", "id": "019b1234-aaaa-7000-8000-000000000005", "kind": "follow_up",
            "title": "renew certificate", "review_on": "2026-12-20",
        })
    );

    // The day before, only what was already due.
    let tuesday = "2026-12-29T23:59:59+08:00[Asia/Ulaanbaatar]";
    let titles = json_at(&home, tuesday, &["review", "--all", "--json"]);
    assert!(!titles.to_string().contains("check error rate"));
}

#[test]
fn review_text_groups_by_project_and_is_not_capped() {
    let home = world();
    for n in 10..20 {
        item(
            &home,
            "quiet",
            n,
            "follow_up",
            "open",
            "",
            &format!("undated {n}"),
        );
    }
    let review = json_at(&home, NOW, &["review", "--all", "--json"]);
    assert_eq!(review["items"].as_array().unwrap().len(), 5);
    assert_eq!(review["omitted"], 8);

    let text = home
        .ravel_at(NOW, Path::new("/"), &["review", "--all"])
        .stdout;
    assert!(
        text.starts_with(
            "13 due on 2026-12-30\n\n\
             atlas\n  \
             2026-12-30  019b1234-aaaa-7000-8000-000000000001  check error rate\n\n\
             iris\n  \
             2026-12-20  019b1234-aaaa-7000-8000-000000000005  renew certificate\n  \
             inbox       019b1234-aaaa-7000-8000-000000000006  loose remark\n\n\
             quiet\n  \
             any day     019b1234-aaaa-7000-8000-000000000010  undated 10\n"
        ),
        "{text}"
    );
    assert_eq!(text.matches("undated").count(), 10);
}

#[test]
fn nothing_to_show_is_said_plainly() {
    let home = TestHome::new();
    let run = |args: &[&str]| home.ravel_at(NOW, Path::new("/"), args);
    assert_eq!(
        run(&["projects", "--json"]).json(),
        json!({"as_of": "2026-12-30", "projects": [], "unreadable": []})
    );
    assert!(run(&["projects"]).stdout.starts_with("No projects yet"));
    assert_eq!(
        run(&["review", "--all", "--json"]).json(),
        json!({"as_of": "2026-12-30", "items": [], "omitted": 0, "unreadable": []})
    );
    assert_eq!(
        run(&["review", "--all"]).stdout,
        "Nothing due on 2026-12-30\n"
    );
    assert!(
        !home.data().exists() && !home.config().exists(),
        "looking creates nothing"
    );
}

#[test]
fn a_broken_project_is_named_and_does_not_hide_the_others() {
    let home = world();
    home.write_item("atlas", "notes", "broken");
    fs::create_dir(home.data().join("projects/half-synced")).unwrap();
    fs::remove_dir_all(home.data().join("projects/quiet")).unwrap();
    fs::write(home.data().join("projects/.DS_Store"), "junk").unwrap();
    let names = json!(["atlas", "half-synced", "quiet"]);

    let review = home.ravel_at(NOW, Path::new("/"), &["review", "--all", "--json"]);
    assert_eq!(review.json()["unreadable"], names);
    assert_eq!(review.json()["items"][0]["title"], "renew certificate");
    for detail in ["notes.md", "half-synced", "quiet"] {
        assert!(
            review.stderr.contains(detail),
            "{detail}: {}",
            review.stderr
        );
    }
    let listed = json_at(&home, NOW, &["projects", "--json"]);
    assert_eq!(listed["unreadable"], names);
    assert_eq!(listed["projects"].as_array().unwrap().len(), 1);
    for args in [&["projects"][..], &["review", "--all"]] {
        let text = home.ravel_at(NOW, Path::new("/"), args).stdout;
        assert!(
            text.ends_with("\nCould not read: atlas, half-synced, quiet\n"),
            "{text}"
        );
    }
}

#[test]
fn stored_titles_cannot_control_the_terminal() {
    let home = TestHome::new();
    home.project("atlas");
    item(
        &home,
        "atlas",
        1,
        "follow_up",
        "open",
        "",
        "red \u{1b}[31m bell \u{7} flip \u{202e}txt",
    );
    let text = home
        .ravel_at(NOW, Path::new("/"), &["review", "--all"])
        .stdout;
    assert!(
        text.contains("red \u{fffd}[31m bell \u{fffd} flip \u{fffd}txt"),
        "{text:?}"
    );
}

#[test]
fn review_across_projects_must_be_asked_for() {
    let home = world();
    home.ravel(&home.home(), &["review", "--json"], "")
        .fails(2, "--all");
    let atlas = home.home().join("dev/atlas");
    let context = home.ravel_at(NOW, &atlas, &["context", "--json"]).json();
    assert!(!context.to_string().contains("renew certificate"));
    assert_eq!(
        context["items"][0].get("project"),
        None,
        "the project briefing keeps its shape"
    );
}
