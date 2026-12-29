//! Translates the texts that the crates write, with the values that they carry.
//!
//! `messages/texts-<language>.json` has each English text as it is in the code, with `{}` where
//! a value goes, and its translation, whose `{}` take the same values in order, or `{0}`, `{1}`
//! where the order changes. The code joins texts, as `place: text`, `text. text`, or
//! `text; text`, and puts some inside others. Of all the ways to read a text, the one whose
//! words are best known wins. What has no translation stays in English, and so do names and
//! numbers.
use super::Lang;
use std::{collections::BTreeMap, sync::OnceLock};

struct Texts {
    exact: BTreeMap<String, String>,
    /// Texts with values, the most specific ones first.
    patterns: Vec<Pattern>,
}

struct Pattern {
    /// What the English text has around its values: one more than values.
    around: Vec<String>,
    translation: String,
    /// Bytes of `around`.
    known: usize,
    /// Whether it has two words, which tell it from the name of something of the user.
    distinct: bool,
}

fn texts(lang: Lang) -> Option<&'static Texts> {
    static ES: OnceLock<Texts> = OnceLock::new();
    match lang {
        Lang::Es => {
            Some(ES.get_or_init(|| Texts::read(include_str!("../../messages/texts-es.json"))))
        }
        Lang::En | Lang::Pt => None,
    }
}

/// The text in another language, or `None` when nothing of it has a translation.
pub(super) fn translate(text: &str, lang: Lang) -> Option<String> {
    let mut reader = Reader {
        texts: texts(lang)?,
        read: BTreeMap::new(),
    };
    let found = reader.text(text);
    (found.known > 0).then_some(found.text)
}

impl Texts {
    fn read(source: &str) -> Self {
        let all: BTreeMap<String, String> = serde_json::from_str(source).unwrap_or_default();
        let mut exact = BTreeMap::new();
        let mut patterns = Vec::new();
        for (text, translation) in all {
            // A sentence that the code adds after another one starts with a space.
            let (text, translation) = if text.ends_with('.') {
                (text.trim_start(), translation.trim_start())
            } else {
                (&text[..], &translation[..])
            };
            if text.contains("{}") {
                let around: Vec<_> = text.split("{}").map(String::from).collect();
                patterns.push(Pattern {
                    distinct: around.iter().map(|a| words(a)).sum::<usize>() > 1,
                    known: around.iter().map(String::len).sum(),
                    around,
                    translation: translation.into(),
                });
            } else {
                exact.insert(text.into(), translation.into());
            }
        }
        patterns.sort_by_key(|p: &Pattern| std::cmp::Reverse(p.known));
        Self { exact, patterns }
    }
}

/// A text in the other language, and how many of its bytes the catalog knows.
#[derive(Clone)]
struct Found {
    text: String,
    known: usize,
}

impl Found {
    fn unknown(text: &str) -> Self {
        Self {
            text: text.into(),
            known: 0,
        }
    }

    fn better(&mut self, other: Self) {
        if other.known > self.known {
            *self = other;
        }
    }
}

/// Reads one text, and remembers its parts.
struct Reader<'t> {
    texts: &'t Texts,
    read: BTreeMap<String, Found>,
}

impl Reader<'_> {
    fn text(&mut self, text: &str) -> Found {
        if let Some(found) = self.read.get(text) {
            return found.clone();
        }
        if let Some(text) = text.strip_prefix(' ') {
            let mut found = self.text(text);
            found.text.insert(0, ' ');
            return found;
        }
        let mut best = self.exact(text);
        if best.known == 0 {
            for between in [". ", ": ", "; "] {
                for (at, _) in text.match_indices(between) {
                    // The full stop belongs to the sentence.
                    let end = at + usize::from(between == ". ");
                    let first = self.text(&text[..end]);
                    let rest = self.text(&text[at + 2..]);
                    if first.known + rest.known == 0 {
                        continue;
                    }
                    best.better(Found {
                        text: first.text + &between[end - at..] + &rest.text,
                        known: first.known + between.len() + rest.known,
                    });
                }
            }
            // The code may have added the full stop.
            if let Some(without) = text.strip_suffix('.') {
                let mut found = self.text(without);
                found.text.push('.');
                best.better(found);
            }
            self.patterns(text, &mut best, Pattern::fits_text);
        }
        self.read.insert(text.into(), best.clone());
        best
    }

    fn exact(&self, text: &str) -> Found {
        match self.texts.exact.get(text) {
            Some(found) => Found {
                text: found.clone(),
                known: text.len(),
            },
            None => Found::unknown(text),
        }
    }

    fn patterns(&mut self, text: &str, best: &mut Found, fits: fn(&Pattern) -> bool) {
        let texts = self.texts;
        for pattern in texts.patterns.iter().filter(|p| fits(p)) {
            let Some(values) = pattern.values(text) else {
                continue;
            };
            // A sentence is not a name, as in `piece {}`.
            let names = !pattern.distinct && !pattern.around[0].ends_with(": ");
            if names && values.last().is_some_and(|v| v.ends_with('.')) {
                continue;
            }
            let values: Vec<_> = (values.into_iter().zip(&pattern.around))
                .map(|(value, before)| {
                    // The code writes what a text starts with: it is not the name of something.
                    if before.is_empty() || before.ends_with(": ") {
                        self.text(value)
                    } else {
                        self.value(value)
                    }
                })
                .collect();
            best.better(pattern.fill(&values));
        }
    }

    /// A value: another text of the code, or something of the user, which stays.
    fn value(&mut self, value: &str) -> Found {
        if value.ends_with('.') || value.contains(": ") {
            return self.text(value);
        }
        let mut best = self.exact(value);
        if best.known == 0 {
            // The full stop of the text may be that of its value.
            let mut whole = self.exact(&format!("{value}."));
            whole.text.truncate(whole.text.trim_end_matches('.').len());
            best.better(whole);
            self.patterns(value, &mut best, Pattern::fits_value);
        }
        best
    }
}

impl Pattern {
    /// One word is enough only where the text starts with it, as in `beam {}`, or in a sentence,
    /// as in `{} needs {}.`.
    fn fits_text(&self) -> bool {
        self.distinct || !self.around[0].is_empty() || self.translation.ends_with('.')
    }

    /// A value such as `beam 2` may be a name of the user. Members and nodes have only numbers.
    fn fits_value(&self) -> bool {
        self.distinct || matches!(self.around[0].as_str(), "member " | "node ")
    }

    /// The values of a text, if it is this one.
    fn values<'t>(&self, text: &'t str) -> Option<Vec<&'t str>> {
        let (first, others) = self.around.split_first()?;
        let (last, middle) = others.split_last()?;
        let mut rest = text
            .strip_prefix(first.as_str())?
            .strip_suffix(last.as_str())?;
        let mut values = Vec::with_capacity(others.len());
        for between in middle {
            let at = rest.find(between.as_str())?;
            values.push(&rest[..at]);
            rest = &rest[at + between.len()..];
        }
        values.push(rest);
        Some(values)
    }

    fn fill(&self, values: &[Found]) -> Found {
        let mut text = String::new();
        let mut rest = self.translation.as_str();
        let mut next = 0;
        while let Some((before, after)) = rest.split_once('{') {
            text.push_str(before);
            let Some((place, after)) = after.split_once('}') else {
                break;
            };
            if let Some(value) = values.get(place.parse().unwrap_or(next)) {
                text.push_str(&value.text);
            }
            next += 1;
            rest = after;
        }
        Found {
            text: text + rest,
            known: self.known + values.iter().map(|v| v.known).sum::<usize>(),
        }
    }
}

fn words(text: &str) -> usize {
    let letters = |w: &&str| w.chars().filter(|c| c.is_alphabetic()).count() > 1;
    text.split_whitespace().filter(letters).count()
}
