//! Which project a directory belongs to, and what happens when none does.

mod common;

use common::{BLUE, FIXTURE_ID, TestHome};
use serde_json::json;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn init_is_repeatable() {
    let home = TestHome::new();
    let atlas = home.dir("dev/atlas");
    let first = home.ravel(&atlas, &["init", "atlas"], "");
    assert!(
        first.stdout.starts_with("Created project atlas"),
        "{}",
        first.stdout
    );
    let config = fs::read(home.config().join("config.toml")).unwrap();

    let again = home.ravel(&atlas, &["init", "atlas"], "");
    assert!(
        again.stdout.starts_with("Using existing project atlas"),
        "{}",
        again.stdout
    );
    assert_eq!(fs::read(home.config().join("config.toml")).unwrap(), config);
}

#[test]
fn one_project_can_span_checkouts() {
    let home = TestHome::new();
    let api = home.project("atlas");
    let web = home.dir("dev/atlas-web");
    assert_eq!(home.ravel(&web, &["init", "atlas"], "").code, 0);
    let id = home.ravel(&api, &["capture", "--json"], BLUE).json()["id"].clone();
    let shown = home
        .ravel(&web, &["show", id.as_str().unwrap(), "--json"], "")
        .json();
    assert_eq!(shown["id"], id);
}

#[test]
fn deepest_binding_wins_by_path_component() {
    let home = TestHome::new();
    home.project("outer");
    let inner = home.dir("dev/outer/packages/inner");
    assert_eq!(home.ravel(&inner, &["init", "inner"], "").code, 0);
    let project = |dir: &str| {
        home.ravel(&home.dir(dir), &["context", "--json"], "")
            .json()["project"]
            .clone()
    };
    assert_eq!(project("dev/outer/src"), "outer");
    assert_eq!(project("dev/outer/packages/inner/src"), "inner");
    assert_eq!(
        project("dev/outer-other"),
        json!(null),
        "a shared name prefix is not a parent"
    );
}

#[test]
fn a_symlinked_checkout_is_the_same_checkout() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    let link = home.home().join("shortcut");
    symlink(&atlas, &link).unwrap();
    assert_eq!(
        home.ravel(&link, &["context", "--json"], "").json()["project"],
        "atlas"
    );
}

#[test]
fn init_refuses_unsafe_or_conflicting_directories() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    home.ravel(&atlas, &["init", "other"], "")
        .fails(2, "already bound to project atlas");
    assert!(
        !home.items("other").exists(),
        "a refused init leaves nothing behind"
    );

    home.ravel(&home.home(), &["init", "everything"], "")
        .fails(2, "refusing to bind");
    home.ravel(&home.root, &["init", "everything"], "")
        .fails(2, "refusing to bind");
    home.ravel("/".as_ref(), &["init", "everything"], "")
        .fails(2, "refusing to bind");
    home.ravel(&home.items("atlas"), &["init", "store"], "")
        .fails(2, "overlaps the data store");
}

#[test]
fn slugs_cannot_escape_the_store() {
    let home = TestHome::new();
    let dir = home.dir("dev/x");
    for slug in [
        "../evil", "a/b", "..", ".", "", "Atlas", "-atlas", "atlas\n", "átlas",
    ] {
        home.ravel(&dir, &["init", "--", slug], "")
            .fails(2, "not a valid project slug");
        home.ravel(
            &dir,
            &["context", "--json", &format!("--project={slug}")],
            "",
        )
        .fails(2, "");
    }
    assert!(!home.data().exists());
}

#[test]
fn without_a_project_only_context_answers() {
    let home = TestHome::new();
    let dir = home.dir("dev/unbound");
    let context = home.ravel_at(
        "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]",
        &dir,
        &["context", "--json"],
    );
    assert_eq!(
        context.json(),
        json!({"project": null, "as_of": "2026-12-30", "items": [], "omitted": 0, "waiting": 0})
    );
    home.ravel(&dir, &["capture", "--json"], BLUE)
        .fails(2, "no project is bound");
    home.ravel(&dir, &["show", FIXTURE_ID, "--json"], "")
        .fails(2, "no project is bound");
    home.ravel(&dir, &["done", FIXTURE_ID, "--json"], "")
        .fails(2, "no project is bound");
    assert!(!home.data().exists(), "a refused write creates nothing");
}

#[test]
fn explicit_project_needs_no_binding() {
    let home = TestHome::with_fixtures();
    fs::remove_file(home.config().join("config.toml")).unwrap();
    let dir = home.dir("elsewhere");
    let shown = home
        .ravel(&dir, &["show", FIXTURE_ID, "--json", "-p", "atlas"], "")
        .json();
    assert_eq!(shown["project"], "atlas");
    home.ravel(&dir, &["context", "--json", "-p", "nope"], "")
        .fails(2, "no project named nope");
}

#[test]
fn a_bound_project_missing_from_the_store_is_not_an_empty_briefing() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    fs::remove_dir_all(home.data()).unwrap();
    home.ravel(&atlas, &["context", "--json"], "")
        .fails(1, "ravel init atlas");
}

#[test]
fn config_keeps_comments_symlinks_and_unknown_settings() {
    let home = TestHome::with_fixtures();
    let real = home.dir("dotfiles").join("ravel.toml");
    let link = home.config().join("config.toml");
    fs::write(
        &real,
        "# mine\nversion = 1\ncolor = \"blue\"\n\n[projects.atlas]\npaths = [\"~/dev/atlas\"]\n",
    )
    .unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&real, &link).unwrap();
    home.project("other");
    let saved = fs::read_to_string(&real).unwrap();
    assert!(
        saved.starts_with("# mine\nversion = 1\ncolor = \"blue\"\n\n[projects.atlas]"),
        "{saved}"
    );
    assert!(saved.contains("[projects.other]"), "{saved}");
    assert!(link.is_symlink());
}

#[test]
fn config_problems_are_reported() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let config = home.config().join("config.toml");
    let with = |text: &str| {
        fs::write(&config, text).unwrap();
        home.ravel(&atlas, &["context", "--json"], "")
    };
    with("version = 2\n").fails(1, "version must be 1");
    with("not toml").fails(1, "invalid config");
    with("version = 1\n[projects.atlas]\npaths = [\"dev/atlas\"]\n").fails(1, "must be absolute");
    with("version = 1\n[projects.a]\npaths = [\"~/dev/atlas\"]\n[projects.b]\npaths = [\"~/dev/../dev/atlas\"]\n")
        .fails(1, "bound to both a and b");

    let out = with("version = 1\n[projects.atlas]\npaths = [\"~/gone\", \"~/dev/atlas\"]\n");
    assert_eq!(out.json()["project"], "atlas");
    assert!(
        out.stderr.contains("ignoring missing directory ~/gone"),
        "{}",
        out.stderr
    );
}

#[test]
fn symlinks_cannot_lead_out_of_the_store() {
    let home = TestHome::with_fixtures();
    let atlas = home.home().join("dev/atlas");
    let secret = home.home().join("secret.md");
    let item = home.items("atlas").join(format!("{FIXTURE_ID}.md"));
    fs::rename(&item, &secret).unwrap();
    symlink(&secret, &item).unwrap();
    home.ravel(&atlas, &["show", FIXTURE_ID, "--json"], "")
        .fails(1, "not a regular file");
    home.ravel(&atlas, &["done", FIXTURE_ID, "--json"], "")
        .fails(1, "not a regular file");
    home.ravel(&atlas, &["context", "--json"], "")
        .fails(1, "not a regular file");

    let items = home.items("atlas");
    fs::remove_dir_all(&items).unwrap();
    symlink(home.dir("outside"), &items).unwrap();
    home.ravel(&atlas, &["capture", "--json"], BLUE)
        .fails(1, "not a real directory");
    assert_eq!(fs::read_dir(home.dir("outside")).unwrap().count(), 0);
}

#[test]
fn saved_files_are_private() {
    let home = TestHome::new();
    let atlas = home.project("atlas");
    home.ravel(&atlas, &["capture", "--json"], BLUE).json();
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home.data()), 0o700);
    assert_eq!(mode(&home.items("atlas")), 0o700);
    assert_eq!(mode(&home.item_files("atlas")[0]), 0o600);
    assert_eq!(mode(&home.config().join("config.toml")), 0o600);
}
