//! Public freedesktop file-manager and GNOME Shell search-provider protocols.
use crate::{
    state::{Settings, home},
    window::Browser,
};
use adw::prelude::*;
use gtk::{gio, glib};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    rc::Rc,
    time::Duration,
};

const FM: &str = "org.freedesktop.FileManager1";
const SEARCH: &str = "org.gnome.Shell.SearchProvider2";
const API: &str = r#"<node>
<interface name="org.freedesktop.FileManager1">
<property name="OpenLocations" type="as" access="read"/>
<method name="ShowFolders"><arg type="as"/><arg type="s"/></method>
<method name="ShowItems"><arg type="as"/><arg type="s"/></method>
<method name="ShowItemProperties"><arg type="as"/><arg type="s"/></method>
</interface>
<interface name="org.gnome.Shell.SearchProvider2">
<method name="GetInitialResultSet"><arg type="as"/><arg type="as" direction="out"/></method>
<method name="GetSubsearchResultSet"><arg type="as"/><arg type="as"/><arg type="as" direction="out"/></method>
<method name="GetResultMetas"><arg type="as"/><arg type="aa{sv}" direction="out"/></method>
<method name="ActivateResult"><arg type="s"/><arg type="as"/><arg type="u"/></method>
<method name="LaunchSearch"><arg type="as"/><arg type="u"/></method>
<method name="XUbuntuCancel"/>
</interface>
</node>"#;

struct Hit {
    file: gio::File,
    info: gio::FileInfo,
}

fn metadata(hit: &Hit) -> HashMap<String, glib::Variant> {
    let description = hit
        .file
        .parent()
        .map(|p| p.parse_name().to_string())
        .unwrap_or_default();
    let mut row = HashMap::from([
        ("id".into(), hit.file.uri().to_variant()),
        ("name".into(), hit.info.display_name().to_variant()),
        ("description".into(), description.to_variant()),
    ]);
    if let Some(icon) =
        crate::places::file_icon(&hit.file, &hit.info).and_then(|icon| icon.to_string())
    {
        row.insert("gicon".into(), icon.to_variant());
    }
    row
}

fn rank(name: &str, query: &str, terms: &[&str]) -> Option<u8> {
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else if terms.iter().all(|term| {
        name.split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(term))
    }) {
        Some(2)
    } else if terms.iter().all(|term| name.contains(term)) {
        Some(3)
    } else {
        None
    }
}

async fn find(dir: gio::File, query: String, settings: Settings) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    if query.len() > 4096 || query.chars().count() < 2 {
        return vec![];
    }
    let terms = query.split_whitespace().collect::<Vec<_>>();
    let recurse = settings.recursion == "all" || (settings.recursion == "local" && dir.is_native());
    let indexed = if settings.default_contents {
        glib::future_with_timeout(
            Duration::from_millis(150),
            crate::index::search(&dir, &query, settings.hidden),
        )
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|file| file.uri())
        .collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    // Bound latency and space even for broad queries. Keep the best matches
    // seen before the deadline, rather than the first directory's results.
    let mut hits = BTreeMap::new();
    const ATTRS: &str = concat!(
        "standard::name,standard::display-name,standard::type,standard::is-hidden,",
        "standard::is-backup,standard::is-symlink,standard::icon,standard::content-type,standard::size"
    );
    let walk = async {
        let mut queue = VecDeque::from([(dir, 0usize)]);
        while let Some((folder, depth)) = queue.pop_front() {
            let Ok(iter) = folder
                .enumerate_children_future(
                    ATTRS,
                    gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                    glib::Priority::LOW,
                )
                .await
            else {
                continue;
            };
            while let Ok(batch) = iter.next_files_future(100, glib::Priority::LOW).await {
                if batch.is_empty() {
                    break;
                }
                for info in batch {
                    if !settings.hidden
                        && (info.boolean("standard::is-hidden")
                            || info.boolean("standard::is-backup"))
                    {
                        continue;
                    }
                    let file = iter.child(&info);
                    if recurse
                        && info.file_type() == gio::FileType::Directory
                        && !info.boolean("standard::is-symlink")
                    {
                        queue.push_back((file.clone(), depth + 1));
                    }
                    let name = info.display_name().to_lowercase();
                    let score = if let Some(score) = rank(&name, &query, &terms) {
                        score
                    } else if settings.default_contents
                        && (indexed.contains(&file.uri())
                            || (info.has_attribute("standard::size")
                                && info.size() <= 2 * 1024 * 1024
                                && info.content_type().is_some_and(|t| {
                                    t.starts_with("text/")
                                        || gio::content_type_is_a(&t, "text/plain")
                                })
                                && crate::view::text_matches(&file, &info, &terms).await))
                    {
                        4
                    } else {
                        continue;
                    };
                    hits.insert((score, depth, name, file.uri()), Hit { file, info });
                    if hits.len() > 24 {
                        hits.pop_last();
                    }
                }
            }
        }
    };
    let _ = glib::future_with_timeout(Duration::from_millis(450), walk).await;
    hits.into_values().collect()
}

pub fn register(
    app: &adw::Application,
    settings: Rc<RefCell<Settings>>,
) -> anyhow::Result<gio::DBusConnection> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let node = gio::DBusNodeInfo::for_xml(API)?;
    let config = settings.clone();
    let weak = app.downgrade();
    bus.register_object(
        "/org/freedesktop/FileManager1",
        &node.lookup_interface(FM).unwrap(),
    )
    .property(|_, _, _, _, _| Browser::locations().to_variant())
    .method_call(move |_, _, _, _, method, args, reply| {
        let files: Vec<_> = args
            .child_get::<Vec<String>>(0)
            .iter()
            .map(|uri| gio::File::for_uri(uri))
            .collect();
        if let Some(app) = weak.upgrade()
            && !files.is_empty()
        {
            match method {
                "ShowItems" => Browser::reveal(&app, config.clone(), &files),
                "ShowItemProperties" => Browser::show_properties(&app, config.clone(), files),
                _ => {
                    Browser::present(&app, config.clone(), &files);
                }
            }
        }
        reply.return_value(None);
    })
    .build()?;
    let weak = app.downgrade();
    let cache = Rc::new(RefCell::new(Vec::<Hit>::new()));
    let active = RefCell::new(gio::Cancellable::new());
    bus.register_object(
        "/io/github/andershfranzen/Harbor/SearchProvider",
        &node.lookup_interface(SEARCH).unwrap(),
    )
    .method_call(move |_, _, _, _, method, args, reply| {
        let Some(app) = weak.upgrade() else { return };
        match method {
            "GetInitialResultSet" | "GetSubsearchResultSet" => {
                let query = args
                    .child_get::<Vec<String>>(usize::from(method == "GetSubsearchResultSet"))
                    .join(" ");
                let cache = cache.clone();
                let cancel = gio::Cancellable::new();
                active.replace(cancel.clone()).cancel();
                let preferences = settings.borrow().clone();
                if app.windows().is_empty() {
                    app.set_inactivity_timeout(15000);
                }
                let hold = app.hold();
                glib::spawn_future_local(async move {
                    let _hold = hold;
                    let mut uris = vec![];
                    if let Ok(hits) =
                        gio::CancellableFuture::new(find(home(), query, preferences), cancel).await
                    {
                        uris = hits
                            .iter()
                            .map(|hit| hit.file.uri().to_string())
                            .collect::<Vec<_>>();
                        cache.replace(hits);
                    }
                    reply.return_value(Some(&(uris,).to_variant()));
                });
                return;
            }
            "GetResultMetas" => {
                let rows = args
                    .child_get::<Vec<String>>(0)
                    .into_iter()
                    .filter_map(|uri| {
                        cache
                            .borrow()
                            .iter()
                            .find(|hit| hit.file.uri().as_str() == uri)
                            .map(metadata)
                    })
                    .collect::<Vec<_>>();
                reply.return_value(Some(&(rows,).to_variant()));
                return;
            }
            "ActivateResult" => {
                let uri = args.child_get::<String>(0);
                if let Some(hit) = cache
                    .borrow()
                    .iter()
                    .find(|hit| hit.file.uri().as_str() == uri)
                {
                    let f = &hit.file;
                    if f.path().is_some_and(|p| p.is_dir()) {
                        Browser::present(&app, settings.clone(), std::slice::from_ref(f));
                    } else {
                        let file = f.clone();
                        let config = settings.clone();
                        let app = app.clone();
                        let hold = app.hold();
                        glib::spawn_future_local(async move {
                            let _hold = hold;
                            if gio::AppInfo::launch_default_for_uri_future(
                                &file.uri(),
                                gio::AppLaunchContext::NONE,
                            )
                            .await
                            .is_err()
                            {
                                Browser::reveal(&app, config, &[file]);
                            }
                        });
                    }
                }
            }
            "LaunchSearch" => Browser::search_home(
                &app,
                settings.clone(),
                &args.child_get::<Vec<String>>(0).join(" "),
            ),
            "XUbuntuCancel" => active.borrow().cancel(),
            _ => {}
        }
        reply.return_value(None)
    })
    .build()?;
    Ok(bus)
}

pub fn locations_changed(app: &gtk::Application) {
    if !app.is_registered() {
        return;
    }
    let Some(bus) = app.dbus_connection() else {
        return;
    };
    let changed = HashMap::from([("OpenLocations", Browser::locations().to_variant())]);
    let _ = bus.emit_signal(
        None,
        "/org/freedesktop/FileManager1",
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        Some(&(FM, changed, Vec::<String>::new()).to_variant()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn search_honors_scope_and_ranks_before_truncating() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        fs::create_dir(base.join("archive")).unwrap();
        fs::write(base.join("archive/Needle"), "").unwrap();
        fs::write(base.join(".needle"), "").unwrap();
        fs::write(base.join("notes.txt"), "needle").unwrap();
        let dir = gio::File::for_path(base);
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    let mut options = Settings {
                        recursion: "off".into(),
                        ..Settings::default()
                    };
                    assert!(
                        find(dir.clone(), "needle".into(), options.clone())
                            .await
                            .is_empty()
                    );
                    options.hidden = true;
                    let visible = find(dir.clone(), "needle".into(), options).await;
                    assert_eq!(visible.len(), 1);
                    assert_eq!(visible[0].info.display_name(), ".needle");

                    for i in 0..30 {
                        fs::write(base.join(format!("needle-{i}")), "").unwrap();
                    }
                    let results = find(dir, "needle".into(), Settings::default()).await;
                    assert_eq!(results.len(), 24);
                    assert_eq!(results[0].info.display_name(), "Needle");
                    assert_eq!(results[1].info.display_name(), "needle-0");
                });
            })
            .unwrap();
    }
}
