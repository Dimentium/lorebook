//! Several memories next to each other: `lb book` lists and makes them, `lb move` takes records
//! from one to another. A book is an included memory in books/<name>.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use lorebook_core::{CONFLICT, Filter, Include, Side, Volume, book_text, move_records, split_key, with_include};
use serde_json::json;

use crate::BookCmd;
use crate::cmd::writable_cfg;
use crate::ctx::{CONFIG, Place, included, locate, open};
use crate::fail::Fail;
use crate::out::Out;

/// The folder of the books, next to lorebook.toml.
const BOOKS: &str = "books";

pub fn book(o: &Out, dir: Option<&Path>, cmd: Option<BookCmd>) -> Result<()> {
    let place = locate(dir)?;
    match cmd {
        None => list(o, &place),
        Some(BookCmd::New { name, about }) => new(o, &place, &name, &about),
    }
}

fn list(o: &Out, place: &Place) -> Result<()> {
    let (found, _) = included(&place.repo, &place.cfg)?;
    let (mut rows, mut s) = (Vec::new(), String::new());
    for i in &place.cfg.include {
        let about = i.about.as_deref().unwrap_or("—");
        let volume = found.iter().find(|v| v.name.as_deref() == Some(i.name.as_str()));
        let mut row = json!({ "name": i.name, "path": i.path, "about": i.about, "here": volume.is_some() });
        s += &format!("{}  {about}  · ", i.name);
        match volume {
            Some(v) => {
                let mut records = v.store.records(&Filter::default())?;
                records.retain(|r| r.kind != CONFLICT);
                row["id"] = json!(v.cfg.id);
                row["records"] = records.len().into();
                s += &format!(
                    "{} records · {}\n",
                    records.len(),
                    v.cfg.id.as_deref().unwrap_or("no id")
                );
            }
            None => s += &format!("not on this machine: no {CONFIG} in {}\n", i.path),
        }
        rows.push(row);
    }
    if rows.is_empty() {
        s = "no books: lb book new <name> --about …".into();
    }
    o.print(&json!(rows), &s);
    Ok(())
}

fn new(o: &Out, place: &Place, name: &str, about: &str) -> Result<()> {
    writable_cfg(&place.cfg)?;
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    if about.is_empty() {
        bail!(Fail::new(2, "--about says what belongs in the book: it is empty"));
    }
    if let Some(i) = place.cfg.include.iter().find(|i| i.name == name) {
        // A second book with this name would be another one.
        bail!(Fail::new(
            6,
            if place.repo.join(&i.path).join(CONFIG).is_file() {
                format!("the book {name} is there already, in {}", i.path)
            } else {
                format!(
                    "the book {name} is in {CONFIG} and not on this machine: bring its folder to {}",
                    i.path
                )
            }
        ));
    }
    let path = format!("{BOOKS}/{name}");
    let include = Include {
        name: name.into(),
        path: path.clone(),
        about: Some(about.clone()),
    };
    let (config, _) = with_include(&place.text, &include)?;
    let folder = place.repo.join(&path);
    if folder.exists() {
        bail!(Fail::new(
            6,
            format!("{path} exists: to use the book that is there, add it to {CONFIG} as an [[include]]")
        ));
    }
    let id = new_id()?;
    let made = (|| -> Result<()> {
        std::fs::create_dir_all(folder.join(".lorebook"))?;
        std::fs::write(folder.join(CONFIG), book_text(&id))?;
        Ok(std::fs::write(place.repo.join(CONFIG), config)?)
    })();
    if let Err(e) = made {
        std::fs::remove_dir_all(&folder).ok();
        return Err(e.context(format!("the book {name} was not made")));
    }
    o.done(
        &json!({ "name": name, "path": path, "about": about, "id": id }),
        &format!("{name} made in {path} ({id}); write to it with lb -C {path}"),
    );
    Ok(())
}

/// An id no other book has.
fn new_id() -> Result<String> {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).context("no random id for the book")?;
    Ok(format!("b-{}", hex::encode(b)))
}

fn side<'a>(v: &'a Volume, root: &'a Path) -> Side<'a> {
    Side {
        cfg: &v.cfg,
        store: &v.store,
        root,
    }
}

pub fn move_to(o: &Out, dir: Option<&Path>, keys: &[String], to: &str, dry: bool) -> Result<()> {
    let c = open(dir)?;
    let (mut volumes, missing) = included(&c.repo, &c.cfg)?;
    volumes.push(Volume {
        name: None,
        store: c.store,
        cfg: c.cfg,
        dir: c.repo,
    });
    let volume = |name: Option<&str>| -> Result<&Volume> {
        if let Some(v) = volumes.iter().find(|v| v.name.as_deref() == name) {
            return Ok(v);
        }
        let name = name.unwrap_or_default();
        let why = if missing.iter().any(|m| m == name) {
            "is not on this machine"
        } else {
            "is not in lorebook.toml; lb book lists the books"
        };
        bail!(Fail::new(3, format!("the book {name} {why}")))
    };

    let from = split_key(&keys[0]).0;
    if let Some(k) = keys.iter().find(|k| split_key(k).0 != from) {
        bail!(Fail::new(
            2,
            format!("{} and {k} are in two books: move them one after the other", keys[0])
        ));
    }
    let bare: Vec<String> = keys.iter().map(|k| split_key(k).1.to_string()).collect();
    let (source, target) = (volume(from)?, volume(Some(to))?);
    writable_cfg(&source.cfg)?;
    writable_cfg(&target.cfg)?;
    // Two names may lead to one folder.
    let root = |v: &Volume| -> Result<PathBuf> { Ok(v.dir.canonicalize()?.join(&v.cfg.root)) };
    let (source_root, target_root) = (root(source)?, root(target)?);
    let done = move_records(&side(source, &source_root), &side(target, &target_root), &bare, dry)?;

    let old = |k: &str| from.map_or_else(|| k.to_string(), |f| format!("{f}:{k}"));
    let new = |k: &str| format!("{to}:{k}");
    let mut s = String::new();
    for m in &done.moves {
        s += &format!("{} → {}  {}\n", old(&m.from), new(&m.to), m.title);
    }
    if dry {
        s += "nothing is written (--dry-run)\n";
    }
    let notes: Vec<String> = done
        .mentions
        .iter()
        .map(|m| match m.moved {
            true => format!("the text of {} names {}, which stays", new(&m.key), old(&m.names)),
            false => format!("the text of {} names what is {} now", old(&m.key), new(&m.names)),
        })
        .collect();
    for n in notes.iter().filter(|_| !o.json) {
        eprintln!("lb: note: {n}");
    }
    let moves: Vec<_> = done
        .moves
        .iter()
        .map(|m| json!({ "from": old(&m.from), "to": new(&m.to), "title": m.title }))
        .collect();
    o.done(&json!({ "moves": moves, "notes": notes, "dry_run": dry }), &s);
    Ok(())
}
