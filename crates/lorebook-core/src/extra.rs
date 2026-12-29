//! Extra head fields in a question: records that have a text in a field of the project's own.

use std::collections::HashSet;

use toml::Value;

use crate::head::check_extra_name;
use crate::{Error, Result, Store};

/// A text that an extra field of a record has: the whole value, or one element of a list. A
/// record without the field does not have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraText {
    pub name: String,
    pub text: String,
}

impl ExtraText {
    /// Reads `NAME=TEXT`. Refused: a name that no extra field can have, and an empty text.
    pub fn parse(s: &str) -> Result<ExtraText> {
        let (name, text) = s
            .split_once('=')
            .filter(|(_, text)| !text.is_empty())
            .ok_or_else(|| Error::Rule("write it as NAME=TEXT, with a text".into()))?;
        check_extra_name(name)?;
        Ok(ExtraText {
            name: name.into(),
            text: text.into(),
        })
    }

    /// Whether the extra fields of a record have the text, to the letter.
    pub fn is_in(&self, extra: &toml::Table) -> bool {
        match extra.get(&self.name) {
            Some(Value::Array(all)) => all.iter().any(|v| self.is(v)),
            Some(v) => self.is(v),
            None => false,
        }
    }

    /// A number, a date or a truth value in a head written by hand counts as `lb show` prints it.
    fn is(&self, v: &Value) -> bool {
        match v {
            Value::String(s) => *s == self.text,
            Value::Array(_) | Value::Table(_) => false,
            other => other.to_string() == self.text,
        }
    }
}

/// What the extra fields of a question mean in one store: keys of records in any state.
#[derive(Default)]
pub(crate) struct Chosen {
    /// The only records that count; `None` is all of them.
    pub only: Option<HashSet<String>>,
    /// The records to put first, all of them among `only`.
    pub preferred: HashSet<String>,
}

impl Chosen {
    pub fn has(&self, key: &str) -> bool {
        self.only.as_ref().is_none_or(|o| o.contains(key))
    }
}

impl Store {
    /// Reads the extra fields of every record once, and not at all when nothing is asked of them.
    pub(crate) fn chosen(&self, every: &[ExtraText], prefer: &[ExtraText]) -> Result<Chosen> {
        let mut out = Chosen {
            only: (!every.is_empty()).then(HashSet::new),
            preferred: HashSet::new(),
        };
        if every.is_empty() && prefer.is_empty() {
            return Ok(out);
        }
        let mut st = self.conn.prepare_cached(
            "SELECT r.key, v.extra FROM records r JOIN versions v ON v.record_id = r.id \
             AND v.seq = (SELECT MAX(seq) FROM versions WHERE record_id = r.id AND carrier IS NULL) \
             WHERE v.extra <> ''",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (key, extra) = row?;
            // Fields that cannot be read are none, as in the record itself.
            let extra = toml::from_str(&extra).unwrap_or_default();
            if !every.iter().all(|w| w.is_in(&extra)) {
                continue;
            }
            if prefer.iter().any(|w| w.is_in(&extra)) {
                out.preferred.insert(key.clone());
            }
            if let Some(only) = &mut out.only {
                only.insert(key);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ask, Config, Filter, New, Query};

    #[test]
    fn a_text_is_the_whole_value_or_an_element() {
        let extra: toml::Table = toml::from_str(
            "release = \"1.10\"\ntag = [\"seats\", \"a = b\"]\nround = 3\ndone = true\nday = 2026-12-29\n\
             deep = [[\"seats\"]]\n[of]\ntag = \"seats\"\n",
        )
        .unwrap();
        for (question, answer) in [
            ("release=1.10", true),
            ("release=1.1", false),
            ("release=1", false),
            ("tag=seats", true),
            ("tag=Seats", false),
            ("tag=seat", false),
            ("tag=a = b", true),
            ("round=3", true),
            ("done=true", true),
            ("day=2026-12-29", true),
            ("deep=seats", false),
            ("of=seats", false),
            ("missing=seats", false),
        ] {
            assert_eq!(ExtraText::parse(question).unwrap().is_in(&extra), answer, "{question}");
        }
    }

    /// Only a damaged store has such fields. The record is there, without them, for every reader.
    #[test]
    fn fields_that_cannot_be_read_match_nothing() {
        let cfg = Config::parse("").unwrap();
        let mut s = Store::in_memory(&cfg).unwrap();
        for title in ["Deploy one", "Deploy two"] {
            let new = New {
                kind: "decision".into(),
                title: title.into(),
                body: "Deploy.".into(),
                extra: toml::from_str("tag = \"a\"").unwrap(),
                author: "test".into(),
                at: "2026-12-29".into(),
                ..New::default()
            };
            s.add(&cfg, new).unwrap();
        }
        let broken = "UPDATE versions SET extra = 'tag = \"a' WHERE title = 'Deploy one'";
        assert_eq!(s.conn.execute(broken, []).unwrap(), 1);
        let tag = || vec![ExtraText::parse("tag=a").unwrap()];
        let listed = |extra| {
            let f = Filter {
                extra,
                ..Filter::default()
            };
            s.records(&f).unwrap().into_iter().map(|r| r.key).collect::<Vec<_>>()
        };
        let found = |extra, prefer_extra| {
            let q = Query {
                text: "deploy".into(),
                extra,
                prefer_extra,
                ..Query::default()
            };
            s.search(&q).unwrap().into_iter().map(|h| h.key).collect::<Vec<_>>()
        };
        let read = |extra| {
            let ask = Ask {
                query: Some("deploy".into()),
                extra,
                ..Ask::default()
            };
            let c = s.context(&ask).unwrap();
            c.pieces.into_iter().map(|p| p.key).collect::<Vec<_>>()
        };
        assert_eq!(listed(vec![]), ["d-0001", "d-0002"]);
        assert_eq!(found(vec![], tag()), ["d-0002", "d-0001"]);
        assert_eq!(read(vec![]).len(), 2);
        for keys in [listed(tag()), found(tag(), vec![]), read(tag())] {
            assert_eq!(keys, ["d-0002"]);
        }
    }

    #[test]
    fn a_question_that_no_field_can_answer_is_refused() {
        for s in ["ticket", "ticket=", "=x", "a b=x", "title=x", "area=x"] {
            assert!(ExtraText::parse(s).is_err(), "{s}");
        }
        assert!(
            ExtraText::parse("cue_role=fix").is_ok(),
            "the cue of a lesson can be asked"
        );
    }
}
