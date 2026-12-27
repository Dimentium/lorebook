//! A collection as a whole: this memory and the books its lorebook.toml includes, directly.
//! `lb check --books`, `lb renumber --books` and `lb merge-config`. git is only read here:
//! nothing is staged, committed or merged.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use lorebook_core::{Config, CueSpace, Git, Held, Store, merge_includes, plan_renumber};
use serde_json::{Value, json};

use crate::cmd::{self, end_check, writable_cfg};
use crate::ctx::{CONFIG, find, locate, replace, resolved, start, store_path};
use crate::fail::{self, Fail};
use crate::git_cmd::{Repo, repo};
use crate::out::Out;

/// One memory of a collection.
struct Member {
    /// The name of the book; none for the memory that includes the books.
    name: Option<String>,
    /// Its folder as lorebook.toml has it.
    path: String,
    dir: PathBuf,
}

impl Member {
    /// Whether it is on this machine.
    fn here(&self) -> bool {
        self.dir.join(CONFIG).is_file()
    }

    fn label(&self) -> String {
        match &self.name {
            Some(n) => format!("book {n} ({})", self.path),
            None => "this memory".into(),
        }
    }

    /// Its JSON with more fields after its name and path.
    fn json(&self, more: Value) -> Value {
        let mut out = json!({ "book": self.name, "path": self.path });
        if let (Some(all), Value::Object(more)) = (out.as_object_mut(), more) {
            all.extend(more);
        }
        out
    }
}

/// This memory, then its books in the order of lorebook.toml.
fn members(repo: &Path, cfg: &Config) -> Vec<Member> {
    let this = Member {
        name: None,
        path: ".".into(),
        dir: repo.to_path_buf(),
    };
    let books = cfg.include.iter().map(|i| Member {
        name: Some(i.name.clone()),
        path: i.path.clone(),
        dir: repo.join(&i.path),
    });
    std::iter::once(this).chain(books).collect()
}

/// `lb check --books`. A book that cannot be read is a problem of the collection and does not
/// stop the check of the others.
pub fn check(o: &Out, repo: &Path, cfg: &Config, cues: Option<&CueSpace>) -> Result<()> {
    let (mut rows, mut missing, mut s) = (Vec::new(), Vec::new(), String::new());
    let (mut errors, mut warnings, mut new_warnings) = (0, 0, 0);
    let all = members(repo, cfg);
    for m in &all {
        s += &format!("== {}\n", m.label());
        if !m.here() {
            s += &format!("missing, not checked: no {CONFIG} in {}\n", m.path);
            missing.push(m.name.clone());
            rows.push(m.json(json!({ "here": false })));
            continue;
        }
        let mut row = json!({ "here": true });
        let more = match locate(Some(&m.dir)).and_then(|p| cmd::check(&p.repo, &p.cfg, cues)) {
            Ok(c) => {
                errors += c.errors;
                warnings += c.warnings;
                new_warnings += c.new_warnings;
                s += &format!("{}\n", c.text.trim_end());
                c.json
            }
            Err(e) => {
                errors += 1;
                s += &format!("cannot be checked: {e:#}\n");
                fail::json(&e)
            }
        };
        if let (Some(row), Value::Object(more)) = (row.as_object_mut(), more) {
            row.extend(more);
        }
        rows.push(m.json(row));
    }
    s += &format!(
        "== {} memories checked, {} missing: {errors} problems, {} warnings\n",
        all.len() - missing.len(),
        missing.len(),
        warnings + new_warnings
    );
    o.print(
        &json!({ "books": rows, "missing": missing, "errors": errors, "warnings": warnings, "new_warnings": new_warnings }),
        &s,
    );
    end_check(errors + missing.len(), new_warnings)
}

/// The top of the git checkout that a folder is in, or would be in once it is made.
fn checkout_of(dir: &Path) -> Option<PathBuf> {
    let there = dir.ancestors().find(|d| d.is_dir())?;
    Git::open(there)?.toplevel().ok()?.canonicalize().ok()
}

/// `lb renumber --books`: every book as [`crate::git_cmd::renumber_cmd`] does one. All are held,
/// read and worked out before the first file changes. The stores load the files with the next
/// command: a record of main may name another one that only the merge brings.
pub fn renumber(o: &Out, dir: Option<&Path>, dry: bool) -> Result<()> {
    let place = locate(dir)?;
    let top = checkout_of(&place.repo).ok_or_else(|| Fail::new(6, "not in a git checkout"))?;
    let (mut found, mut skipped): (Vec<(Member, Repo, PathBuf)>, _) = (Vec::new(), Vec::new());
    let mut seen = BTreeSet::new();
    for m in members(&place.repo, &place.cfg) {
        if !m.here() {
            skipped.push((m, "missing"));
            continue;
        }
        // Another repository, also one inside this checkout, has its own main and its own owner.
        if checkout_of(&m.dir).as_ref() != Some(&top) {
            skipped.push((m, "another_repository"));
            continue;
        }
        let r = repo(Some(&m.dir)).with_context(|| m.label())?;
        if checkout_of(&r.root).as_ref() != Some(&top) {
            skipped.push((m, "another_repository"));
            continue;
        }
        if !dry {
            writable_cfg(&r.cfg).with_context(|| m.label())?;
        }
        // Two names may lead to one folder.
        let root = resolved(&r.root);
        if seen.insert(root.clone()) {
            found.push((m, r, root));
        }
    }

    let mut stores = Vec::new();
    let mut held: Vec<Held> = Vec::new();
    if !dry {
        for (m, r, _) in &found {
            let store = store_path(&r.repo).and_then(|p| Ok(Store::open(&p, &r.cfg)?));
            stores.push(store.with_context(|| m.label())?);
        }
        // In one order, the one of lb move, so that two commands do not wait for each other.
        let mut order: Vec<usize> = (0..found.len()).collect();
        order.sort_by_key(|&n| &found[n].2);
        for n in order {
            held.push(stores[n].lock().with_context(|| found[n].0.label())?);
        }
    }
    let mut plans = Vec::new();
    for (m, r, _) in &found {
        let plan = plan_renumber(&r.git, &r.cfg, &r.folder, &r.root);
        let plan = plan.and_then(|p| p.check(&r.cfg).map(|()| p));
        plans.push(plan.with_context(|| format!("no book was changed: {}", m.label()))?);
    }
    for (((m, r, _), store), plan) in found.iter().zip(&mut stores).zip(&plans) {
        if !plan.moves.is_empty() {
            plan.write(&r.root)
                .and_then(|()| store.follow_moves(&r.cfg, &plan.moves))
                .with_context(|| m.label())?;
        }
    }
    drop(held);

    let verb = if dry { "would move" } else { "moved" };
    let (mut rows, mut s) = (Vec::new(), String::new());
    for ((m, _, _), plan) in found.iter().zip(&plans) {
        for v in &plan.moves {
            s += &format!("{}: {verb} {} → {} {}\n", m.label(), v.from, v.to, v.title);
        }
        rows.push(m.json(json!({ "moves": plan.moves })));
    }
    if s.is_empty() {
        s = "no number of this branch is taken on main".into();
    }
    let mut left = Vec::new();
    for (m, reason) in &skipped {
        if !o.json {
            let why = match *reason {
                "missing" => format!("no {CONFIG} in {}", m.path),
                _ => "it is in another git repository".into(),
            };
            eprintln!("lb: note: {} skipped: {why}", m.label());
        }
        left.push(m.json(json!({ "reason": reason })));
    }
    o.print(&json!({ "books": rows, "skipped": left, "dry_run": dry }), &s);
    Ok(())
}

/// `lb merge-config`: the versions come from git's index, not from the conflict markers.
pub fn merge_config(o: &Out, dir: Option<&Path>) -> Result<()> {
    let from = start(dir)?;
    let repo = find(&from).ok_or_else(|| Fail::new(3, format!("no {CONFIG} in {} or above it", from.display())))?;
    let git = Git::open(&repo).ok_or_else(|| Fail::new(6, "not in a git checkout"))?;
    let path = repo.join(CONFIG);
    let [base, ours, theirs] = git.unmerged(CONFIG)?;
    let (text, added) = merge_includes(&base, &ours, &theirs).context("settle the conflict by hand")?;
    writable_cfg(&Config::parse(&text)?)?;
    let now = std::fs::read(&path)?;
    let changed = now != text.as_bytes();
    if changed {
        // Only bytes that git has too are replaced: our version, or what the merge wrote.
        // Conflict markers prove nothing: somebody may have worked on the text around them.
        let why = if path.is_symlink() {
            Some("is a link")
        } else if now == ours.as_bytes() {
            None
        } else {
            match git.auto_merged(CONFIG) {
                Some(left) if left == now => None,
                Some(_) => Some("was changed after the merge"),
                None => Some("may have been changed after the merge: git kept no AUTO_MERGE to compare it with"),
            }
        };
        if let Some(why) = why {
            bail!(Fail::new(
                6,
                format!(
                    "{CONFIG} {why}. Settle the conflict by hand, or, when nothing in the file is to be kept, \
                     git checkout --ours {CONFIG} and lb merge-config again"
                )
            ));
        }
        replace(&path, &text)?;
    }
    let names: Vec<&str> = added.iter().map(|i| i.name.as_str()).collect();
    o.done(
        &json!({ "config": path, "added": added, "changed": changed }),
        &format!(
            "{CONFIG} has the includes of both sides: {}; git add {CONFIG} when it is right",
            names.join(", ")
        ),
    );
    Ok(())
}
