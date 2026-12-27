//! Harbor SearchProvider2 uses local file URIs as result identities.
use gtk::{gio, glib, prelude::*};
use std::{collections::HashMap, time::Duration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHit {
    pub uri: String,
    pub name: String,
    pub folder: String,
}

type Metadata = HashMap<String, glib::Variant>;

async fn request<T: glib::variant::FromVariant>(
    bus: &gio::DBusConnection,
    method: &str,
    values: &[String],
) -> Result<T, &'static str> {
    bus.call_future(
        Some("io.github.andershfranzen.Harbor"),
        "/io/github/andershfranzen/Harbor/SearchProvider",
        "org.gnome.Shell.SearchProvider2",
        method,
        Some(&(values,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        3500,
    )
    .await
    .ok()
    .and_then(|v| v.get::<(T,)>())
    .map(|r| r.0)
    .ok_or("File search unavailable. Check that Files is installed.")
}

pub async fn search(bus: gio::DBusConnection, query: String) -> Result<Vec<FileHit>, &'static str> {
    glib::timeout_future(Duration::from_millis(100)).await;
    let terms = query
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut ids: Vec<String> = request(&bus, "GetInitialResultSet", &terms).await?;
    ids.retain(|id| id.starts_with("file:///"));
    ids.truncate(6);
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let metas: Vec<Metadata> = request(&bus, "GetResultMetas", &ids).await?;
    Ok(ids
        .into_iter()
        .filter_map(|uri| {
            let meta = metas
                .iter()
                .find(|m| m.get("id").and_then(|v| v.str()) == Some(&uri))?;
            let folder = meta
                .get("description")
                .and_then(|v| v.str())
                .unwrap_or_default();
            let folder = std::path::Path::new(folder)
                .strip_prefix(glib::home_dir())
                .map(|path| std::path::Path::new("~").join(path).display().to_string())
                .unwrap_or_else(|_| folder.into());
            Some(FileHit {
                name: meta.get("name")?.str()?.to_owned(),
                folder,
                uri,
            })
        })
        .collect())
}

impl FileHit {
    pub async fn open(
        &self,
        bus: gio::DBusConnection,
        reveal: bool,
        context: gio::AppLaunchContext,
    ) -> Result<(), &'static str> {
        // Harbor's provider caches only the last search, shared with Shell.
        // Resolve the displayed URI directly even if another search ran.
        gio::File::for_uri(&self.uri)
            .query_info_future(
                "standard::type",
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::DEFAULT,
            )
            .await
            .map_err(|_| "File unavailable. Search again to refresh.")?;
        if reveal {
            bus.call_future(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1",
                "ShowItems",
                Some(&(std::slice::from_ref(&self.uri), "").to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                3000,
            )
            .await
            .map_err(|_| "Could not show this item in Files.")?;
        } else {
            gio::AppInfo::launch_default_for_uri_future(&self.uri, Some(&context))
                .await
                .map_err(|_| "Could not open this file with its default app.")?;
        }
        Ok(())
    }
}
