//! A display-independent index. Hits refer to positions in the original input,
//! so the launcher can keep its own platform-specific app objects.
use std::{cmp::Reverse, collections::HashMap, fmt};

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

mod windows;
pub use windows::{Match, Window, WindowIndex};

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub reason: Reason,
}

/// Ordered from strongest to weakest. The weakest required term determines
/// the reason for a multi-term match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    Exact,
    Prefix,
    WordStart,
    Initials,
    Alias,
    AliasPrefix,
    Substring,
    AliasSubstring,
    Fuzzy,
    Browse,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Exact => "exact name",
            Self::Prefix => "name prefix",
            Self::WordStart => "word start",
            Self::Initials => "initials",
            Self::Alias => "exact alias",
            Self::AliasPrefix => "alias prefix",
            Self::Substring => "substring",
            Self::AliasSubstring => "alias substring",
            Self::Fuzzy => "fuzzy",
            Self::Browse => "alphabetical",
        })
    }
}

struct Record {
    name: String,
    initials: String,
    aliases: Vec<String>,
    launches: u8,
}

pub struct Index {
    records: Vec<Record>,
    alphabetical: Vec<usize>,
    by_id: HashMap<String, usize>,
}

fn normalize(input: &str) -> String {
    input
        .trim()
        .nfkd()
        .flat_map(char::to_lowercase)
        .filter(|&ch| !is_combining_mark(ch))
        .collect()
}

impl Index {
    pub fn new(entries: Vec<Entry>) -> Self {
        let records: Vec<_> = entries
            .iter()
            .map(|entry| {
                let id = entry.id.strip_suffix(".desktop").unwrap_or(&entry.id);
                let aliases = entry.aliases.iter().map(String::as_str).chain([id]);
                Record::new(&entry.name, aliases)
            })
            .collect();

        let mut alphabetical: Vec<_> = (0..records.len()).collect();
        alphabetical.sort_by_key(|&i| (&records[i].name, &entries[i].id));
        let by_id = entries
            .into_iter()
            .enumerate()
            .filter(|(_, entry)| !entry.id.is_empty())
            .map(|(i, entry)| (entry.id, i))
            .collect();
        Self {
            records,
            alphabetical,
            by_id,
        }
    }

    /// Call after a successful launch, using the same snapshot as the hit.
    /// The small session-only bonus cannot lift an app above a stronger tier.
    pub fn record_launch(&mut self, index: usize) {
        if let Some(record) = self.records.get_mut(index) {
            record.launches = (record.launches + 1).min(8);
        }
    }

    pub fn search(&self, query: &str) -> Vec<Hit> {
        let query = normalize(query);
        if query.is_empty() {
            return self
                .alphabetical
                .iter()
                .map(|&index| Hit {
                    index,
                    reason: Reason::Browse,
                })
                .collect();
        }

        let query = strip_desktop_suffix(&query);
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut hits = Vec::new();
        for &index in &self.alphabetical {
            let record = &self.records[index];
            if let Some(reason) = record.matches(query, &terms) {
                hits.push(Hit { index, reason });
            }
        }
        // Stable sort preserves alphabetical order and desktop ID tie-breaking.
        hits.sort_by_key(|hit| {
            let record = &self.records[hit.index];
            (hit.reason, Reverse(record.launches))
        });
        hits
    }
}

fn strip_desktop_suffix(query: &str) -> &str {
    query
        .strip_suffix(".desktop")
        .filter(|q| !q.is_empty())
        .unwrap_or(query)
}

impl Record {
    fn new<'a>(name: &str, aliases: impl IntoIterator<Item = &'a str>) -> Self {
        let name = normalize(name);
        let initials = name
            .split(|ch: char| !ch.is_alphanumeric())
            .filter_map(|word| word.chars().next())
            .collect();
        let mut aliases: Vec<_> = aliases
            .into_iter()
            .map(normalize)
            .filter(|alias| !alias.is_empty() && *alias != name)
            .collect();
        aliases.sort_unstable();
        aliases.dedup();
        Self {
            name,
            initials,
            aliases,
            launches: 0,
        }
    }

    fn matches(&self, query: &str, terms: &[&str]) -> Option<Reason> {
        if self.name == query {
            return Some(Reason::Exact);
        }
        if self.name.starts_with(query) {
            return Some(Reason::Prefix);
        }
        let mut weakest = Reason::Exact;
        for term in terms {
            weakest = weakest.max(self.match_term(term)?);
        }
        Some(weakest)
    }

    fn match_term(&self, term: &str) -> Option<Reason> {
        let mut best = None;
        for (offset, _) in self.name.match_indices(term) {
            if at_word_start(&self.name, offset) {
                return Some(Reason::WordStart);
            }
            best = Some(Reason::Substring);
        }
        if self.initials.starts_with(term) {
            return Some(Reason::Initials);
        }
        for alias in &self.aliases {
            if alias == term {
                return Some(Reason::Alias);
            }
            for (offset, _) in alias.match_indices(term) {
                let reason = if at_word_start(alias, offset) {
                    Reason::AliasPrefix
                } else {
                    Reason::AliasSubstring
                };
                best = Some(best.map_or(reason, |old| old.min(reason)));
                if reason == Reason::AliasPrefix {
                    break;
                }
            }
        }
        // Avoid noisy matches against long lists of metadata or short queries.
        best.or_else(|| {
            let mut remaining = self.name.chars();
            (term.chars().nth(2).is_some()
                && term
                    .chars()
                    .all(|c| remaining.any(|candidate| candidate == c)))
            .then_some(Reason::Fuzzy)
        })
    }
}

fn at_word_start(field: &str, offset: usize) -> bool {
    !field[..offset].ends_with(char::is_alphanumeric)
}
