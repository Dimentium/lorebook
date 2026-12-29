//! `--extra` and `--prefer-extra` on lb list, lb search and lb context, in a temp folder.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn lb(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lb"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = lb(dir, args);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "lb {args:?}: {err}");
    String::from_utf8(out.stdout).unwrap()
}

/// The keys of the records in an answer, with `--json`.
fn keys(dir: &Path, args: &[&str]) -> Vec<String> {
    let v: Value = serde_json::from_str(&ok(dir, &[args, &["--json"]].concat())).unwrap();
    let rows = [&v["hits"], &v["pieces"], &v].into_iter().find_map(Value::as_array);
    let key = |r: &Value| r["key"].as_str().unwrap().to_string();
    rows.unwrap().iter().map(key).collect()
}

/// Two decisions here, the second with fields, and one with fields in the book infra.
fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let git = Command::new("git").args(["init", "-q"]).current_dir(p).status();
    assert!(git.unwrap().success());
    ok(p, &["init"]);
    ok(p, &["book", "new", "infra", "--about", "Machines"]);
    ok(p, &["add", "--title", "Deploy by train", "--text", "Deploy at noon."]);
    let fields = [
        "--extra",
        "ticket=SHOP-12",
        "--extra",
        "tag=seats",
        "--extra",
        "tag=pay",
    ];
    let add = ["add", "--title", "Payment waits", "--text", "It waits for a deploy."];
    ok(p, &[&add[..], &fields].concat());
    let add = ["add", "--title", "Machines", "--text", "Every deploy has a machine."];
    ok(&p.join("books/infra"), &[&add[..], &["--extra", "tag=seats"]].concat());
    d
}

#[test]
fn records_are_chosen_by_their_extra_fields() {
    let d = project();
    let p = d.path();
    let list = |more: &[&str]| keys(p, &[&["list"], more].concat());
    assert_eq!(list(&[]), ["d-0001", "d-0002"]);
    assert_eq!(list(&["--extra", "ticket=SHOP-12"]), ["d-0002"]);
    assert_eq!(list(&["--extra", "tag=pay", "--extra", "tag=seats"]), ["d-0002"]);
    assert!(list(&["--extra", "ticket=SHOP-1"]).is_empty());
    let text = ok(p, &["list", "--extra", "tag=pay"]);
    assert!(text.contains("d-0002") && !text.contains("d-0001"), "{text}");

    let search = ["search", "deploy", "--extra", "tag=seats"];
    let mut found = keys(p, &search);
    found.sort();
    assert_eq!(found, ["d-0002", "infra:d-0001"]);
    assert!(!ok(p, &search).contains("d-0001#1 Deploy by train"));
    assert_eq!(
        ok(p, &["search", "deploy", "--extra", "tag=none"]).trim(),
        "nothing found"
    );

    let context = ["context", "--query", "deploy", "--extra", "tag=seats"];
    let mut found = keys(p, &context);
    found.sort();
    assert_eq!(found, ["d-0002", "infra:d-0001"]);
    assert!(!ok(p, &context).contains("Deploy by train"));
}

#[test]
fn preferred_records_come_first_and_the_others_stay() {
    let d = project();
    let p = d.path();
    let search = ["search", "deploy"];
    let context = ["context", "--query", "deploy"];
    assert_eq!(keys(p, &search)[0], "d-0001");
    for ask in [&search[..], &context] {
        let prefer = |field: &str| keys(p, &[ask, &["--prefer-extra", field]].concat());
        assert_eq!(prefer("tag=none"), keys(p, ask));
        let found = prefer("ticket=SHOP-12");
        assert_eq!((found.len(), found[0].as_str()), (3, "d-0002"), "{ask:?}");
    }
    let one = |field| keys(p, &["search", "deploy", "--limit", "1", "--prefer-extra", field]);
    assert_eq!(one("ticket=SHOP-12"), ["d-0002"]);
    let text = ok(p, &["search", "deploy", "--prefer-extra", "ticket=SHOP-12"]);
    assert!(text.starts_with("d-0002#1"), "{text}");
}

#[test]
fn pending_records_of_other_branches_are_chosen_too() {
    let d = project();
    let p = d.path();
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let done = Command::new("git").args(who).args(args).current_dir(p).status();
        assert!(done.unwrap().success(), "git {args:?}");
    };
    git(&["checkout", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "memory"]);
    git(&["checkout", "-q", "-b", "side"]);
    ok(p, &["add", "--title", "Lamps", "--text", "Lamps glow."]);
    let add = ["add", "--title", "Signals", "--text", "Some lamps blink."];
    ok(p, &[&add[..], &["--extra", "tag=night"]].concat());
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "more"]);
    git(&["checkout", "-q", "main"]);
    let pending = |more: &[&str]| keys(p, &[&["search", "lamps", "--pending"], more].concat());
    assert_eq!(pending(&[]), ["side:d-0003", "side:d-0004"]);
    assert_eq!(pending(&["--extra", "tag=night"]), ["side:d-0004"]);
    assert_eq!(
        pending(&["--prefer-extra", "tag=night"]),
        ["side:d-0004", "side:d-0003"]
    );
}

#[test]
fn a_field_that_cannot_be_asked_for_is_refused() {
    let d = project();
    let p = d.path();
    for field in ["ticket", "ticket=", "=x", "a b=x", "title=x"] {
        for args in [
            &["list", "--extra", field][..],
            &["search", "deploy", "--extra", field],
            &["search", "deploy", "--prefer-extra", field],
            &["context", "--query", "deploy", "--extra", field],
            &["context", "--query", "deploy", "--prefer-extra", field],
        ] {
            assert_eq!(lb(p, args).status.code(), Some(2), "{args:?}");
        }
    }
    let list = lb(p, &["list", "--prefer-extra", "tag=pay"]);
    assert_eq!(list.status.code(), Some(2), "a list has no ranking");
}
