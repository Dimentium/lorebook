//! Questions about extra head fields: they choose or order records before any limit.

use lorebook_core::*;

const RULES: &str =
    "## Mandatory rules\n\n- Never delete a store.\n\n## Work\n\n- The train lands one branch at a time.\n";

fn cfg() -> Config {
    Config::parse("").unwrap()
}

fn memory() -> Store {
    let mut s = Store::in_memory(&cfg()).unwrap();
    s.add_area(Area {
        key: "core".into(),
        title: "Core".into(),
        position: 0,
        parent: None,
        paths: vec!["src/**".into()],
        about: String::new(),
    })
    .unwrap();
    s
}

/// `extra` is TOML, such as `tag = ["a", "b"]`.
fn add(s: &mut Store, kind: &str, title: &str, body: &str, extra: &str) -> String {
    let new = New {
        kind: kind.into(),
        area: Some("core".into()),
        title: title.into(),
        body: body.into(),
        extra: toml::from_str(extra).unwrap(),
        author: "test".into(),
        at: "2026-12-29".into(),
        ..New::default()
    };
    s.add(&cfg(), new).unwrap().record.key
}

fn texts(all: &[&str]) -> Vec<ExtraText> {
    all.iter().map(|s| ExtraText::parse(s).unwrap()).collect()
}

fn query(text: &str, extra: &[&str], prefer: &[&str]) -> Query {
    Query {
        text: text.into(),
        extra: texts(extra),
        prefer_extra: texts(prefer),
        ..Query::default()
    }
}

fn found(s: &Store, q: &Query) -> Vec<String> {
    s.search(q).unwrap().into_iter().map(|h| h.key).collect()
}

fn area(extra: &[&str], prefer: &[&str]) -> Ask {
    Ask {
        areas: vec!["core".into()],
        extra: texts(extra),
        prefer_extra: texts(prefer),
        ..Ask::default()
    }
}

fn pieces(c: &Context) -> Vec<&str> {
    assert_eq!(c.tokens, count(&c.render()));
    assert!(c.tokens <= c.budget);
    let mut keys: Vec<&str> = c.pieces.iter().map(|p| p.key.as_str()).collect();
    keys.dedup();
    keys
}

/// More records match better than the index gives to the ranking at once.
#[test]
fn a_search_chooses_and_prefers_before_every_limit() {
    let mut s = memory();
    let key = add(&mut s, "decision", "Deploy", "Deploy.", "");
    let first = s.record(&key).unwrap();
    // Loaded together: 650 single writes would take seconds.
    let many: Vec<Record> = (1..=650)
        .map(|i| {
            let mut r = first.clone();
            (r.key, r.number) = (format!("d-{i:04}"), Some(i));
            r.version = r.content_version();
            r
        })
        .collect();
    let areas = s.areas().unwrap();
    s.load(&cfg(), &areas, &many).unwrap();
    let long = format!("Short.\n\n{}deploy.", "Many other words stand here. ".repeat(20));
    let last = add(&mut s, "decision", "Something else", &long, "ticket = \"SHOP-12\"");
    let one = |q: Query| found(&s, &Query { limit: 1, ..q });
    assert_ne!(one(query("deploy", &[], &[])), [last.as_str()]);
    assert_eq!(one(query("deploy", &["ticket=SHOP-12"], &[])), [last.as_str()]);
    assert_eq!(one(query("deploy", &[], &["ticket=SHOP-12"])), [last.as_str()]);
    // The others stay after it, and a text nobody has changes nothing.
    let hits = found(&s, &query("deploy", &[], &["ticket=SHOP-12"]));
    assert_eq!((hits.len(), &hits[0]), (8, &last));
    assert_eq!(
        s.search(&query("deploy", &[], &["ticket=none"])).unwrap(),
        s.search(&query("deploy", &[], &[])).unwrap()
    );
    assert!(found(&s, &query("deploy", &["ticket=none"], &[])).is_empty());
}

#[test]
fn every_filter_holds_and_one_preference_is_enough() {
    let mut s = memory();
    let both = add(
        &mut s,
        "decision",
        "Deploy one",
        "Deploy.",
        "tag = [\"a\", \"b\"]\nround = 2",
    );
    let a = add(&mut s, "decision", "Deploy two", "Deploy.", "tag = \"a\"");
    let none = add(&mut s, "decision", "Deploy three", "Deploy.", "");
    let chosen = |extra: &[&str]| {
        let mut keys = found(&s, &query("deploy", extra, &[]));
        keys.sort();
        let listed = s.records(&Filter {
            extra: texts(extra),
            ..Filter::default()
        });
        let listed: Vec<String> = listed.unwrap().into_iter().map(|r| r.key).collect();
        assert_eq!(keys, listed);
        keys
    };
    assert_eq!(chosen(&["tag=a"]), [both.clone(), a.clone()]);
    assert_eq!(chosen(&["tag=a", "tag=b"]), [both.as_str()]);
    assert_eq!(chosen(&["tag=a", "round=2"]), [both.as_str()]);
    assert_eq!(found(&s, &query("deploy", &[], &["tag=b", "tag=a"]))[2], none);
    // The two work together.
    assert_eq!(found(&s, &query("deploy", &["tag=a"], &["round=2"])), [both, a]);
}

#[test]
fn a_preference_does_not_put_a_weak_match_before_a_strong_one() {
    let mut s = memory();
    let strong = add(&mut s, "decision", "Rotate signal lamps", "Rotate signal lamps.", "");
    let filler = "Words about boats and bridges. ".repeat(10);
    let body = format!("Boats wait.\n\n{filler}Lamps.");
    let also = add(&mut s, "decision", "Ferries", &body, "tag = \"b\"");
    let weak = add(&mut s, "decision", "Ferries", &body, "tag = \"a\"");
    let hits = |prefer: &[&str]| found(&s, &query("rotate signal lamps", &[], prefer));
    assert_eq!(hits(&[]), [strong.clone(), also.clone(), weak.clone()]);
    assert_eq!(hits(&["tag=a"]), [strong, weak, also]);
}

#[test]
fn included_memories_are_chosen_from_and_preferred_too() {
    let (mut here, mut there) = (memory(), memory());
    let body = format!("Deploy.{}", " Many other words stand here.".repeat(20));
    add(&mut here, "decision", "Deploy here", &body, "");
    let own = add(&mut here, "decision", "Deploy again", &body, "tag = \"b\"");
    add(&mut there, "decision", "Deploy there", &body, "tag = [\"a\"]");
    let keys = |q: &Query| -> Vec<String> {
        let hits = search_many(&[(None, &here), (Some("infra"), &there)], q).unwrap();
        hits.into_iter().map(|(_, h)| h.key).collect()
    };
    assert_eq!(keys(&query("deploy", &["tag=a"], &[])), ["infra:d-0001"]);
    let preferred = keys(&query("deploy", &[], &["tag=a"]));
    assert_eq!((preferred.len(), preferred[0].as_str()), (3, "infra:d-0001"));

    let ask = |extra: &[&str], prefer: &[&str]| Ask {
        query: Some("deploy".into()),
        areas: Vec::new(),
        ..area(extra, prefer)
    };
    let others = [("infra", &there)];
    let c = here.context_with(&ask(&["tag=a"], &[]), &others).unwrap();
    assert_eq!(pieces(&c), ["infra:d-0001"]);
    // The budget has room for one of the three.
    let whole = here.context_with(&ask(&[], &["tag=a"]), &others).unwrap();
    assert_eq!(whole.pieces.len(), 3);
    let first = |prefer: &str| {
        let key = (1..whole.tokens).rev().find_map(|budget| {
            let ask = Ask {
                budget,
                ..ask(&[], &[prefer])
            };
            let c = here.context_with(&ask, &others).ok()?;
            (c.pieces.len() == 1).then(|| c.pieces[0].key.clone())
        });
        key.unwrap()
    };
    assert_eq!(first("tag=a"), "infra:d-0001");
    assert_eq!(first("tag=b"), own);
}

#[test]
fn a_context_keeps_its_mandatory_rules_and_chooses_the_rest() {
    let mut s = memory();
    let spec = add(&mut s, "spec", "Core", RULES, "");
    let old = add(&mut s, "decision", "The first choice", "Take way one.", "tag = [\"a\"]");
    for i in 0..9 {
        add(
            &mut s,
            "decision",
            &format!("Choice {i}"),
            &format!("Take path {i}."),
            "",
        );
    }
    let plain = s.context(&area(&[], &[])).unwrap();
    assert!(!pieces(&plain).contains(&old.as_str()), "it is too old");

    let c = s.context(&area(&["tag=a"], &[])).unwrap();
    assert_eq!(pieces(&c), [spec.as_str(), &old]);
    assert!(c.pieces[0].mandatory && c.omissions.is_empty());
    assert!(!c.render().contains("one branch at a time"), "that section competes");
    assert!(c.request.contains(" --extra 'tag=a'"), "{}", c.request);

    let c = s.context(&area(&[], &["tag=a"])).unwrap();
    assert!(c.request.contains(" --prefer-extra 'tag=a'"), "{}", c.request);
    let keys = pieces(&c);
    assert_eq!(keys[..2], [spec.as_str(), &old]);
    assert_eq!(keys.len(), 6, "the other places go to the newest ones: {keys:?}");
    let one = Ask {
        decisions: 1,
        ..area(&[], &["tag=a"])
    };
    assert_eq!(pieces(&s.context(&one).unwrap()), [spec.as_str(), &old]);

    // Nobody has it: the rules are there all the same, and the smallest budget is theirs.
    let c = s.context(&area(&["tag=none"], &["tag=a"])).unwrap();
    assert!(c.pieces.iter().all(|p| p.mandatory) && c.pieces.len() == 1);
    let small = Ask {
        budget: 1,
        ..area(&["tag=none"], &[])
    };
    assert!(matches!(s.context(&small), Err(Error::Budget { .. })));
    // A preference nobody meets changes nothing but the command.
    let c = s.context(&area(&[], &["tag=none"])).unwrap();
    assert_eq!((&c.pieces, &c.omissions), (&plain.pieces, &plain.omissions));
}

#[test]
fn links_to_paths_are_chosen_from_and_the_other_side_of_a_conflict_stays() {
    let mut s = Store::in_memory(&cfg()).unwrap();
    for (title, extra) in [("Land by hand", "tag = \"a\""), ("Land by train", "")] {
        let new = New {
            kind: "decision".into(),
            title: title.into(),
            body: format!("{title}."),
            refs: vec!["src/land.rs".into()],
            extra: toml::from_str(extra).unwrap(),
            author: "test".into(),
            at: "2026-12-29".into(),
            ..New::default()
        };
        s.add(&cfg(), new).unwrap();
    }
    let ask = |extra: &[&str], prefer: &[&str]| Ask {
        paths: vec!["src/land.rs".into()],
        areas: Vec::new(),
        ..area(extra, prefer)
    };
    assert_eq!(pieces(&s.context(&ask(&[], &[])).unwrap()), ["d-0002", "d-0001"]);
    assert_eq!(pieces(&s.context(&ask(&[], &["tag=a"])).unwrap()), ["d-0001", "d-0002"]);
    assert_eq!(pieces(&s.context(&ask(&["tag=a"], &[])).unwrap()), ["d-0001"]);
    assert!(s.context(&ask(&["tag=b"], &[])).unwrap().pieces.is_empty());

    s.add_conflict(
        &cfg(),
        NewConflict {
            a: "d-0001".into(),
            b: "d-0002".into(),
            reason: "By hand or not.".into(),
            author: "test".into(),
            at: "2026-12-29".into(),
            ..NewConflict::default()
        },
    )
    .unwrap();
    let c = s.context(&ask(&["tag=a"], &[])).unwrap();
    assert_eq!(c.conflicts.len(), 1);
    assert_eq!(
        (c.pieces[1].key.as_str(), c.pieces[1].reason),
        ("d-0002", Reason::Conflict)
    );
}

/// A store that observes use orders equals by it; a preference comes before that, and the kept
/// place for a new record still goes to one.
#[test]
fn a_preference_comes_before_use() {
    let mut s = memory();
    let keys: Vec<String> = (0..6)
        .map(|i| {
            let extra = if i == 2 { "tag = \"a\"" } else { "" };
            add(
                &mut s,
                "decision",
                &format!("Choice {i}"),
                &format!("Take way {i}."),
                extra,
            )
        })
        .collect();
    s.start_usage(500).unwrap();
    let mut uses = Vec::new();
    for (i, key) in keys.iter().enumerate().take(5) {
        let version = s.record(key).unwrap().version;
        for run in 0..FEW_DELIVERIES + 2 {
            let opened = (i == 0).then_some(Signal::Opened);
            for signal in [Signal::Delivered].into_iter().chain(opened) {
                uses.push(Use {
                    run: format!("run-{run}"),
                    key: key.clone(),
                    version: version.clone(),
                    signal,
                    at: 1000,
                    source: "test".into(),
                    form: (signal == Signal::Delivered).then_some(Form::Short),
                    note: String::new(),
                });
            }
        }
    }
    s.note_uses(&uses).unwrap();
    let chosen = |prefer: &[&str], decisions| {
        let c = s
            .context(&Ask {
                decisions,
                ..area(&[], prefer)
            })
            .unwrap();
        pieces(&c).into_iter().map(String::from).collect::<Vec<_>>()
    };
    let (helped, preferred, new) = (&keys[0], &keys[2], &keys[5]);
    assert_eq!(chosen(&[], 2), [helped.clone(), new.clone()]);
    assert_eq!(chosen(&["tag=a"], 1), [preferred.as_str()]);
    assert_eq!(chosen(&["tag=a"], 2), [preferred.clone(), new.clone()]);
}

/// Records in no area that match strongly, loaded together: single writes would take seconds.
/// They are all that the store then has.
fn load_docs(s: &mut Store, preferred: usize, others: usize) {
    let first = s
        .add(
            &cfg(),
            New {
                kind: "doc".into(),
                title: "Signal lamps".into(),
                body: "Signal lamps.".into(),
                author: "test".into(),
                at: "2026-12-29".into(),
                ..New::default()
            },
        )
        .unwrap()
        .record;
    let all: Vec<Record> = (0..preferred + others)
        .map(|i| {
            let mut r = first.clone();
            r.key = format!("{}-{i}", first.key);
            let tag = if i < preferred { "a" } else { "b" };
            r.extra = toml::from_str(&format!("tag = \"{tag}\"")).unwrap();
            r.version = r.content_version();
            r
        })
        .collect();
    let areas = s.areas().unwrap();
    s.load(&cfg(), &areas, &all).unwrap();
}

/// The places for what the query finds, and the most matches read without a preference, are
/// given by how close a chunk is, and only then by the preference.
#[test]
fn a_preference_does_not_take_the_place_of_a_closer_chunk() {
    let long = format!("{}Signal lamps.", "Many other words stand here. ".repeat(20));
    // Preferred records and others that match better than the one of the area.
    for (preferred, others) in [(14, 0), (1010, 0), (1, 14)] {
        let mut s = memory();
        load_docs(&mut s, preferred, others);
        let near = add(&mut s, "doc", "Of the area", &long, "tag = \"b\"");
        let ask = |prefer: &[&str]| Ask {
            query: Some("signal lamps".into()),
            ..area(&[], prefer)
        };
        let c = s.context(&ask(&["tag=a"])).unwrap();
        let keys = pieces(&c);
        assert!(keys.contains(&near.as_str()), "{preferred} {others}: {keys:?}");
        assert!(keys.contains(&"doc-signal-lamps-0"), "a preferred one: {keys:?}");
        assert_eq!(c.pieces.len() + c.omissions.len(), 12.min(preferred + others + 1));
        // A preference that no match has changes nothing.
        let (none, plain) = (s.context(&ask(&["tag=c"])).unwrap(), s.context(&ask(&[])).unwrap());
        assert_eq!((none.pieces, none.omissions), (plain.pieces, plain.omissions));
    }
}

/// Decisions over their limit and chunks over the budget take no place of what the query finds.
#[test]
fn what_cannot_be_taken_leaves_its_place_to_a_match_that_can() {
    let long = format!("Lamps {}", "and many other words ".repeat(60));
    for (kind, body, budget, pieces_there) in [("decision", "Lamps glow.", 4000, 2), ("doc", long.as_str(), 200, 1)] {
        for areas in [vec![], vec!["core".to_string()]] {
            let mut s = memory();
            for i in 0..13 {
                add(&mut s, kind, &format!("Lamps {i}"), body, "tag = \"a\"");
            }
            let small = add(&mut s, "doc", "Lamps", "Lamps glow.", "tag = \"b\"");
            let ask = Ask {
                query: Some("lamps".into()),
                areas,
                decisions: 1,
                budget,
                ..area(&[], &["tag=a"])
            };
            let c = s.context(&ask).unwrap();
            let keys = pieces(&c);
            assert!(keys.contains(&small.as_str()), "{kind} {:?}: {keys:?}", ask.areas);
            assert_eq!(keys.len(), pieces_there, "{keys:?}");
            // The closest ones that are left out are named, and no more than there are places.
            assert!((11..=12).contains(&c.omissions.len()), "{}", c.omissions.len());
        }
    }
}

/// The places count what is chosen: twelve chunks, two of one record.
#[test]
fn a_preference_does_not_add_places_for_found_chunks() {
    let mut s = memory();
    let part = |i: usize| format!("## Part {i}\n\nLamps glow in part {i}.\n\n");
    let body: String = (0..5).map(part).collect();
    for i in 0..10 {
        add(&mut s, "doc", &format!("Lamps {i}"), &body, "tag = \"a\"");
    }
    let ask = Ask {
        query: Some("lamps".into()),
        budget: 100_000,
        ..area(&[], &["tag=a"])
    };
    let c = s.context(&ask).unwrap();
    assert_eq!((c.pieces.len(), c.omissions.len()), (12, 0));
    for p in &c.pieces {
        assert!(c.pieces.iter().filter(|q| q.key == p.key).count() <= 2);
    }
}

/// The budget is known only when the pieces are chosen: until then a preferred decision does
/// not send the others away.
#[test]
fn a_preferred_decision_that_does_not_fit_gives_its_place_to_another() {
    for used in [false, true] {
        let mut s = memory();
        // The one that fits is the oldest: every newer one is preferred and too long.
        let small = add(&mut s, "decision", "Lamps", "Lamps glow.", "tag = \"b\"");
        let long = format!("Lamps {}", "and many other words ".repeat(60));
        for i in 0..3 {
            add(&mut s, "decision", &format!("Lamps {i}"), &long, "tag = \"a\"");
        }
        if used {
            s.start_usage(500).unwrap();
        }
        for query in [None, Some("lamps".to_string())] {
            let chosen = |budget| {
                let ask = Ask {
                    query: query.clone(),
                    decisions: 1,
                    budget,
                    ..area(&[], &["tag=a"])
                };
                let c = s.context(&ask).unwrap();
                pieces(&c).into_iter().map(String::from).collect::<Vec<_>>()
            };
            assert_eq!(chosen(150), [small.as_str()], "{used} {query:?}");
            let roomy = chosen(4000);
            assert!(roomy.len() == 1 && roomy[0] != small, "{used} {query:?}: {roomy:?}");
        }
    }
}

/// Nor does it send away one that is preferred as well, by another text or by the same one.
#[test]
fn a_decision_that_does_not_fit_gives_its_place_to_an_equally_preferred_one() {
    let long = format!("Lamps {}", "and many other words ".repeat(60));
    for (tag, longs, used) in [("b", 1, false), ("a", 1, false), ("a", 9, false), ("a", 9, true)] {
        let mut s = memory();
        // The oldest: every newer one is too long.
        let small = add(&mut s, "decision", "Lamps", "Lamps glow.", &format!("tag = \"{tag}\""));
        for i in 0..longs {
            add(&mut s, "decision", &format!("Lamps {i}"), &long, "tag = \"a\"");
        }
        if used {
            s.start_usage(500).unwrap();
        }
        for query in [None, Some("lamps".to_string())] {
            let ask = Ask {
                query: query.clone(),
                decisions: 1,
                budget: 150,
                ..area(&[], &["tag=a", "tag=b"])
            };
            let c = s.context(&ask).unwrap();
            assert_eq!(pieces(&c), [small.as_str()], "{tag} {longs} {used} {query:?}");
        }
        // Those that were only tried are not named.
        let c = s.context(&Ask {
            decisions: 1,
            budget: 150,
            ..area(&[], &["tag=a", "tag=b"])
        });
        assert_eq!(c.unwrap().omissions.len(), 1, "{tag} {longs} {used}");
    }
}

/// The places that are left go to the newest ones, as they do without a preference, and not to
/// the area that is named first.
#[test]
fn a_preferred_decision_changes_only_its_own_place() {
    let mut s = memory();
    let old = add(&mut s, "decision", "Old", "Old way.", "");
    let preferred = add(&mut s, "decision", "Preferred", "Preferred way.", "tag = \"a\"");
    s.add_area(Area {
        key: "other".into(),
        title: "Other".into(),
        position: 1,
        parent: None,
        paths: Vec::new(),
        about: String::new(),
    })
    .unwrap();
    let new = New {
        kind: "decision".into(),
        area: Some("other".into()),
        title: "New".into(),
        body: "New way.".into(),
        author: "test".into(),
        at: "2026-12-29".into(),
        ..New::default()
    };
    let new = s.add(&cfg(), new).unwrap().record.key;
    let ask = Ask {
        areas: vec!["core".into(), "other".into()],
        decisions: 2,
        ..area(&[], &["tag=a"])
    };
    let c = s.context(&ask).unwrap();
    assert_eq!(pieces(&c), [preferred.as_str(), &new], "not {old}");
}

#[test]
fn only_the_fields_of_the_current_version_count() {
    let mut s = memory();
    let key = add(&mut s, "decision", "Deploy", "Deploy.", "tag = \"a\"");
    let other = add(&mut s, "decision", "Deploy too", "Deploy.", "");
    let set = |s: &mut Store, extra: &str| {
        let base = s.record(&key).unwrap().version;
        let e = Edit {
            extra: Some(toml::from_str(extra).unwrap()),
            author: "test".into(),
            at: "2026-12-30".into(),
            ..Edit::default()
        };
        s.edit(&cfg(), &key, &base, e).unwrap();
    };
    let has = |s: &Store, field: &str| {
        let listed = s
            .records(&Filter {
                extra: texts(&[field]),
                ..Filter::default()
            })
            .unwrap();
        let listed: Vec<String> = listed.into_iter().map(|r| r.key).collect();
        assert_eq!(found(s, &query("deploy", &[field], &[])), listed);
        assert_eq!(pieces(&s.context(&area(&[field], &[])).unwrap()), listed);
        let first = &found(s, &query("deploy", &[], &[field]))[0];
        assert!(listed.is_empty() || *first == key);
        !listed.is_empty()
    };
    assert!(has(&s, "tag=a"));
    set(&mut s, "tag = \"b\"");
    assert!(!has(&s, "tag=a") && has(&s, "tag=b"));
    set(&mut s, "");
    assert!(!has(&s, "tag=a") && !has(&s, "tag=b"));
    assert_eq!(found(&s, &query("deploy", &[], &[])).len(), 2, "{other} stays too");
}

#[test]
fn a_preferred_replaced_record_stays_after_the_active_ones() {
    let mut s = memory();
    let old = add(&mut s, "decision", "Deploy", "Deploy.", "tag = \"a\"");
    let older = add(&mut s, "decision", "Deploy", "Deploy.", "");
    let new = New {
        kind: "decision".into(),
        area: Some("core".into()),
        title: "Ship by train".into(),
        body: format!("Ship.\n\n{}deploy.", "Many other words stand here. ".repeat(20)),
        replaces: vec![old.clone(), older.clone()],
        author: "test".into(),
        at: "2026-12-29".into(),
        ..New::default()
    };
    let new = s.add(&cfg(), new).unwrap().record.key;
    let all = |extra: &[&str], prefer: &[&str]| {
        let mut keys = found(
            &s,
            &Query {
                all: true,
                ..query("deploy", extra, prefer)
            },
        );
        keys.dedup();
        keys
    };
    assert_eq!(all(&[], &["tag=a"]), [new.clone(), old.clone(), older]);
    assert_eq!(all(&["tag=a"], &[]), [old.as_str()]);
    assert!(found(&s, &query("deploy", &["tag=a"], &[])).is_empty());
    let c = s.context(&area(&[], &["tag=a"])).unwrap();
    assert_eq!(pieces(&c), [new.as_str()]);
}
