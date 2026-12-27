use gio_unix::DesktopAppInfo;
use gtk::{gio, prelude::*};
use lumen_search::{Entry, Index};

pub struct Catalog {
    pub apps: Vec<DesktopAppInfo>,
    pub index: Index,
}

// P2's X shortcut launches the first default-profile Chromium X app.
// Keep its stable, pinnable ID and avoid a second result for that same app.
fn chromium_x(id: &str, name: &str) -> bool {
    name == "X"
        && id
            .strip_prefix("chrome-")
            .and_then(|s| s.strip_suffix("-Default.desktop"))
            .is_some_and(|app| app.len() == 32 && app.bytes().all(|c| (b'a'..=b'p').contains(&c)))
}

impl Catalog {
    pub fn load() -> Self {
        let mut apps = Vec::new();
        let mut entries = Vec::new();
        let installed = gio::AppInfo::all();
        let duplicate = installed
            .iter()
            .any(|app| {
                app.id().as_deref() == Some("p2-x.desktop")
                    && app.should_show()
                    && app.name() == "X"
                    && app.executable().is_some_and(|path| {
                        path.to_string_lossy()
                            .trim_matches('"')
                            .ends_with("/p2/x-launch")
                    })
            })
            .then(|| {
                installed
                    .iter()
                    .filter(|app| app.should_show())
                    .filter_map(|app| app.id().filter(|id| chromium_x(id, &app.name())))
                    .min()
            })
            .flatten();
        for app in installed {
            let Ok(app) = app.downcast::<DesktopAppInfo>() else {
                continue;
            };
            let Some(id) = app.id() else { continue };
            if !app.should_show()
                || id == "io.github.lumen.Launcher.desktop"
                || duplicate.as_ref() == Some(&id)
            {
                continue;
            }

            let mut aliases = vec![app.name().to_string()];
            aliases.extend(app.keywords().into_iter().map(String::from));
            if let Some(generic) = app.generic_name() {
                aliases.push(generic.into());
            }
            if let Some(path) = app.executable()
                && let Some(exe) = path.file_name()
            {
                aliases.push(exe.to_string_lossy().into());
            }
            entries.push(Entry {
                id: id.into(),
                name: app.display_name().into(),
                aliases,
            });
            apps.push(app);
        }

        Self {
            apps,
            index: Index::new(entries),
        }
    }
}
