//! Run with cargo bench -p lumen-search --bench catalog.
use std::{hint::black_box, time::Instant};

use lumen_search::{Entry, Index, Window, WindowIndex};

fn main() {
    let names = [
        "Web Browser",
        "Terminal",
        "Audio Player",
        "File Manager",
        "Calculator",
        "Code Editor",
        "Maps",
        "Photo Viewer",
        "Disk Utility",
        "Calendar",
    ];
    let entries = (0..1000)
        .map(|i| {
            let name = names[i % names.len()];
            Entry {
                id: format!("org.example.app{i}.desktop"),
                name: format!("{name} {}", i / names.len()),
                aliases: vec![
                    format!("app{i}"),
                    format!("Application {i}"),
                    "Example".into(),
                    format!("tool-{}", i % 12),
                    "utility".into(),
                    name.into(),
                ],
            }
        })
        .collect();
    let index = Index::new(entries);
    let queries = [
        "a",
        "c",
        "cal",
        "wb",
        "clndr",
        "tool-7",
        "file manager",
        "app501",
        "viewer 8",
        "missing",
    ];
    let windows = WindowIndex::new(
        (0..100)
            .map(|i| {
                let app = i % 25;
                Window {
                    id: i.to_string(),
                    desktop_id: format!("org.example.app{app}.desktop"),
                    app_name: format!("{} {}", names[app % names.len()], app / names.len()),
                    title: format!("Quarterly plan {i} — Example Team"),
                    workspace: i as u32 % 5 + 1,
                }
            })
            .collect(),
    );
    time_queries("1000 synthetic apps", &queries, |q| index.search(q));
    time_queries("1000 synthetic apps and 100 windows", &queries, |q| {
        index.search_all(q, &windows)
    });
    time_queries(
        "100 windows across 5 workspaces",
        &["@", "@2", "@3 plan", "@5 team", "@1 missing"],
        |q| index.search_all(q, &windows),
    );
}

fn time_queries<T>(label: &str, queries: &[&str], search: impl Fn(&str) -> T) {
    for query in queries {
        black_box(search(query));
    }
    let mut times = Vec::new();
    for query in queries.iter().cycle().take(1000) {
        let start = Instant::now();
        black_box(search(black_box(query)));
        times.push(start.elapsed());
    }
    times.sort_unstable();
    println!(
        "{label}, 1000 warm searches: median {:?}, p95 {:?}",
        times[499], times[949]
    );
}
