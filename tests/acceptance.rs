//! The deployment scenario from fixtures/README.md.

mod common;

use common::{BLUE, FIXTURE_ID, TestHome};
use serde_json::{Value, json};
use std::fs;

const TUESDAY: &str = "2026-12-29T09:00:00+08:00[Asia/Ulaanbaatar]";
const WEDNESDAY: &str = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
const THURSDAY: &str = "2026-12-31T09:00:00+08:00[Asia/Ulaanbaatar]";

#[test]
fn fixture_replay() {
    let home = TestHome::with_fixtures();
    let nested = home.home().join("dev/atlas/src");
    let context = |now| home.ravel_at(now, &nested, &["context", "--json"]).json();

    assert_eq!(context(TUESDAY)["items"], json!([]));

    let expected: Value = serde_json::from_str(include_str!("../fixtures/context.json")).unwrap();
    assert_eq!(context(WEDNESDAY), expected);
    assert_eq!(
        context(THURSDAY)["items"],
        expected["items"],
        "reading does not consume it"
    );

    for _ in 0..2 {
        let done = home
            .ravel(&nested, &["done", FIXTURE_ID, "--json"], "")
            .json();
        assert_eq!(
            done,
            json!({
            "id": FIXTURE_ID, "ref": "ATLAS-H6NW", "status": "done",
            "completed": done["completed"], "outcome": null,
            })
        );
    }
    assert_eq!(context(THURSDAY)["items"], json!([]));
}

#[test]
fn round_trip() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let other = home.project("other");

    // Monday: the agent saves the follow-up, then retries the same request.
    let first = home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    let retry = home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    let id = first["id"].as_str().unwrap().to_owned();
    assert_eq!(
        first,
        json!({"id": id, "ref": first["ref"], "project": "atlas", "created_new": true, "status": "open", "waiting_on": null, "review_on": "2026-12-30", "session": null})
    );
    assert_eq!(retry["id"], first["id"]);
    assert_eq!(retry["created_new"], false);
    assert_eq!(home.item_files("atlas").len(), 1);

    // Another process recovers the reason for keeping blue.
    let shown = home.ravel(&atlas, &["show", &id, "--json"], "").json();
    assert_eq!(shown["title"], "Review blue deployment before removal");
    assert_eq!(
        shown["body"],
        "Blue is the rollback target. Check green error rates before deciding whether to remove blue."
    );

    // Quiet on Tuesday, back on Wednesday.
    let context = |now, dir| home.ravel_at(now, dir, &["context", "--json"]).json();
    assert_eq!(context(TUESDAY, &atlas)["items"], json!([]));
    assert_eq!(context(WEDNESDAY, &atlas)["items"][0]["id"], first["id"]);

    // Nothing from Atlas leaks into another project.
    assert_eq!(
        context(WEDNESDAY, &other),
        json!({"project": "other", "as_of": "2026-12-30", "items": [], "omitted": 0, "waiting": 0})
    );
    home.ravel(&other, &["show", &id, "--json"], "")
        .fails(2, &id);
    home.ravel(&other, &["done", &id, "--json"], "")
        .fails(2, &id);

    // Changed content under the same key never overwrites the saved record.
    let path = &home.item_files("atlas")[0];
    let before = fs::read(path).unwrap();
    let changed = BLUE.replace("before removal", "right now");
    home.ravel(&atlas, &["capture", "--json"], &changed)
        .fails(2, &id);
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(home.item_files("atlas").len(), 1);

    home.ravel(&atlas, &["done", &id, "--json"], "").json();
    assert_eq!(context(THURSDAY, &atlas)["items"], json!([]));

    // A late retry must not look like a pending reminder.
    let late = home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    assert_eq!(
        (&late["created_new"], &late["status"]),
        (&json!(false), &json!("done"))
    );
}
