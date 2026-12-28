pub(crate) mod bookmarks;
mod devices;
use devices::{Device, Open};
mod stars;
mod tailscale;
use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};

pub(crate) fn folders() -> impl Iterator<Item = (std::path::PathBuf, &'static str, &'static str)> {
    use glib::UserDirectory::*;
    [
        (Documents, "Documents", "folder-documents-symbolic"),
        (Downloads, "Downloads", "folder-download-symbolic"),
        (Music, "Music", "folder-music-symbolic"),
        (Pictures, "Pictures", "folder-pictures-symbolic"),
        (Videos, "Videos", "folder-videos-symbolic"),
    ]
    .into_iter()
    .map(|(kind, name, symbol)| {
        let path = glib::user_special_dir(kind).unwrap_or_else(|| glib::home_dir().join(name));
        (path, name, symbol)
    })
}

pub(crate) fn bookmark_symbol(dir: &gio::File) -> &'static str {
    let Some(path) = dir.path() else {
        return "folder-remote-symbolic";
    };
    if path == glib::home_dir() {
        return "user-home-symbolic";
    }
    let basename = path.file_name().and_then(|name| name.to_str());
    if let Some((_, _, symbol)) =
        folders().find(|(p, name, _)| p == &path || basename == Some(name))
    {
        return symbol;
    }
    if basename == Some("Projects") {
        "folder-projects-symbolic"
    } else {
        "folder-symbolic"
    }
}

// GIO knows the XDG directories, but Projects has no XDG entry. Only
// specialize the generic icon for ~/Projects. Keep provider icons intact.
pub(crate) fn file_icon(file: &gio::File, info: &gio::FileInfo) -> Option<gio::Icon> {
    let icon = info.icon()?;
    if info.file_type() == gio::FileType::Directory
        && file.basename().as_deref() == Some(std::path::Path::new("Projects"))
        && file.equal(&crate::state::home().child("Projects"))
        && let Some(themed) = icon.downcast_ref::<gio::ThemedIcon>()
        && matches!(
            themed.names().first().map(|name| name.as_str()),
            Some("inode-directory" | "folder")
        )
    {
        return Some(gio::ThemedIcon::from_names(&["folder-projects", "folder"]).upcast());
    }
    Some(icon)
}

pub(crate) fn place_row(name: &str, image: gtk::Image) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    body.set_margin_start(4);
    body.set_margin_end(4);
    body.set_height_request(32);
    image.add_css_class("place-icon");
    image.set_margin_end(6);
    body.append(&image);
    let label = gtk::Label::builder()
        .label(name)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    body.append(&label);
    body
}

pub enum Event {
    Open(gio::File),
    Tab(gio::File),
    Window(gio::File),
    Drop(Vec<gio::File>, gio::File, crate::view::DropAction),
    StarMoved(gio::File, gio::File),
    StarsChanged,
    EmptyTrash,
}

type Handler = Box<dyn Fn(Event)>;
#[derive(Clone)]
enum Target {
    Location(gio::File),
    Device(Device),
    Peer(tailscale::Peer),
    Offline,
}

struct State {
    window: glib::WeakRef<gtk::Window>,
    scroll: gtk::ScrolledWindow,
    list: gtk::ListBox,
    targets: RefCell<Vec<Target>>,
    current: RefCell<Option<gio::File>>,
    handler: RefCell<Option<Handler>>,
    volumes: gio::VolumeMonitor,
    watchers: RefCell<Vec<glib::SignalHandlerId>>,
    bookmark_watch: Option<gio::FileMonitor>,
    stars: Rc<stars::Tracker>,
    tailnet: Rc<tailscale::Network>,
    peer_start: Cell<usize>,
    show_offline: Cell<bool>,
}

impl Drop for State {
    fn drop(&mut self) {
        for watcher in self.watchers.get_mut().drain(..) {
            self.volumes.disconnect(watcher);
        }
    }
}

#[derive(Clone)]
pub struct Places(Rc<State>);

fn alert(parent: &gtk::Window, detail: impl AsRef<str>) {
    gtk::AlertDialog::builder()
        .message("Could not complete the request")
        .detail(detail.as_ref())
        .build()
        .show(Some(parent));
}

fn icon(name: &str) -> gio::Icon {
    gio::ThemedIcon::new(name).upcast()
}

impl Places {
    pub fn new(parent: &gtk::Window) -> Self {
        let list = gtk::ListBox::new();
        list.add_css_class("navigation-sidebar");
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.set_activate_on_single_click(true);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let config = bookmarks::path();
        let bookmark_watch = gio::File::for_path(&config)
            .monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            .ok();
        let places = Self(Rc::new(State {
            window: parent.downgrade(),
            scroll,
            list,
            bookmark_watch,
            stars: stars::Tracker::shared(),
            tailnet: tailscale::Network::shared(),
            peer_start: Cell::default(),
            show_offline: Cell::default(),
            targets: RefCell::default(),
            current: RefCell::default(),
            handler: RefCell::default(),
            volumes: gio::VolumeMonitor::get(),
            watchers: RefCell::default(),
        }));
        let state = &places.0;
        state.stars.register(state);
        state.tailnet.register(state);
        let weak = Rc::downgrade(state);
        state.list.connect_row_activated(move |_, row| {
            let Some(state) = weak.upgrade() else { return };
            let target = state.targets.borrow().get(row.index() as usize).cloned();
            let places = Self(state);
            match target {
                Some(Target::Location(dir)) => places.open_place(dir, false),
                Some(Target::Device(device)) => places.activate_device(&device, Open::Here),
                Some(Target::Peer(peer)) => places.open_peer(&peer, false),
                Some(Target::Offline) => places.toggle_offline(row),
                None => {}
            }
        });
        if let Some(monitor) = &state.bookmark_watch {
            let weak = Rc::downgrade(state);
            monitor.connect_changed(move |_, a, b, _| {
                if (a.path().as_ref() == Some(&config)
                    || b.and_then(|f| f.path()).as_ref() == Some(&config))
                    && let Some(state) = weak.upgrade()
                {
                    Self(state).rebuild();
                }
            });
        }
        for signal in [
            "drive-connected",
            "drive-disconnected",
            "drive-changed",
            "mount-added",
            "volume-added",
            "volume-removed",
            "mount-changed",
            "volume-changed",
        ] {
            let weak = Rc::downgrade(state);
            let id = state.volumes.connect_local(signal, false, move |_| {
                if let Some(state) = weak.upgrade() {
                    Self(state).rebuild();
                }
                None
            });
            state.watchers.borrow_mut().push(id);
        }
        let weak = Rc::downgrade(state);
        let id = state.volumes.connect_mount_removed(move |_, mount| {
            let Some(state) = weak.upgrade() else { return };
            let places = Self(state);
            let root = mount.root();
            let inside = places
                .0
                .current
                .borrow()
                .as_ref()
                .is_some_and(|current| current.equal(&root) || current.has_prefix(&root));
            places.rebuild();
            if inside {
                places.emit(Event::Open(crate::state::home()));
            }
        });
        state.watchers.borrow_mut().push(id);
        places.rebuild();
        places
    }

    pub fn widget(&self) -> gtk::Widget {
        self.0.scroll.clone().upcast()
    }
    pub fn connect(&self, callback: impl Fn(Event) + 'static) {
        self.0.handler.replace(Some(Box::new(callback)));
    }
    fn emit(&self, event: Event) {
        if let Some(handler) = self.0.handler.borrow().as_ref() {
            handler(event);
        }
    }

    pub fn set_location(&self, dir: &gio::File) {
        self.0.current.replace(Some(dir.clone()));
        let index = self
            .0
            .targets
            .borrow()
            .iter()
            .position(|t| matches!(t, Target::Location(f) if f.equal(dir)));
        if let Some(row) = index.and_then(|i| self.0.list.row_at_index(i as i32)) {
            self.0.list.select_row(Some(&row));
        } else {
            self.0.list.unselect_all();
        }
    }

    pub fn track_stars(&self, stars: &BTreeSet<String>) {
        self.0.stars.sync(stars);
    }

    pub fn bookmark(&self, dir: &gio::File) {
        self.change_bookmarks(|entries| {
            if !entries
                .iter()
                .any(|(uri, _)| gio::File::for_uri(uri).equal(dir))
            {
                entries.push((dir.uri().to_string(), String::new()));
            }
        });
    }

    fn change_bookmarks(&self, action: impl FnOnce(&mut Vec<bookmarks::Entry>)) {
        if let Err(e) = bookmarks::edit(action) {
            if let Some(window) = self.0.window.upgrade() {
                alert(&window, e.to_string());
            }
        } else {
            self.rebuild();
        }
    }

    fn reorder_target(&self, row: &gtk::ListBoxRow, dir: &gio::File) {
        let drag = gtk::DragSource::builder()
            .actions(gdk::DragAction::MOVE)
            .build();
        let data = glib::Bytes::from_owned(dir.uri().as_bytes().to_vec());
        drag.set_content(Some(&gdk::ContentProvider::for_value(&data.to_value())));
        row.add_controller(drag);
        let drop = gtk::DropTarget::new(glib::Bytes::static_type(), gdk::DragAction::MOVE);
        let weak = Rc::downgrade(&self.0);
        let to = dir.uri();
        drop.connect_drop(move |target, value, _, y| {
            let (Ok(bytes), Some(state)) = (value.get::<glib::Bytes>(), weak.upgrade()) else {
                return false;
            };
            let Ok(from) = std::str::from_utf8(&bytes) else {
                return false;
            };
            let below = target
                .widget()
                .is_some_and(|row| y > f64::from(row.height()) / 2.);
            Self(state).change_bookmarks(|entries| bookmarks::reorder(entries, from, &to, below));
            true
        });
        row.add_controller(drop);
    }

    fn group_start(&self, index: usize) {
        if let Some(row) = self.0.list.row_at_index(index as i32) {
            row.set_margin_top(10);
        }
    }

    fn row(&self, name: &str, image: gio::Icon, target: Target, bookmark: bool) -> gtk::Box {
        let body = place_row(name, gtk::Image::from_gicon(&image));
        let row = gtk::ListBoxRow::builder()
            .child(&body)
            .selectable(matches!(target, Target::Location(_)))
            .build();
        if !matches!(target, Target::Offline) {
            self.actions(&row, &target, bookmark);
        }
        self.0.list.append(&row);
        self.0.targets.borrow_mut().push(target);
        body
    }

    fn actions(&self, row: &gtk::ListBoxRow, target: &Target, bookmark: bool) {
        let weak = Rc::downgrade(&self.0);
        let anchor = row.downgrade();
        let item = target.clone();
        let activate = move |button: u32, x, y| {
            let (Some(state), Some(row)) = (weak.upgrade(), anchor.upgrade()) else {
                return;
            };
            let places = Self(state);
            match (&item, button) {
                (Target::Location(dir), 2) => places.emit(Event::Tab(dir.clone())),
                (Target::Location(dir), 3) => places.menu(&row, dir, x, y, bookmark),
                (Target::Peer(peer), 2) => places.open_peer(peer, true),
                (Target::Peer(peer), 3) => places.peer_menu(&row, peer, x, y),
                (Target::Device(device), 2) => places.activate_device(device, Open::Tab),
                (Target::Device(device), 3) => {
                    let (pop, body) = Self::popover(&row, x, y);
                    places.device_menu(&pop, &body, device);
                    pop.popup();
                }
                _ => {}
            }
        };
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let pointer = activate.clone();
        click.connect_pressed(move |gesture, _, x, y| {
            if matches!(gesture.current_button(), 2 | 3) {
                pointer(gesture.current_button(), x, y);
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        row.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, mods| {
            if key == gdk::Key::Menu
                || (key == gdk::Key::F10 && mods.contains(gdk::ModifierType::SHIFT_MASK))
            {
                activate(3, 32., 20.);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        row.add_controller(keys);
        let dir = match target {
            Target::Device(device) => {
                device.setup_row(row);
                return;
            }
            Target::Location(dir) => dir,
            Target::Peer(peer) => {
                peer.describe(row);
                return;
            }
            Target::Offline => return,
        };
        match dir.uri_scheme().as_deref() {
            Some("network") => {
                row.set_tooltip_text(Some("Browse network servers and shared folders"))
            }
            Some("starred") => row.set_tooltip_text(Some("Favorites")),
            _ => row.set_tooltip_text(Some(&dir.parse_name())),
        }
        if bookmark {
            self.reorder_target(row, dir);
        }
        if matches!(dir.uri_scheme().as_deref(), Some("recent" | "network")) {
            return;
        }
        let weak = Rc::downgrade(&self.0);
        let location = dir.clone();
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), crate::view::drop_actions());
        drop.connect_drop(move |target, value, _, _| {
            let (Ok(files), Some(state)) = (value.get::<gdk::FileList>(), weak.upgrade()) else {
                return false;
            };
            crate::view::dispatch_drop(
                target,
                files.files(),
                location.clone(),
                move |files, dest, action| Self(state).emit(Event::Drop(files, dest, action)),
            )
        });
        row.add_controller(drop);
    }

    fn popover(row: &gtk::ListBoxRow, x: f64, y: f64) -> (gtk::Popover, gtk::Box) {
        let body = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let pop = gtk::Popover::builder()
            .child(&body)
            .has_arrow(false)
            .build();
        pop.add_css_class("menu");
        pop.set_parent(row);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|menu| menu.unparent());
        (pop, body)
    }

    fn menu_button(
        &self,
        pop: &gtk::Popover,
        body: &gtk::Box,
        name: &str,
        action: impl Fn(&Self) + 'static,
    ) {
        let button = gtk::Button::builder()
            .child(&gtk::Label::builder().label(name).xalign(0.0).build())
            .css_classes(["flat"])
            .build();
        let weak = Rc::downgrade(&self.0);
        let menu = pop.downgrade();
        button.connect_clicked(move |_| {
            if let Some(menu) = menu.upgrade() {
                menu.popdown()
            }
            if let Some(state) = weak.upgrade() {
                action(&Self(state))
            }
        });
        body.append(&button);
    }

    fn menu(&self, row: &gtk::ListBoxRow, dir: &gio::File, x: f64, y: f64, bookmark: bool) {
        let (pop, body) = Self::popover(row, x, y);
        self.location_actions(&pop, &body, dir, bookmark);
        pop.popup();
    }

    fn location_actions(
        &self,
        pop: &gtk::Popover,
        body: &gtk::Box,
        dir: &gio::File,
        bookmark: bool,
    ) {
        let add = |name: &str, action: fn(&Self, gio::File)| {
            let file = dir.clone();
            self.menu_button(pop, body, name, move |s| action(s, file.clone()));
        };
        if dir.has_uri_scheme("network") {
            add("Connect to Server…", |s, _| s.connect_server());
        }
        add("Open in New Tab", |s, f| s.emit(Event::Tab(f)));
        add("Open in New Window", |s, f| s.emit(Event::Window(f)));
        if dir.has_uri_scheme("starred") {
            add("Import GNOME Favorites…", |s, _| stars::import(s));
            if self.following_stars() {
                add("Stop Following GNOME Favorites…", |s, _| {
                    s.toggle_follow()
                });
            } else {
                add("Follow GNOME Favorites…", |s, _| s.toggle_follow());
            }
        }
        if dir.has_uri_scheme("trash") {
            add("Empty Trash…", |s, _| s.emit(Event::EmptyTrash));
        }
        if let Some(mount) = self.find_mount(dir) {
            self.device_menu(pop, body, &Device::mounted(mount));
        }
        if bookmark {
            add("Rename Bookmark…", |s, f| s.rename_bookmark(f));
            add("Move Up", |s, f| s.edit(&f, -1));
            add("Move Down", |s, f| s.edit(&f, 1));
            add("Remove Bookmark", |s, f| s.edit(&f, 0));
        } else if dir.is_native() || devices::remote(dir) {
            add("Add Bookmark", |s, f| s.bookmark(&f));
        }
    }

    pub fn relocate(&self, old: &gio::File, new: &gio::File) {
        self.relocate_stars(old, new);
        if let Err(e) = bookmarks::relocate(old, new) {
            if let Some(win) = self.0.window.upgrade() {
                alert(&win, e.to_string())
            }
        } else {
            self.rebuild();
        }
    }
    fn rename_bookmark(&self, dir: gio::File) {
        use adw::prelude::{AdwDialogExt, AlertDialogExt};
        let Some(parent) = self.0.window.upgrade() else {
            return;
        };
        let Some((_, label)) = bookmarks::list()
            .into_iter()
            .find(|(uri, _)| gio::File::for_uri(uri).equal(&dir))
        else {
            return;
        };
        let dialog = adw::AlertDialog::builder()
            .heading("Rename Bookmark")
            .build();
        let entry = gtk::Entry::builder()
            .text(if label.is_empty() {
                crate::state::name(&dir)
            } else {
                label
            })
            .activates_default(true)
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("ok", "Rename");
        dialog.set_default_response(Some("ok"));
        dialog.set_focus(Some(&entry));
        dialog.set_extra_child(Some(&entry));
        let places = self.clone();
        dialog.connect_response(Some("ok"), move |_, _| {
            places.change_bookmarks(|data| {
                if let Some((_, label)) = data
                    .iter_mut()
                    .find(|(uri, _)| gio::File::for_uri(uri).equal(&dir))
                {
                    *label = entry.text().trim().replace(['\n', '\r'], " ");
                }
            });
        });
        dialog.present(Some(&parent));
    }
    fn edit(&self, dir: &gio::File, delta: isize) {
        self.change_bookmarks(|data| {
            if let Some(i) = data
                .iter()
                .position(|(uri, _)| gio::File::for_uri(uri).equal(dir))
            {
                if delta == 0 {
                    data.remove(i);
                } else if let Some(j) = i.checked_add_signed(delta).filter(|&j| j < data.len()) {
                    data.swap(i, j);
                }
            }
        });
    }

    fn network_row(&self) {
        let file = gio::File::for_uri("network:///");
        let body = self.row(
            "Browse Network",
            icon("network-workgroup-symbolic"),
            Target::Location(file.clone()),
            false,
        );
        body.set_margin_end(0);
        body.set_tooltip_text(Some("Browse servers and shared folders"));
        let actions = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let pop = gtk::Popover::builder()
            .child(&actions)
            .has_arrow(false)
            .css_classes(["menu"])
            .build();
        self.location_actions(&pop, &actions, &file, false);
        let menu = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .popover(&pop)
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .tooltip_text("Network Options")
            .build();
        menu.update_property(&[gtk::accessible::Property::Label("Network Options")]);
        body.append(&menu);
    }

    fn rebuild(&self) {
        self.0.targets.borrow_mut().clear();
        self.0.list.remove_all();
        let add = |label: &str, symbol: &str, file: gio::File| {
            self.row(label, icon(symbol), Target::Location(file), false)
        };
        add(
            "Home",
            "user-home-symbolic",
            gio::File::for_path(glib::home_dir()),
        );
        add(
            "Recent",
            "document-open-recent-symbolic",
            gio::File::for_uri("recent:///"),
        );
        add(
            "Favorites",
            "starred-symbolic",
            gio::File::for_uri("starred:///"),
        );
        add(
            "Trash",
            "user-trash-symbolic",
            gio::File::for_uri("trash:///"),
        );
        let entries = bookmarks::list();
        let folders_start = self.0.targets.borrow().len();
        for (path, name, symbol) in folders() {
            if path != glib::home_dir()
                && path.is_dir()
                && !entries
                    .iter()
                    .any(|(uri, _)| gio::File::for_uri(uri).equal(&gio::File::for_path(&path)))
            {
                add(name, symbol, gio::File::for_path(path));
            }
        }
        let bookmarks_start = self.0.targets.borrow().len();
        for (uri, title) in entries {
            let dir = gio::File::for_uri(&uri);
            let name = if title.is_empty() {
                dir.basename()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| dir.parse_name().to_string())
            } else {
                title
            };
            let symbol = bookmark_symbol(&dir);
            self.row(&name, icon(symbol), Target::Location(dir), true);
        }
        let locations_start = self.0.targets.borrow().len();
        let root = gio::File::for_path("/");
        let body = add("Computer", "drive-harddisk-symbolic", root.clone());
        storage(&body, &root);
        for start in [folders_start, bookmarks_start, locations_start] {
            self.group_start(start);
        }
        for mount in self
            .0
            .volumes
            .mounts()
            .into_iter()
            .filter(|m| !m.is_shadowed())
        {
            let file = mount.default_location();
            let body = self.row(
                &mount.name(),
                mount.symbolic_icon(),
                Target::Location(file.clone()),
                false,
            );
            storage(&body, &file);
            self.device_button(&body, &Device::mounted(mount));
        }
        self.add_unmounted_devices();
        self.network_row();
        self.0.peer_start.set(self.0.targets.borrow().len());
        self.refresh_peers();
        let current = self.0.current.borrow().clone();
        if let Some(dir) = current {
            self.set_location(&dir);
        }
    }
}

fn storage(body: &gtk::Box, dir: &gio::File) {
    let Some(label) = body.last_child() else {
        return;
    };
    body.remove(&label);
    let group = gtk::Box::new(gtk::Orientation::Vertical, 3);
    group.set_hexpand(true);
    group.set_margin_top(5);
    group.set_margin_bottom(5);
    group.append(&label);
    body.append(&group);
    let dir = dir.clone();
    glib::spawn_future_local(async move {
        if let Ok(info) = dir
            .query_filesystem_info_future("filesystem::size,filesystem::free", glib::Priority::LOW)
            .await
        {
            let size = info.attribute_uint64("filesystem::size");
            let free = info.attribute_uint64("filesystem::free");
            if size > 0 && info.has_attribute("filesystem::free") {
                let bar = gtk::ProgressBar::new();
                bar.set_fraction(1.0 - free.min(size) as f64 / size as f64);
                group.append(&bar);
                group.append(
                    &gtk::Label::builder()
                        .label(format!(
                            "{} free of {}",
                            glib::format_size(free),
                            glib::format_size(size)
                        ))
                        .xalign(0.0)
                        .css_classes(["caption", "dim-label"])
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .build(),
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_use_the_same_symbols_in_files_and_the_chooser() {
        let home = crate::state::home();
        assert_eq!(bookmark_symbol(&home), "user-home-symbolic");
        assert_eq!(
            bookmark_symbol(&gio::File::for_uri("sftp://host/Projects")),
            "folder-remote-symbolic"
        );
        assert_eq!(
            bookmark_symbol(&home.child("Work/Projects")),
            "folder-projects-symbolic"
        );
        assert_eq!(
            bookmark_symbol(&home.child("Work/Notes")),
            "folder-symbolic"
        );
    }

    #[test]
    fn only_specialize_the_generic_projects_folder_at_home() {
        let home = crate::state::home();
        let projects = home.child("Projects");
        let generic = gio::ThemedIcon::from_names(&["inode-directory", "folder"]);
        let info = gio::FileInfo::new();
        info.set_file_type(gio::FileType::Directory);
        info.set_icon(&generic);
        let expected = gio::ThemedIcon::from_names(&["folder-projects", "folder"]);
        assert!(file_icon(&projects, &info).unwrap().equal(Some(&expected)));
        let nested = home.child("Work/Projects");
        assert!(file_icon(&nested, &info).unwrap().equal(Some(&generic)));
        info.set_file_type(gio::FileType::Regular);
        assert!(file_icon(&projects, &info).unwrap().equal(Some(&generic)));
        info.set_file_type(gio::FileType::Directory);
        let custom = gio::FileIcon::new(&home.child("art.svg"));
        info.set_icon(&custom);
        assert!(file_icon(&projects, &info).unwrap().equal(Some(&custom)));
    }
}
