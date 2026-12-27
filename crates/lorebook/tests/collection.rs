//! `lb check --books`, `lb renumber --books` and `lb merge-config`: a collection in two clones,
//! in temp folders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn lb(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lb"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// The JSON of a command that ends with this code.
fn ends(dir: &Path, code: i32, args: &[&str]) -> Value {
    let mut a = args.to_vec();
    a.push("--json");
    let out = lb(dir, &a);
    let text = String::from_utf8(out.stdout).unwrap();
    let errors = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(code), "lb {args:?}: {text}{errors}");
    serde_json::from_str(&text).unwrap()
}

fn did(dir: &Path, args: &[&str]) -> Value {
    ends(dir, 0, args)
}

/// What a refused command says; it changes no file and leaves the index as it was.
fn refused(dir: &Path, code: i32, args: &[&str]) -> String {
    let index = |d: &Path| git(d, &["ls-files", "-s"]).stdout;
    let before = (files(dir), index(dir));
    let says = ends(dir, code, args)["error"].as_str().unwrap().to_string();
    assert_eq!((files(dir), index(dir)), before, "lb {args:?} was refused: {says}");
    says
}

fn git(dir: &Path, args: &[&str]) -> Output {
    let who = ["user.name=t", "user.email=t@example.invalid", "commit.gpgsign=false"];
    Command::new("git")
        .args(who.iter().flat_map(|w| ["-c", w]))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn g(dir: &Path, args: &[&str]) -> String {
    let out = git(dir, args);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {errors}");
    String::from_utf8(out.stdout).unwrap()
}

fn save(dir: &Path, message: &str) {
    g(dir, &["add", "-A"]);
    g(dir, &["commit", "-qm", message]);
}

/// Every file below a folder but those of git.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let (mut out, mut folders) = (BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(d) = folders.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() && !p.ends_with(".git") {
                folders.push(p);
            } else if p.is_file() {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn add(dir: &Path, title: &str, more: &[&str]) {
    let mut a = vec!["add", "--title", title];
    a.extend(more);
    did(dir, &a);
}

fn append(file: &Path, text: &str) {
    let old = std::fs::read_to_string(file).unwrap();
    std::fs::write(file, old + text).unwrap();
}

/// A collection with the books `shared` and `infra` (not in books/), one record in each memory,
/// in the clones `one` and `two` of one remote.
struct Clones {
    top: tempfile::TempDir,
    one: PathBuf,
    two: PathBuf,
}

fn clones() -> Clones {
    let top = tempfile::tempdir().unwrap();
    let p = top.path().canonicalize().unwrap();
    let (one, two) = (p.join("one"), p.join("two"));
    g(&p, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    g(&p, &["init", "-q", "-b", "main", "one"]);
    did(&one, &["init"]);
    did(&one, &["book", "new", "shared", "--about", "Shared"]);
    did(&one, &["init", "-C", "tools/infra"]);
    append(
        &one.join("lorebook.toml"),
        "\n[[include]]\nname = \"infra\"\npath = \"tools/infra\"\n",
    );
    add(&one, "Root rule", &["--text", "Written first."]);
    add(
        &one.join("books/shared"),
        "Tabs only",
        &["--text", "Indentation of code."],
    );
    add(
        &one.join("tools/infra"),
        "One tunnel",
        &["--text", "The app starts it."],
    );
    save(&one, "start");
    g(&one, &["remote", "add", "origin", "../remote.git"]);
    g(&one, &["push", "-q", "-u", "origin", "main"]);
    g(&p, &["clone", "-q", "remote.git", "two"]);
    Clones { top, one, two }
}

fn title(dir: &Path, key: &str) -> Value {
    did(dir, &["show", key])["record"]["title"].clone()
}

#[test]
fn numbers_that_two_clones_took_move_in_every_book() {
    let c = clones();
    let (one, two) = (&c.one, &c.two);
    for book in [".", "books/shared", "tools/infra"] {
        let text = format!("Zebra {book}.");
        add(&one.join(book), &format!("From one in {book}"), &["--text", &text]);
    }
    // The record that takes the number names one that only the merge brings.
    add(
        &one.join("books/shared"),
        "Newer",
        &["--text", "Instead.", "--replaces", "d-0002"],
    );
    did(one, &["book", "new", "first", "--about", "Made in one"]);
    save(one, "one");
    g(one, &["push", "-q"]);

    add(two, "Mine", &["--text", "Quokka."]);
    let shared = two.join("books/shared");
    add(&shared, "Spaces", &["--text", "Walrus habits."]);
    let text = "It follows from d-0002, decision 2 and infra:d-0002.";
    add(&shared, "Follows", &["--text", text, "--why", "d-0002"]);
    did(two, &["book", "new", "second", "--about", "Made in two"]);
    save(two, "two");
    g(two, &["fetch", "-q"]);

    let before = files(two);
    let plan = did(two, &["renumber", "--books", "--dry-run"]);
    assert_eq!(files(two), before, "--dry-run writes nothing");
    // From a folder of the collection, as every command.
    let done = did(&c.top.path().join("two/.lorebook"), &["renumber", "--books"]);
    assert_eq!((&plan["dry_run"], &done["dry_run"]), (&json!(true), &json!(false)));
    assert_eq!(plan["books"], done["books"]);
    assert_eq!(done["skipped"], json!([]));
    let moves = |from: &str, to: &str, title: &str| json!({ "from": from, "to": to, "title": title });
    assert_eq!(
        done["books"],
        json!([
            { "book": null, "path": ".", "moves": [moves("d-0002", "d-0003", "Mine")] },
            { "book": "shared", "path": "books/shared",
              "moves": [moves("d-0002", "d-0004", "Spaces"), moves("d-0003", "d-0005", "Follows")] },
            { "book": "infra", "path": "tools/infra", "moves": [] },
            { "book": "second", "path": "books/second", "moves": [] },
        ])
    );
    assert_eq!(g(two, &["diff", "--cached", "--name-only"]), "", "nothing is staged");
    let again = lb(two, &["renumber", "--books"]);
    assert_eq!(
        String::from_utf8(again.stdout).unwrap(),
        "no number of this branch is taken on main\n"
    );
    save(two, "renumber");

    // Only the includes are left to settle.
    assert!(!git(two, &["merge", "-q", "origin/main"]).status.success());
    assert_eq!(g(two, &["diff", "--name-only", "--diff-filter=U"]), "lorebook.toml\n");
    let index = g(two, &["ls-files", "-s"]);
    let out = did(c.top.path(), &["-C", "two", "merge-config"]);
    assert_eq!(out["changed"], true);
    assert_eq!(
        out["added"],
        json!([
            { "name": "first", "path": "books/first", "about": "Made in one" },
            { "name": "second", "path": "books/second", "about": "Made in two" },
        ])
    );
    assert_eq!(did(two, &["merge-config"])["changed"], false, "a second time");
    assert_eq!(g(two, &["ls-files", "-s"]), index, "git add is left to the caller");
    save(two, "merge");

    let all = did(two, &["check", "--books"]);
    assert_eq!((&all["errors"], &all["missing"]), (&json!(0), &json!([])));
    assert_eq!(all["books"].as_array().unwrap().len(), 5);
    assert_eq!(title(two, "d-0003"), "Mine");
    assert_eq!(title(two, "shared:d-0002"), "From one in books/shared");
    assert_eq!(title(two, "shared:d-0004"), "Spaces");
    let follows = did(two, &["show", "shared:d-0005"]);
    assert_eq!(follows["record"]["why"], json!(["d-0004"]));
    assert_eq!(
        follows["record"]["body"],
        "It follows from d-0004, decision 4 and infra:d-0002."
    );
}

#[test]
fn the_moves_say_their_book_in_text() {
    let c = clones();
    for (clone, name) in [(&c.one, "Alpha"), (&c.two, "Beta")] {
        add(&clone.join("books/shared"), name, &["--text", name]);
        save(clone, name);
    }
    g(&c.one, &["push", "-q"]);
    g(&c.two, &["fetch", "-q"]);
    let line = |args: &[&str]| String::from_utf8(lb(&c.two, args).stdout).unwrap();
    assert_eq!(
        line(&["renumber", "--books", "--dry-run"]),
        "book shared (books/shared): would move d-0002 → d-0003 Beta\n"
    );
    assert_eq!(
        line(&["renumber", "--books"]),
        "book shared (books/shared): moved d-0002 → d-0003 Beta\n"
    );
}

/// Gives the memory at `dir`, a repository of its own, a number that its main has taken too.
fn collide(dir: &Path) {
    add(dir, "Base", &["--text", "Base."]);
    save(dir, "base");
    g(dir, &["checkout", "-qb", "topic"]);
    add(dir, "Topic", &["--text", "Topic."]);
    save(dir, "topic");
    g(dir, &["checkout", "-q", "main"]);
    add(dir, "Main", &["--text", "Main."]);
    save(dir, "main");
    g(dir, &["checkout", "-q", "topic"]);
}

#[test]
fn renumber_writes_no_other_repository() {
    let c = clones();
    let one = &c.one;
    let outside = c.top.path().canonicalize().unwrap().join("outside");
    let inside = one.join("books/own");
    for dir in [&outside, &inside] {
        did(c.top.path(), &["init", "-C", dir.to_str().unwrap()]);
        g(dir, &["init", "-q", "-b", "main"]);
        collide(dir);
    }
    for (name, path) in [("outside", "../outside"), ("own", "books/own"), ("gone", "books/gone")] {
        let text = format!("\n[[include]]\nname = \"{name}\"\npath = \"{path}\"\n");
        append(&one.join("lorebook.toml"), &text);
    }
    // A second name of a book.
    append(
        &one.join("lorebook.toml"),
        "\n[[include]]\nname = \"again\"\npath = \"./books/shared\"\n",
    );
    let before = (files(one), files(&outside));
    let done = did(one, &["renumber", "--books"]);
    assert_eq!((files(one), files(&outside)), before);
    assert_eq!(
        done["skipped"],
        json!([
            { "book": "outside", "path": "../outside", "reason": "another_repository" },
            { "book": "own", "path": "books/own", "reason": "another_repository" },
            { "book": "gone", "path": "books/gone", "reason": "missing" },
        ])
    );
    let books = done["books"].as_array().unwrap();
    let names: Vec<_> = books.iter().map(|b| b["book"].as_str()).collect();
    assert_eq!(names, [None, Some("shared"), Some("infra")]);
    let says = String::from_utf8(lb(one, &["renumber", "--books"]).stderr).unwrap();
    assert!(says.contains("book own (books/own) skipped"), "{says}");
    // They have something to move, each by itself.
    for dir in [&outside, &inside] {
        assert_eq!(
            did(dir, &["renumber", "--books"])["books"][0]["moves"][0]["to"],
            "d-0003"
        );
    }
}

#[test]
fn renumber_changes_no_book_when_one_is_not_ready() {
    let c = clones();
    for (clone, name) in [(&c.one, "Alpha"), (&c.two, "Beta")] {
        add(clone, name, &["--text", name]);
        save(clone, name);
    }
    g(&c.one, &["push", "-q"]);
    let two = &c.two;
    g(two, &["fetch", "-q"]);
    let config = two.join("tools/infra/lorebook.toml");
    let was = std::fs::read_to_string(&config).unwrap();
    for (text, code) in [("owner = \"cm\"\n", 7), ("wrong = 1\n", 6), ("root = \"../x\"\n", 6)] {
        std::fs::write(&config, text).unwrap();
        let says = refused(two, code, &["renumber", "--books"]);
        assert!(says.contains("book infra (tools/infra)"), "{says}");
    }
    std::fs::write(&config, was).unwrap();
    let record = two.join("tools/infra/.lorebook/decisions/d-0001.md");
    let was = std::fs::read_to_string(&record).unwrap();
    for text in ["no record", "<<<<<<< ours\na\n=======\nb\n>>>>>>> theirs\n"] {
        std::fs::write(&record, text).unwrap();
        let says = refused(two, 6, &["renumber", "--books"]);
        assert!(says.contains("no book was changed: book infra"), "{says}");
        refused(two, 6, &["renumber", "--books", "--dry-run"]);
    }
    std::fs::write(&record, was).unwrap();
    assert_eq!(
        did(two, &["renumber", "--books"])["books"][0]["moves"][0]["to"],
        "d-0003"
    );

    let plain = tempfile::tempdir().unwrap();
    did(plain.path(), &["init"]);
    ends(plain.path(), 6, &["renumber", "--books"]);
}

#[test]
fn renumber_reads_a_book_that_has_no_main() {
    let c = clones();
    for (clone, name) in [(&c.one, "Alpha"), (&c.two, "Beta")] {
        add(clone, name, &["--text", name]);
        save(clone, name);
    }
    let two = &c.two;
    g(&c.one, &["push", "-q"]);
    g(two, &["fetch", "-q"]);
    let infra = two.join("tools/infra");
    append(&infra.join("lorebook.toml"), "\n[git]\nmain = \"gone\"\n");
    let record = infra.join(".lorebook/decisions/d-0001.md");
    let was = std::fs::read(&record).unwrap();
    for (bad, code) in [
        (&b"no record"[..], 6),
        (b"\xff", 1),
        (b"<<<<<<< ours\na\n=======\nb\n>>>>>>> theirs\n", 6),
    ] {
        std::fs::write(&record, bad).unwrap();
        for more in [&[][..], &["--dry-run"]] {
            let args = [&["renumber", "--books"], more].concat();
            let says = refused(two, code, &args);
            assert!(says.contains("no book was changed: book infra"), "{says}");
            // One memory alone has nothing to renumber and is not read.
            let one = [&["renumber"], more].concat();
            assert_eq!(did(&infra, &one)["moves"], json!([]));
        }
    }
    std::fs::write(&record, was).unwrap();
    let done = did(two, &["renumber", "--books"]);
    assert_eq!(done["books"][0]["moves"][0]["to"], "d-0003");
    assert_eq!(done["books"][2]["moves"], json!([]));
}

#[test]
fn check_looks_at_the_books_of_the_config() {
    let c = clones();
    let one = &c.one;
    // Not in lorebook.toml, so not a book.
    std::fs::create_dir_all(one.join("books/stray")).unwrap();
    std::fs::write(one.join("books/stray/lorebook.toml"), "wrong = 1\n").unwrap();
    let all = did(one, &["check", "--books"]);
    let paths: Vec<_> = all["books"].as_array().unwrap().iter().map(|b| &b["path"]).collect();
    assert_eq!(paths, [".", "books/shared", "tools/infra"]);
    let single = did(&one.join("tools/infra"), &["check"]);
    for (field, value) in single.as_object().unwrap() {
        assert_eq!(&all["books"][2][field], value, "{field}");
    }

    // Something to look at: 8.
    let text = "The tunnel starts with the app and listens on port 8080.";
    let infra = one.join("tools/infra");
    for title in ["Tunnel starts with app", "Tunnel starts with the app"] {
        lb(&infra, &["add", "--title", title, "--text", text]);
    }
    let all = ends(one, 8, &["check", "--books"]);
    assert_eq!(all["new_warnings"], all["books"][2]["new_warnings"]);
    assert_eq!(all["errors"], 0);

    // A problem in another book: 4, and both are shown.
    let record = one.join("books/shared/.lorebook/decisions/d-0001.md");
    let was = std::fs::read_to_string(&record).unwrap();
    append(&record, "By hand.\n");
    let all = ends(one, 4, &["check", "--books"]);
    assert_eq!((&all["errors"], &all["books"][1]["errors"]), (&json!(1), &json!(1)));
    assert!(all["new_warnings"].as_u64().unwrap() > 0);
    let text = String::from_utf8(lb(one, &["check", "--books"]).stdout).unwrap();
    assert!(text.contains("== book shared (books/shared)\ndecisions/d-0001.md: edited_outside"));
    std::fs::write(&record, was).unwrap();

    // A book that cannot be read does not hide the others.
    let config = one.join("books/shared/lorebook.toml");
    let was = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, "wrong = 1\n").unwrap();
    let all = ends(one, 4, &["check", "--books"]);
    assert_eq!((&all["errors"], &all["books"][1]["exit"]), (&json!(1), &json!(6)));
    assert_eq!(all["books"][2]["errors"], 0);
    std::fs::write(&config, was).unwrap();
}

#[test]
fn check_does_not_pass_over_a_missing_book() {
    let c = clones();
    std::fs::remove_dir_all(c.one.join("books/shared")).unwrap();
    let all = ends(&c.one, 4, &["check", "--books"]);
    assert_eq!((&all["missing"], &all["errors"]), (&json!(["shared"]), &json!(0)));
    assert_eq!(
        all["books"][1],
        json!({ "book": "shared", "path": "books/shared", "here": false })
    );
    assert_eq!(all["books"][2]["here"], true);
    let text = String::from_utf8(lb(&c.one, &["check", "--books"]).stdout).unwrap();
    assert!(text.contains("missing, not checked: no lorebook.toml in books/shared"));
    assert!(text.ends_with("== 2 memories checked, 1 missing: 0 problems, 0 warnings\n"));
    did(&c.one, &["check"]);
}

/// Changes lorebook.toml in both clones and merges the first into the second.
fn merge_configs(c: &Clones, one: impl Fn(&str) -> String, two: impl Fn(&str) -> String) {
    change_configs(c, ".", one, two);
    assert!(!git(&c.two, &["merge", "-q", "FETCH_HEAD"]).status.success());
}

/// Changes the lorebook.toml of a folder in both clones; the first is FETCH_HEAD of the second.
fn change_configs(c: &Clones, folder: &str, one: impl Fn(&str) -> String, two: impl Fn(&str) -> String) {
    for (dir, change) in [(&c.one, &one as &dyn Fn(&str) -> String), (&c.two, &two)] {
        let file = dir.join(folder).join("lorebook.toml");
        let text = change(&std::fs::read_to_string(&file).unwrap());
        std::fs::write(&file, text).unwrap();
        save(dir, "config");
    }
    g(&c.two, &["fetch", "-q", c.one.to_str().unwrap(), "main"]);
}

fn include(name: &str, path: &str) -> String {
    format!("\n[[include]]\nname = \"{name}\"\npath = \"{path}\"\n")
}

#[test]
fn a_config_conflict_about_anything_else_is_refused() {
    let new = |name: &'static str, path: &'static str| move |t: &str| format!("{t}{}", include(name, path));
    let c = clones();
    assert!(refused(&c.two, 6, &["merge-config"]).contains("no merge conflict"));
    for (what, one) in [
        (
            "named twice",
            Box::new(new("b", "books/a")) as Box<dyn Fn(&str) -> String>,
        ),
        ("have one path", Box::new(new("a", "books/x/../b"))),
        (
            "their side did not only add includes",
            Box::new(|t: &str| format!("{t}\n[git]\nmain = \"main\"\n")),
        ),
        (
            "their side changed what was in the file",
            Box::new(|t: &str| t.replace("tools/infra", "tools/other")),
        ),
        ("their side cannot be read", Box::new(|t: &str| format!("{t}\n[[inc"))),
    ] {
        let c = clones();
        merge_configs(&c, one, new("b", "books/b"));
        let says = refused(&c.two, 6, &["merge-config"]);
        assert!(says.contains(what), "{what}: {says}");
    }
}

#[test]
fn a_config_somebody_worked_on_stays() {
    let c = clones();
    merge_configs(
        &c,
        |t| format!("{t}{}", include("a", "books/a")),
        |t| format!("{t}{}", include("b", "books/b")),
    );
    let file = c.two.join("lorebook.toml");
    let marked = std::fs::read(&file).unwrap();
    std::fs::write(&file, "root = \"mine\"\n").unwrap();
    assert!(refused(&c.two, 6, &["merge-config"]).contains("changed after the merge"));
    std::fs::write(&file, marked).unwrap();
    // The conflict is about the file of the collection, not of a book.
    assert!(refused(&c.two.join("books/shared"), 6, &["merge-config"]).contains("no merge conflict"));
    did(&c.two, &["merge-config"]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.ends_with(&(include("a", "books/a") + &include("b", "books/b"))));

    // One side removed the file.
    g(&c.two, &["merge", "--abort"]);
    g(&c.one, &["rm", "-q", "lorebook.toml"]);
    save(&c.one, "gone");
    g(&c.two, &["fetch", "-q", c.one.to_str().unwrap(), "main"]);
    assert!(!git(&c.two, &["merge", "-q", "FETCH_HEAD"]).status.success());
    assert!(refused(&c.two, 6, &["merge-config"]).contains("both sides"));
}

#[test]
fn an_edit_between_the_markers_of_a_config_stays() {
    // Also in a folder below the top, where another lorebook.toml is.
    for (folder, style) in [(".", "diff3"), (".", "merge"), ("books/shared", "zdiff3")] {
        let c = clones();
        change_configs(
            &c,
            folder,
            |t| format!("{t}{}", include("a", "a")),
            |t| format!("{t}{}", include("b", "b")),
        );
        let style = format!("merge.conflictStyle={style}");
        assert!(
            !git(&c.two, &["-c", &style, "merge", "-q", "FETCH_HEAD"])
                .status
                .success()
        );
        let dir = c.two.join(folder);
        let file = dir.join("lorebook.toml");
        let marked = std::fs::read(&file).unwrap();
        let with = |more: &[u8]| [&marked[..], more].concat();
        let crlf = String::from_utf8(marked.clone()).unwrap().replace('\n', "\r\n");
        for edited in [
            with(b"# pending manual correction\n"),
            with(b"\n"),
            with(b"# \xff\n"),
            crlf.into_bytes(),
        ] {
            std::fs::write(&file, edited).unwrap();
            assert!(refused(&dir, 6, &["merge-config"]).contains("was changed after the merge"));
        }
        std::fs::write(&file, &marked).unwrap();
        assert_eq!(did(&dir, &["merge-config"])["changed"], true, "{folder} {style}");
        let joined = std::fs::read(&file).unwrap();
        assert_eq!(did(&dir, &["merge-config"])["changed"], false);
        assert_eq!(std::fs::read(&file).unwrap(), joined);
        // Work on the result stays too.
        append(&file, "# later\n");
        refused(&dir, 6, &["merge-config"]);
    }
}

#[test]
fn a_config_that_git_cannot_vouch_for_stays() {
    let c = clones();
    change_configs(
        &c,
        ".",
        |t| format!("{t}{}", include("a", "a")),
        |t| format!("{t}{}", include("b", "b")),
    );
    // This strategy keeps no AUTO_MERGE, as every git before 2.34.
    let merge = git(&c.two, &["merge", "-q", "-s", "resolve", "FETCH_HEAD"]);
    assert!(!merge.status.success());
    let text = std::fs::read_to_string(c.two.join("lorebook.toml")).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    assert!(refused(&c.two, 6, &["merge-config"]).contains("no AUTO_MERGE"));
    // The way that the message names: exactly our version.
    g(&c.two, &["checkout", "-q", "--ours", "lorebook.toml"]);
    assert_eq!(did(&c.two, &["merge-config"])["changed"], true);
    assert_eq!(did(&c.two, &["merge-config"])["changed"], false);
}
