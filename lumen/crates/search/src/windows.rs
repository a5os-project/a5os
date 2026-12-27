use std::{cmp::Reverse, collections::HashSet};

use super::{Index, Reason, Record, normalize, strip_desktop_suffix};

/// One eligible window in the current shell snapshot. IDs are opaque.
#[derive(Clone, Debug)]
pub struct Window {
    pub id: String,
    pub desktop_id: String,
    pub app_name: String,
    pub title: String,
    /// One-based, or zero when visible on all workspaces.
    pub workspace: u32,
}

/// Positions refer to the current catalog and window snapshot, respectively.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    App(usize),
    Window { index: usize, app: Option<usize> },
}

/// Build once per opening, in most-recently-used order. Replace the whole
/// snapshot when the windows change so the normalized fields stay in sync.
#[derive(Default)]
pub struct WindowIndex {
    windows: Vec<Window>,
    fields: Vec<WindowFields>,
}

struct WindowFields {
    app: Record,
    title: Record,
}

impl WindowIndex {
    pub fn entries(&self) -> &[Window] {
        &self.windows
    }

    pub fn new(mut windows: Vec<Window>) -> Self {
        let mut seen = HashSet::new();
        windows.retain(|w| !w.id.is_empty() && seen.insert(w.id.clone()));
        let fields = windows
            .iter()
            .map(|w| WindowFields {
                app: Record::new(&w.app_name, []),
                title: Record::new(&w.title, []),
            })
            .collect();
        Self { windows, fields }
    }
}

// For equally strong hits, prefer switching to the requested application
// over launching it, and both over an incidental mention in another title.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Running,
    Installed,
    Title,
}

impl Index {
    /// Search across all workspaces. Prefix with @ to show only windows.
    pub fn search_all(&self, query: &str, windows: &WindowIndex) -> Vec<Match> {
        let query = query.trim_start();
        let window_query = query.strip_prefix('@');
        let query = normalize(window_query.unwrap_or(query));
        let query = strip_desktop_suffix(&query);
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut running = vec![false; self.records.len()];
        let mut hits = Vec::new();

        for (index, (window, fields)) in windows.windows.iter().zip(&windows.fields).enumerate() {
            // Resolve again after every catalog change. A matching display
            // name alone is never permission to launch another application.
            let app = self.by_id.get(&window.desktop_id).copied();
            if let Some(i) = app {
                running[i] = true;
            }
            let linked = app.map(|i| &self.records[i]);
            if let Some((reason, source)) = fields.rank(query, &terms, linked) {
                hits.push(((reason, source, Reverse(0)), Match::Window { index, app }));
            }
        }

        if window_query.is_none() {
            for &i in &self.alphabetical {
                if running[i] {
                    continue;
                }
                let record = &self.records[i];
                if query.is_empty() {
                    hits.push((
                        (Reason::Browse, Source::Installed, Reverse(0)),
                        Match::App(i),
                    ));
                } else if let Some(reason) = record.matches(query, &terms) {
                    hits.push((
                        (reason, Source::Installed, Reverse(record.launches)),
                        Match::App(i),
                    ));
                }
            }
        }
        // Stable ties retain MRU order for windows and catalog order for apps.
        if !query.is_empty() {
            hits.sort_by_key(|&(key, _)| key);
        }
        hits.into_iter().map(|(_, hit)| hit).collect()
    }
}

impl WindowFields {
    fn rank(
        &self,
        query: &str,
        terms: &[&str],
        linked: Option<&Record>,
    ) -> Option<(Reason, Source)> {
        if query.is_empty() {
            return Some((Reason::Browse, Source::Running));
        }
        let names = std::iter::once(&self.app).chain(linked);
        let app_match = names
            .clone()
            .filter_map(|field| field.matches(query, terms))
            .min();
        // Keep all windows of a directly requested app in MRU order, even
        // when an older window has the application name in its title.
        if let Some(reason) = app_match.filter(|r| *r <= Reason::Alias) {
            return Some((reason, Source::Running));
        }
        let title_match = self.title.matches(query, terms);
        let single = app_match
            .map(|r| (r, Source::Running))
            .into_iter()
            .chain(title_match.map(|r| (r, Source::Title)))
            .min();
        if single.is_some() || terms.len() < 2 {
            return single;
        }

        // Each word can match a different field, e.g. "browser quarterly".
        let mut weakest = Reason::Exact;
        for term in terms {
            let best = names
                .clone()
                .chain([&self.title])
                .filter_map(|field| field.match_term(term))
                .min()?;
            weakest = weakest.max(best);
        }
        Some((weakest, Source::Title))
    }
}
