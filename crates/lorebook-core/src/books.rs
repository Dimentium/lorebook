//! Several memories side by side: records that go from one to another (`lb move`).
//!
//! Both stores are locked and brought up to their exports first, so no other lb takes a number
//! or edits a record in between, and everything is checked before a file changes. Then the
//! files of the records change place together, and both stores load what is there. When a step
//! fails, the files are as they were.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{Config, Var};
use crate::conflict::{is_link, sides_of};
use crate::defrag::cited_numbers;
use crate::export::{exported, record_path};
use crate::head::write_record;
use crate::model::Record;
use crate::renumber::{Move, Moved, names_key};
use crate::store::{Filter, Store};
use crate::{Error, Result};

/// A memory that takes part in a move.
pub struct Side<'a> {
    pub cfg: &'a Config,
    pub store: &'a Store,
    /// The export root.
    pub root: &'a Path,
}

/// A text that names a record which is in the other memory after the move. Only a person or
/// an agent can say what to do with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mention {
    /// The record with the text, by the key it has after the move.
    pub key: String,
    /// Whether that record is one of the moved ones.
    pub moved: bool,
    /// The record it names, by the key it has after the move.
    pub names: String,
}

/// What a move did, or would do.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Transfer {
    pub moves: Vec<Move>,
    pub mentions: Vec<Mention>,
}

/// Moves records to another memory, all of them or none. A record of a numbered kind gets the
/// next number there; another one keeps its key. References between the moved records follow.
/// Version, date and author stay, except that a new key makes a new version. With `dry`
/// everything is checked and nothing is written.
///
/// Refused: a record without the ones it is linked to (links do not cross memories; a conflict
/// goes with its two records), a key that is taken, refs, and an area or a kind that the other
/// memory does not have.
pub fn move_records(from: &Side, to: &Side, keys: &[String], dry: bool) -> Result<Transfer> {
    if from.root == to.root {
        return Err(Error::Rule("the records are in that memory already".into()));
    }
    // In one order, so that two moves in opposite directions do not wait for each other.
    let (tx_from, tx_to) = if from.root < to.root {
        let first = from.store.write()?;
        (first, to.store.write()?)
    } else {
        let first = to.store.write()?;
        (from.store.write()?, first)
    };
    from.store.sync_with(from.cfg, from.root, Some(&tx_from))?;
    to.store.sync_with(to.cfg, to.root, Some(&tx_to))?;

    let every = Filter {
        all: true,
        ..Filter::default()
    };
    let here = from.store.records(&every)?;
    let going = going(&here, keys)?;
    let (go, stay): (Vec<Record>, Vec<Record>) = here.into_iter().partition(|r| going.contains(&r.key));
    let moves = new_keys(from, to, &go)?;

    let moved = Moved::new(to.cfg, &moves);
    let mut new = Vec::new();
    for r in &go {
        let mut r = r.clone();
        r.key = moved.key(&r.key);
        let template = to.cfg.kind(&r.kind)?.key_template();
        if let Var::Number { .. } = template.var {
            r.number = template.value_of(&r.key).and_then(|n| n.parse().ok());
        }
        moved.rewrite(&mut r);
        r.version = r.content_version();
        new.push(r);
    }
    let mut there = to.store.records(&every)?;
    there.extend(new.iter().cloned());
    to.store.check_after(to.cfg, &to.store.areas()?, &there)?;
    from.store.check_after(from.cfg, &from.store.areas()?, &stay)?;

    let out = Transfer {
        mentions: mentions(from.cfg, &go, &stay, &moved),
        moves,
    };
    if dry {
        return Ok(out);
    }
    let mut files = Vec::new();
    for r in &new {
        files.push((to.root.join(record_path(to.cfg, r)?), write_record(r)));
    }
    let mut old = Vec::new();
    for r in &go {
        old.push(from.root.join(record_path(from.cfg, r)?));
    }
    let mut swap = Swap::default();
    let done = swap.put(files, old).and_then(|()| {
        to.store.sync_with(to.cfg, to.root, Some(&tx_to))?;
        from.store.sync_with(from.cfg, from.root, Some(&tx_from))?;
        tx_to.commit()?;
        Ok(tx_from.commit()?)
    });
    if let Err(e) = done {
        swap.undo();
        return Err(e);
    }
    Ok(out)
}

/// The keys that go: the given ones and the conflicts between them.
fn going(here: &[Record], keys: &[String]) -> Result<BTreeSet<String>> {
    let mut given = BTreeSet::new();
    for k in keys {
        let r = here.iter().find(|r| r.key == *k);
        if is_link(r.ok_or_else(|| Error::NotFound(k.clone()))?) {
            return Err(Error::Rule(format!(
                "{k} is a conflict: it goes with the two records it is about"
            )));
        }
        given.insert(k.clone());
    }
    // Everything that is linked to them, however far.
    let mut all = given.clone();
    loop {
        let before = all.len();
        for r in here {
            let mut ends: Vec<String> = r.replaces.iter().chain(&r.why).chain(&r.replaced_by).cloned().collect();
            ends.extend(sides_of(r).into_iter().flatten());
            ends.push(r.key.clone());
            if ends.iter().any(|k| all.contains(k)) {
                all.extend(ends);
            }
        }
        if all.len() == before {
            break;
        }
    }
    let left: Vec<&str> = here
        .iter()
        .filter(|r| all.contains(&r.key) && !given.contains(&r.key) && !is_link(r))
        .map(|r| r.key.as_str())
        .collect();
    if !left.is_empty() {
        return Err(Error::Rule(format!(
            "linked records move together: add {}",
            left.join(", ")
        )));
    }
    Ok(all)
}

/// The key of each record in the other memory; refused when it cannot be there.
fn new_keys(from: &Side, to: &Side, go: &[Record]) -> Result<Vec<Move>> {
    let mut last: BTreeMap<&str, i64> = BTreeMap::new();
    let mut moves = Vec::new();
    for r in go {
        let refused = |why: String| Err(Error::Rule(format!("{} cannot move: {why}", r.key)));
        let Some(def) = to.cfg.kinds.get(&r.kind) else {
            return refused(format!("the other memory has no kind {}", r.kind));
        };
        if from.cfg.kind(&r.kind)?.key != def.key {
            return refused(format!(
                "the key of a {} is written as {} in the other memory",
                r.kind, def.key
            ));
        }
        if !from.store.is_exported(from.cfg, r)? || !exported(to.cfg, &r.kind) {
            return refused(format!("a {} that is never exported stays in its store", r.kind));
        }
        if !r.refs.is_empty() {
            return refused(format!(
                "its refs are relative to the folder of its memory; clear them with lb edit {} --base {} --no-refs",
                r.key, r.version
            ));
        }
        if let Some(area) = &r.area
            && to.store.area(area).is_err()
        {
            return refused(format!(
                "the other memory has no area {area}; add it there, or clear it here with lb edit --area \"\""
            ));
        }
        let key = match def.key_template().var {
            Var::Number { .. } => {
                let n = match last.get(r.kind.as_str()) {
                    Some(n) => n + 1,
                    None => to.store.next_number(&r.kind)?,
                };
                last.insert(&r.kind, n);
                def.key_template().render(&n.to_string())
            }
            _ => r.key.clone(),
        };
        if to.store.current(&key)?.is_some() {
            return refused(format!(
                "the other memory has a {key}; compare the two, then bring what is new into one of them"
            ));
        }
        moves.push(Move {
            from: r.key.clone(),
            to: key,
            title: r.title.clone(),
        });
    }
    Ok(moves)
}

/// Whether the text of a record names another one, by its key or by its number.
fn names(cfg: &Config, r: &Record, other: &Record) -> bool {
    let number = cfg.kind(&other.kind).is_ok_and(|d| d.numbered());
    let number = other.number.filter(|_| number).map(|n| n as u64);
    [&r.title, &r.short, &r.body].into_iter().any(|text| {
        names_key(text, &other.key) || number.is_some_and(|n| cited_numbers(text, &other.kind).contains(&n))
    })
}

fn mentions(cfg: &Config, go: &[Record], stay: &[Record], moved: &Moved) -> Vec<Mention> {
    let mut out = Vec::new();
    for r in go.iter().filter(|r| !is_link(r)) {
        for s in stay.iter().filter(|s| !is_link(s)) {
            if names(cfg, r, s) {
                out.push(Mention {
                    key: moved.key(&r.key),
                    moved: true,
                    names: s.key.clone(),
                });
            }
            if names(cfg, s, r) {
                out.push(Mention {
                    key: s.key.clone(),
                    moved: false,
                    names: moved.key(&r.key),
                });
            }
        }
    }
    out
}

/// Files that change place together.
#[derive(Default)]
struct Swap {
    made: Vec<PathBuf>,
    gone: Vec<(PathBuf, Vec<u8>)>,
}

impl Swap {
    fn put(&mut self, new: Vec<(PathBuf, String)>, old: Vec<PathBuf>) -> Result<()> {
        for (path, text) in new {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut file = std::fs::File::create_new(&path)?;
            self.made.push(path);
            file.write_all(text.as_bytes())?;
        }
        for path in old {
            let text = std::fs::read(&path)?;
            std::fs::remove_file(&path)?;
            self.gone.push((path, text));
        }
        Ok(())
    }

    fn undo(self) {
        for (path, text) in self.gone {
            std::fs::write(path, text).ok();
        }
        for path in self.made {
            std::fs::remove_file(path).ok();
        }
    }
}
