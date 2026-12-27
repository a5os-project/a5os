use gio_unix::DesktopAppInfo;
use gtk::{gio, prelude::*};
use lumen_search::{Entry, Index};

pub struct Catalog {
    pub apps: Vec<DesktopAppInfo>,
    pub index: Index,
}

impl Catalog {
    pub fn load() -> Self {
        let mut apps = Vec::new();
        let mut entries = Vec::new();
        for app in gio::AppInfo::all() {
            let Ok(app) = app.downcast::<DesktopAppInfo>() else {
                continue;
            };
            let Some(id) = app.id() else { continue };
            if !app.should_show() || id == "io.github.lumen.Launcher.desktop" {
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
