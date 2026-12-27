//! `lb book` and `lb move` with the built program, in temp folders.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn lb(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lb"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// The JSON of a command that did its work (8: with something to look at).
fn did(dir: &Path, args: &[&str]) -> Value {
    let mut a = args.to_vec();
    a.push("--json");
    let out = lb(dir, &a);
    assert!(
        matches!(out.status.code(), Some(0 | 8)),
        "lb {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// What a refused command says; it must end with this code and change no file.
fn refused(dir: &Path, code: i32, args: &[&str]) -> String {
    let before = files(dir);
    let out = lb(dir, args);
    let says = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(code), "lb {args:?}: {says}");
    assert_eq!(files(dir), before, "lb {args:?} was refused and changed a file");
    says
}

/// Every file of the project but the stores.
fn files(dir: &Path) -> BTreeMap<String, String> {
    fn walk(top: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() && !p.ends_with(".git") {
                walk(top, &p, out);
            } else if p.is_file() {
                let name = p.strip_prefix(top).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// A collection with the books `loose` and `infra`.
fn collection() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let git = Command::new("git").args(["init", "-q"]).current_dir(p).status();
    assert!(git.unwrap().success());
    did(p, &["init"]);
    did(p, &["book", "new", "loose", "--about", "What fits no other book"]);
    did(p, &["book", "new", "infra", "--about", "Machines and secrets"]);
    d
}

fn add(p: &Path, book: &str, args: &[&str]) -> String {
    let mut a = vec!["-C", book, "add"];
    a.extend(args);
    did(p, &a)["key"].as_str().unwrap().to_string()
}

fn keys(p: &Path, book: &str) -> Vec<String> {
    let all = did(p, &["-C", book, "list", "--all"]);
    let keys = all.as_array().unwrap().iter();
    keys.map(|r| r["key"].as_str().unwrap().to_string()).collect()
}

fn checked(p: &Path) {
    for book in [".", "books/loose", "books/infra"] {
        assert_eq!(did(p, &["-C", book, "check"])["errors"], 0, "{book}");
    }
}

#[test]
fn a_book_is_made_and_listed() {
    let d = collection();
    let p = d.path();
    let text = "Port 8080 is taken by the tunnel.";
    add(p, "books/infra", &["--kind", "doc", "--title", "Ports", "--text", text]);
    let list = did(p, &["book"]);
    let (loose, infra) = (&list[0], &list[1]);
    assert_eq!(
        (&infra["name"], &infra["path"], &infra["about"]),
        (&json!("infra"), &json!("books/infra"), &json!("Machines and secrets"))
    );
    assert_eq!((&infra["here"], &infra["records"]), (&json!(true), &json!(1)));
    assert_ne!(loose["id"], infra["id"], "two books have two ids");
    assert_eq!(did(p, &["search", "tunnel"])["hits"][0]["key"], "infra:doc-ports");

    // A copy has the id of its book.
    let copy = tempfile::tempdir().unwrap();
    std::fs::copy(p.join("books/infra/lorebook.toml"), copy.path().join("lorebook.toml")).unwrap();
    let id = format!("id = {}", infra["id"]);
    assert!(files(copy.path())["lorebook.toml"].contains(&id));
    let text = String::from_utf8(lb(p, &["book"]).stdout).unwrap();
    assert!(
        text.starts_with("loose  What fits no other book  · 0 records · b-"),
        "{text}"
    );
}

#[test]
fn a_book_is_not_made_twice() {
    let d = collection();
    let p = d.path();
    let new = |name: &'static str| ["book", "new", name, "--about", "x"];
    assert!(refused(p, 6, &new("infra")).contains("is there already"));
    assert!(refused(p, 6, &new("a/b")).contains("a name is ASCII letters"));
    assert!(refused(p, 2, &["book", "new", "x", "--about", " "]).contains("--about"));
    std::fs::create_dir(p.join("books/found")).unwrap();
    assert!(refused(p, 6, &new("found")).contains("[[include]]"));

    // A book of another machine: a new one with its name would be another book.
    std::fs::remove_dir_all(p.join("books/infra")).unwrap();
    assert!(refused(p, 6, &new("infra")).contains("not on this machine"));
    let list = did(p, &["book"]);
    assert_eq!((&list[1]["here"], &list[1]["id"]), (&json!(false), &Value::Null));
}

#[test]
fn records_move_with_their_links_and_their_numbers() {
    let d = collection();
    let p = d.path();
    let infra = "books/infra";
    add(
        p,
        infra,
        &["--title", "Secrets stay in Keychain", "--text", "No secret in a file."],
    );
    add(p, infra, &["--title", "One tunnel", "--text", "The app starts it."]);
    let loose = "books/loose";
    add(p, loose, &["--title", "Stays", "--text", "Nothing to do with ports."]);
    add(
        p,
        loose,
        &["--title", "Ports by hand", "--text", "A person picks the port."],
    );
    let text = "In place of d-0002, and unlike d-0001 or decision 1. See infra:d-0002.";
    add(
        p,
        loose,
        &["--title", "Ports by rule", "--text", text, "--replaces", "d-0002"],
    );
    let before = did(p, &["show", "loose:d-0003"]);

    let says = refused(p, 6, &["move", "loose:d-0003", "--to", "infra"]);
    assert!(says.contains("add d-0002"), "{says}");
    let given = ["move", "loose:d-0003", "loose:d-0002", "--to", "infra"];
    let mut dry = given.to_vec();
    dry.push("--dry-run");
    let (was, plan) = (files(p), did(p, &dry));
    assert_eq!(files(p), was, "--dry-run writes nothing");
    let done = did(p, &given);
    assert_eq!(done["moves"], plan["moves"]);
    assert_eq!(
        done["moves"],
        json!([
            { "from": "loose:d-0002", "to": "infra:d-0003", "title": "Ports by hand" },
            { "from": "loose:d-0003", "to": "infra:d-0004", "title": "Ports by rule" },
        ])
    );
    assert_eq!(
        done["notes"],
        json!(["the text of infra:d-0004 names loose:d-0001, which stays"])
    );

    assert_eq!(keys(p, loose), ["d-0001"]);
    assert_eq!(keys(p, infra), ["d-0001", "d-0002", "d-0003", "d-0004"]);
    let (old, new) = (did(p, &["show", "infra:d-0003"]), did(p, &["show", "infra:d-0004"]));
    assert_eq!(
        (&old["record"]["state"], &old["record"]["replaced_by"]),
        (&json!("replaced"), &json!("d-0004"))
    );
    assert_eq!(new["record"]["replaces"], json!(["d-0003"]));
    assert_eq!(
        new["record"]["body"],
        "In place of d-0003, and unlike d-0001 or decision 1. See infra:d-0002."
    );
    for same in ["at", "author", "seq", "title"] {
        assert_eq!(new["record"][same], before["record"][same], "{same}");
    }
    checked(p);
    assert_eq!(did(p, &["search", "rule"])["hits"][0]["key"], "infra:d-0004");
}

#[test]
fn a_text_that_stays_is_named_when_its_record_moves() {
    let d = collection();
    let p = d.path();
    add(
        p,
        ".",
        &["--kind", "doc", "--title", "Tunnel", "--text", "It listens on 8080."],
    );
    add(p, ".", &["--title", "Watch the port", "--text", "As doc-tunnel says."]);
    let done = did(p, &["move", "doc-tunnel", "--to", "infra"]);
    assert_eq!(
        done["moves"][0]["from"], "doc-tunnel",
        "a record of this memory has no name before it"
    );
    assert_eq!(
        done["notes"],
        json!(["the text of d-0001 names what is infra:doc-tunnel now"])
    );
    assert_eq!(
        (keys(p, "."), keys(p, "books/infra")),
        (vec!["d-0001".into()], vec!["doc-tunnel".into()])
    );
    checked(p);
}

#[test]
fn a_move_that_fails_leaves_everything_as_it_was() {
    let d = collection();
    let p = d.path();
    let loose = "books/loose";
    let doc = |title: &str, text: &str| add(p, loose, &["--kind", "doc", "--title", title, "--text", text]);
    doc("First", "It goes first.");
    doc("Second", "It has no place.");
    // A folder where the second file has to be: the first one is written by then.
    let taken = p.join("books/infra/.lorebook/docs/second.md");
    std::fs::create_dir_all(&taken).unwrap();
    let given = ["move", "loose:doc-first", "loose:doc-second", "--to", "infra"];
    refused(p, 1, &given);
    assert_eq!(keys(p, loose), ["doc-first", "doc-second"]);
    assert!(keys(p, "books/infra").is_empty());
    std::fs::remove_dir(&taken).unwrap();
    did(p, &given);
    assert_eq!(keys(p, "books/infra"), ["doc-first", "doc-second"]);
    checked(p);
}

#[test]
fn a_conflict_goes_with_both_records() {
    let d = collection();
    let p = d.path();
    let loose = "books/loose";
    add(p, loose, &["--title", "Tabs", "--text", "Indent with tabs."]);
    add(p, loose, &["--title", "Spaces", "--text", "Indent with spaces."]);
    let link = did(
        p,
        &[
            "-C",
            loose,
            "conflict",
            "add",
            "d-0001",
            "d-0002",
            "--reason",
            "one indent",
        ],
    );
    let id = link["conflict"]["id"].as_str().unwrap();
    add(p, "books/infra", &["--title", "First", "--text", "It has number one."]);
    let says = refused(p, 6, &["move", "loose:d-0001", "--to", "infra"]);
    assert!(says.contains("add d-0002"), "{says}");
    refused(p, 6, &["move", &format!("loose:{id}"), "--to", "infra"]);
    did(p, &["move", "loose:d-0001", "loose:d-0002", "--to", "infra"]);
    let open = did(p, &["-C", "books/infra", "conflicts"]);
    let sides = &open["conflicts"][0]["sides"];
    assert_eq!(
        (&sides[0]["key"], &sides[1]["key"]),
        (&json!("d-0002"), &json!("d-0003"))
    );
    assert!(keys(p, loose).is_empty());
    assert_eq!(did(p, &["-C", loose, "conflicts", "--all"])["conflicts"], json!([]));
    checked(p);
}

#[test]
fn a_record_that_cannot_be_there_stays() {
    let d = collection();
    let p = d.path();
    let (loose, infra) = ("books/loose", "books/infra");
    let doc = |book: &str, text: &str| {
        add(
            p,
            book,
            &["--kind", "doc", "--slug", "ports", "--title", "Ports", "--text", text],
        )
    };
    doc(loose, "80 and 443.");
    doc(infra, "8080.");
    assert!(refused(p, 6, &["move", "loose:doc-ports", "--to", "infra"]).contains("has a doc-ports"));

    did(
        p,
        &["-C", loose, "area", "add", "net", "--title", "Net", "--about", "Net."],
    );
    add(p, loose, &["--area", "net", "--title", "In an area", "--text", "x"]);
    assert!(refused(p, 6, &["move", "loose:d-0001", "--to", "infra"]).contains("no area net"));
    std::fs::write(p.join("books/loose/a.txt"), "a").unwrap();
    add(p, loose, &["--ref", "a.txt", "--title", "With a file", "--text", "y"]);
    assert!(refused(p, 6, &["move", "loose:d-0002", "--to", "infra"]).contains("--no-refs"));

    let config = p.join("books/loose/lorebook.toml");
    let kind = "\n[kinds.log]\nfolder = \"logs\"\nkey = \"log-{number:04}\"\n";
    std::fs::write(&config, std::fs::read_to_string(&config).unwrap() + kind).unwrap();
    add(p, loose, &["--kind", "log", "--title", "Done", "--text", "z"]);
    assert!(refused(p, 6, &["move", "loose:log-0001", "--to", "infra"]).contains("no kind log"));
    checked(p);
}

#[test]
fn a_wrong_name_is_refused() {
    let d = collection();
    let p = d.path();
    add(p, "books/loose", &["--title", "One", "--text", "1"]);
    add(p, "books/infra", &["--title", "Two", "--text", "2"]);
    assert!(refused(p, 3, &["move", "loose:d-0001", "--to", "nowhere"]).contains("is not in lorebook.toml"));
    assert!(refused(p, 3, &["move", "loose:d-0009", "--to", "infra"]).contains("d-0009"));
    refused(p, 6, &["move", "loose:d-0001", "--to", "loose"]);
    refused(p, 2, &["move", "loose:d-0001", "infra:d-0001", "--to", "infra"]);
    refused(p, 2, &["move", "loose:d-0001"]);
    std::fs::remove_dir_all(p.join("books/infra")).unwrap();
    assert!(refused(p, 3, &["move", "loose:d-0001", "--to", "infra"]).contains("not on this machine"));
}
