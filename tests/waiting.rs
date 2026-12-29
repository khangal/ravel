//! Follow-ups that wait for something, and the next step an item can name.

mod common;

use common::{Output, TestHome};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const NOW: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const DEPLOY: &str = "the 2.4 deploy";

struct Atlas {
    home: TestHome,
    dir: PathBuf,
}

impl Atlas {
    fn new() -> Self {
        let home = TestHome::new();
        let dir = home.project("atlas");
        Self { home, dir }
    }

    fn save(&self, input: Value) -> Output {
        self.home
            .ravel(&self.dir, &["capture", "--json"], &input.to_string())
    }

    /// Save a follow-up and return its ref.
    #[track_caller]
    fn follow_up(&self, title: &str, fields: Value) -> String {
        let mut input = json!({"kind": "follow_up", "title": title});
        for (name, value) in fields.as_object().unwrap() {
            input[name] = value.clone();
        }
        text(&self.save(input).json()["ref"])
    }

    fn edit(&self, reference: &str, change: Value) -> Output {
        let args = ["edit", reference, "--json"];
        self.home.ravel(&self.dir, &args, &change.to_string())
    }

    fn at(&self, now: &str, args: &[&str]) -> Output {
        self.home.ravel_at(now, &self.dir, args)
    }

    fn context(&self) -> Value {
        self.at(NOW, &["context", "--json"]).json()
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn titles(view: &Value) -> Vec<&str> {
    let items = view["items"].as_array().unwrap();
    items.iter().map(|i| i["title"].as_str().unwrap()).collect()
}

#[test]
fn an_item_that_waits_without_a_date_is_counted_but_not_brought_up() {
    let atlas = Atlas::new();
    atlas.follow_up("check retries", json!({"waiting_on": DEPLOY}));
    atlas.follow_up("undated", json!({}));

    let context = atlas.context();
    assert_eq!(titles(&context), ["undated"]);
    assert_eq!(context["waiting"], 1);
    assert_eq!(context["omitted"], 0, "waiting items are not due");
    let review = atlas.at(NOW, &["review", "--all", "--json"]).json();
    assert_eq!(titles(&review), ["undated"]);
    assert_eq!(review["waiting"], 1);
    assert!(
        atlas
            .at(NOW, &["review", "--all"])
            .stdout
            .ends_with("\nWaiting without a date: atlas 1\n")
    );
    let projects = atlas.at(NOW, &["projects", "--json"]).json();
    assert_eq!(projects["projects"][0]["due"], 1);
    assert_eq!(projects["projects"][0]["open"], 2);
}

#[test]
fn a_date_is_the_day_to_check_again() {
    let atlas = Atlas::new();
    atlas.follow_up(
        "check retries",
        json!({"waiting_on": DEPLOY, "review_on": "2026-12-31"}),
    );
    let context = atlas.context();
    assert_eq!(titles(&context), Vec::<&str>::new());
    assert_eq!(context["waiting"], 0, "it comes up by itself");

    let thursday = "2026-12-31T09:00:00+08:00[Asia/Ulaanbaatar]";
    let context = atlas.at(thursday, &["context", "--json"]).json();
    assert_eq!(titles(&context), ["check retries"]);
    assert_eq!(context["items"][0]["waiting_on"], DEPLOY);
    assert_eq!(
        context["items"][0]["wait_over"], false,
        "the day has come, but the deploy may not have happened"
    );
}

#[test]
fn an_item_comes_back_when_the_one_it_waits_for_is_done() {
    let atlas = Atlas::new();
    let first = atlas.follow_up("ship 2.4", json!({"review_on": "9999-01-01"}));
    atlas.follow_up("no date", json!({"waiting_on": first}));
    atlas.follow_up(
        "far date",
        json!({"waiting_on": first, "review_on": "2027-06-01"}),
    );
    assert_eq!(titles(&atlas.context()), Vec::<&str>::new());
    assert_eq!(atlas.context()["waiting"], 1);

    let run = |args: &[&str]| atlas.home.ravel(&atlas.dir, args, "").json();
    run(&["done", &first, "--json"]);
    let context = atlas.context();
    assert_eq!(titles(&context), ["far date", "no date"]);
    assert_eq!(context["waiting"], 0);
    for item in context["items"].as_array().unwrap() {
        assert_eq!(item["waiting_on"], first);
        assert_eq!(item["wait_over"], true);
    }

    run(&["reopen", &first, "--json"]);
    assert_eq!(titles(&atlas.context()), Vec::<&str>::new());
}

#[test]
fn an_item_can_wait_for_one_in_another_project() {
    let atlas = Atlas::new();
    let iris = atlas.home.project("iris");
    let input = r#"{"kind": "follow_up", "title": "secret of iris"}"#;
    let other = atlas.home.ravel(&iris, &["capture", "--json"], input);
    let other = text(&other.json()["ref"]);
    atlas.follow_up("after iris", json!({"waiting_on": other}));
    assert_eq!(atlas.context()["waiting"], 1);
    assert!(!atlas.context().to_string().contains("secret"));

    atlas
        .home
        .ravel(&iris, &["done", &other, "--json"], "")
        .json();
    assert_eq!(titles(&atlas.context()), ["after iris"]);
    assert!(!atlas.context().to_string().contains("secret"));
}

#[test]
fn the_name_of_an_item_is_checked_when_it_is_saved() {
    let atlas = Atlas::new();
    let first = atlas.follow_up("ship 2.4", json!({}));
    let waiting = atlas.follow_up("next", json!({"waiting_on": first.to_lowercase()}));
    let show = |reference: &str| {
        let args = ["show", reference, "--json"];
        atlas.home.ravel(&atlas.dir, &args, "").json()
    };
    assert_eq!(show(&waiting)["waiting_on"], first, "written the usual way");

    // A typo would wait forever.
    let missing = json!({"kind": "follow_up", "title": "x", "waiting_on": "ATLAS-0000"});
    atlas.save(missing).fails(2, "no item ATLAS-0000");
    atlas
        .edit(&waiting, json!({"waiting_on": "ATLAS-0000"}))
        .fails(2, "no item ATLAS-0000");
    atlas
        .edit(&waiting, json!({"waiting_on": waiting}))
        .fails(2, "cannot wait for itself");
    assert_eq!(show(&waiting)["waiting_on"], first);

    let full = atlas.home.item_files("atlas")[0].clone();
    let full = full.file_stem().unwrap().to_str().unwrap();
    atlas
        .edit(&waiting, json!({"waiting_on": full}))
        .fails(2, "by its ref");

    // Other trackers use names of the same shape, and words can look like codes.
    for plain in ["LINEAR-1234", "pre-beta", "Anna", "after ATLAS-0000"] {
        atlas.edit(&waiting, json!({"waiting_on": plain})).json();
        assert_eq!(show(&waiting)["waiting_on"], plain);
    }
}

#[test]
fn a_blocker_that_disappeared_is_reported_and_blocks_nothing_else() {
    let atlas = Atlas::new();
    let first = atlas.follow_up("ship 2.4", json!({}));
    let path = atlas.home.item_files("atlas").remove(0);
    let waiting = atlas.follow_up("after it", json!({"waiting_on": first}));
    atlas.follow_up("unrelated", json!({}));
    fs::remove_file(path).unwrap();

    let out = atlas.at(NOW, &["context", "--json"]);
    assert_eq!(titles(&out.json()), ["unrelated"]);
    assert_eq!(out.json()["waiting"], 1);
    for part in [&waiting, &first, "no item"] {
        assert!(out.stderr.contains(part), "{part} not in {}", out.stderr);
    }
}

#[test]
fn a_retry_with_the_same_wait_is_the_same_request() {
    let atlas = Atlas::new();
    let first = atlas.follow_up("ship 2.4", json!({}));
    let mut input = json!({
        "kind": "follow_up", "title": "after it", "key": "k",
        "waiting_on": first.to_lowercase(), "next": " read the log ",
    });
    let saved = atlas.save(input.clone()).json();
    assert_eq!(saved["waiting_on"], first);
    let retry = atlas.save(input.clone()).json();
    assert_eq!(
        (&retry["id"], &retry["created_new"]),
        (&saved["id"], &json!(false))
    );
    input["next"] = json!("something else");
    atlas.save(input).fails(2, "different content");
}

#[test]
fn both_fields_can_be_changed_and_cleared() {
    let atlas = Atlas::new();
    let item = atlas.follow_up("check retries", json!({}));
    let changed = atlas
        .edit(&item, json!({"next": "read the log", "waiting_on": DEPLOY}))
        .json();
    assert_eq!(changed["changed"], json!(["next", "waiting_on"]));
    assert_eq!(changed["waiting_on"], DEPLOY);
    let file = fs::read_to_string(&atlas.home.item_files("atlas")[0]).unwrap();
    assert!(
        file.contains("\nnext: \"read the log\"\nwaiting_on: \"the 2.4 deploy\"\n"),
        "{file}"
    );
    assert_eq!(titles(&atlas.context()), Vec::<&str>::new());

    atlas
        .edit(&item, json!({"kind": "decision"}))
        .fails(2, "waiting_on needs kind follow_up");
    let cleared = atlas.edit(&item, json!({"waiting_on": null})).json();
    assert_eq!(cleared["changed"], json!(["waiting_on"]));
    assert_eq!(titles(&atlas.context()), ["check retries"]);
    assert_eq!(atlas.context()["items"][0]["next"], "read the log");

    atlas
        .home
        .ravel(&atlas.dir, &["done", &item, "--json"], "")
        .json();
    atlas
        .edit(&item, json!({"waiting_on": DEPLOY}))
        .fails(2, "ravel reopen");
}

#[test]
fn unusable_values_are_refused() {
    let atlas = Atlas::new();
    for (fields, needle) in [
        (json!({"next": " "}), "next is empty"),
        (json!({"next": "a\nb"}), "next must be a single line"),
        (json!({"waiting_on": ""}), "waiting_on is empty"),
        (
            json!({"waiting_on": "a\u{1b}b"}),
            "waiting_on must be a single line",
        ),
        (json!({"waiting_on": 7}), "invalid"),
        (
            json!({"kind": "inbox", "waiting_on": DEPLOY}),
            "waiting_on needs kind follow_up",
        ),
    ] {
        let mut input = json!({"kind": "follow_up", "title": "x"});
        for (name, value) in fields.as_object().unwrap() {
            input[name] = value.clone();
        }
        atlas.save(input).fails(2, needle);
    }
    assert_eq!(atlas.home.item_files("atlas").len(), 0);
}

#[test]
fn a_person_sees_the_next_step_and_the_wait() {
    let atlas = Atlas::new();
    let id = |n: u32| format!("019b1234-aaaa-7000-8000-{n:012}");
    let write = |n: u32, status: &str, fields: &str, title: &str| {
        let content = format!(
            "---\nversion: 1\nid: \"{}\"\nkind: follow_up\nstatus: {status}\n\
             created: \"2026-12-01T00:00:00Z\"\n{fields}---\n# {title}\n",
            id(n)
        );
        atlas.home.write_item("atlas", &id(n), &content);
    };
    write(1, "done", "", "ship 2.4");
    write(2, "open", "waiting_on: ATLAS-0001\n", "remove the flag");
    write(
        3,
        "open",
        "next: \"read \\e[31mthe log\"\n",
        "check retries",
    );
    write(
        4,
        "open",
        "waiting_on: Bob\nreview_on: 2027-01-04\n",
        "sign off",
    );
    write(
        5,
        "open",
        "waiting_on: the 2.5 deploy\nnext: compare counts\n",
        "compare",
    );

    assert_eq!(
        atlas.at(NOW, &["list"]).stdout,
        "4 open in atlas, 2 due on 2026-12-30\n\n\
         Due\n  \
         any day     ATLAS-0002  remove the flag\n              \
         waited for ATLAS-0001, which is done\n  \
         any day     ATLAS-0003  check retries\n              \
         next: read \u{fffd}[31mthe log\n\n\
         Upcoming\n  \
         2027-01-04  ATLAS-0004  sign off\n              \
         waiting for Bob\n\n\
         Waiting\n  \
         no date     ATLAS-0005  compare\n              \
         waiting for the 2.5 deploy\n              \
         next: compare counts\n"
    );
    let review = atlas.at(NOW, &["review", "--all"]).stdout;
    assert!(review.contains("next: read"), "{review}");
    assert!(review.contains("which is done"), "{review}");
}

#[test]
fn long_values_are_shortened_only_in_listings() {
    let atlas = Atlas::new();
    let long = "Ө".repeat(161);
    let item = atlas.follow_up("x", json!({"next": long}));
    let short = format!("{}…", "Ө".repeat(159));
    assert_eq!(atlas.context()["items"][0]["next"], short);
    let shown = atlas
        .home
        .ravel(Path::new("/"), &["show", &item, "--json"], "")
        .json();
    assert_eq!(shown["next"], long);
}

#[test]
fn versions_that_differ_only_in_the_new_fields_say_so() {
    let atlas = Atlas::new();
    let item = atlas.follow_up("x", json!({"next": "one", "waiting_on": DEPLOY}));
    let path = atlas.home.item_files("atlas").remove(0);
    let stem = path.file_stem().unwrap().to_str().unwrap();
    let other = fs::read_to_string(&path)
        .unwrap()
        .replace("next: \"one\"", "next: \"two\"")
        .replace("2.4", "2.5");
    atlas
        .home
        .write_item("atlas", &format!("{stem} (conflicted copy)"), &other);
    let args = ["resolve", &item, "--json"];
    let out = atlas.home.ravel(&atlas.dir, &args, "").json();
    assert_eq!(out["differs"], json!(["next", "waiting_on"]));
}
