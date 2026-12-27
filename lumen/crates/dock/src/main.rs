//! A5OS Dock. Mutter places the window. All GTK and D-Bus work shares the
//! default main context, with event-driven updates from the Shell bridge.
#[path = "../../app_icon.rs"]
mod app_icon;
mod model;
#[path = "../../renderer.rs"]
mod renderer;
use gio_unix::DesktopAppInfo;
use gtk::{gdk, gio, glib, prelude::*};
use model::{DIVIDER, FRAME, GAP, PAD, PINS};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

const APP: &str = "org.a5os.Dock";
type Snapshot = (Vec<String>, String, i32);

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).build();
    app.connect_startup(|app| {
        crate::renderer::configure();
        let dock = Dock::new(app);
        app.connect_activate(move |_| dock.window.set_visible(true));
    });
    app.run()
}

struct Dock {
    window: gtk::ApplicationWindow,
    rail: gtk::Box,
    scroll: gtk::ScrolledWindow,
    css: gtk::CssProvider,
    opacity: Cell<Option<f64>>,
    shell: gio::Settings,
    settings: gio::Settings,
    proxy: OnceCell<gio::DBusProxy>,
    snapshot: RefCell<Snapshot>,
    querying: Cell<bool>,
    pending: Cell<bool>,
    held: Cell<bool>,
    render_pending: Cell<bool>,
    tiles: RefCell<Vec<Tile>>,
    pinned: Cell<usize>,
    feedback: RefCell<Option<String>>,
    drop_mark: RefCell<Option<(gtk::Button, &'static str)>>,
    monitor: gio::AppInfoMonitor,
}

struct Tile {
    id: String,
    button: gtk::Button,
    image: gtk::Image,
    marker: gtk::Box,
}

impl Dock {
    fn new(app: &gtk::Application) -> Rc<Self> {
        let rail = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        rail.add_css_class("rail");
        // Scroll only after hitting the minimum usable icon size.
        let scroll = gtk::ScrolledWindow::builder().child(&rail).build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("A5OS Dock")
            .decorated(false)
            .resizable(false)
            .focusable(false)
            .child(&scroll)
            .build();
        window.add_css_class("dock");
        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let dock = Rc::new(Self {
            window,
            rail,
            scroll,
            css,
            opacity: Cell::new(None),
            shell: gio::Settings::new("org.gnome.shell"),
            settings: gio::Settings::new("org.gnome.shell.extensions.dash-to-dock"),
            proxy: OnceCell::new(),
            snapshot: RefCell::new((vec![], String::new(), 720)),
            querying: Cell::new(false),
            pending: Cell::new(false),
            held: Cell::new(false),
            render_pending: Cell::new(false),
            tiles: RefCell::new(vec![]),
            pinned: Cell::new(0),
            feedback: RefCell::new(None),
            drop_mark: RefCell::new(None),
            monitor: gio::AppInfoMonitor::get(),
        });
        dock.shell.connect_changed(
            Some(PINS),
            glib::clone!(
                #[weak]
                dock,
                move |_, _| dock.render()
            ),
        );
        dock.settings.connect_changed(
            None,
            glib::clone!(
                #[weak]
                dock,
                move |_, key| {
                    if matches!(
                        key,
                        "dock-position" | "background-opacity" | "dash-max-icon-size"
                    ) {
                        dock.render();
                    }
                }
            ),
        );
        dock.monitor.connect_changed(glib::clone!(
            #[weak]
            dock,
            move |_| dock.render()
        ));
        gtk::IconTheme::for_display(&gtk::prelude::WidgetExt::display(&dock.window))
            .connect_changed(glib::clone!(
                #[weak]
                dock,
                move |_| dock.render()
            ));
        dock.install_drop();
        dock.render();
        gio::DBusProxy::for_bus(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_AUTO_START | gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
            None,
            "org.gnome.Shell",
            "/org/a5os/Dock",
            APP,
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak]
                dock,
                move |result| {
                    let Ok(proxy) = result else { return };
                    proxy.connect_local(
                        "g-signal",
                        false,
                        glib::clone!(
                            #[weak]
                            dock,
                            #[upgrade_or]
                            None,
                            move |args| {
                                if args[2].get::<&str>() == Ok("Changed") {
                                    dock.refresh();
                                }
                                None
                            }
                        ),
                    );
                    let _ = dock.proxy.set(proxy);
                    dock.refresh();
                }
            ),
        );
        dock
    }

    fn refresh(self: &Rc<Self>) {
        let Some(proxy) = self.proxy.get() else {
            return;
        };
        if self.querying.replace(true) {
            self.pending.set(true);
            return;
        }
        proxy.call(
            "Snapshot",
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            2000,
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak(rename_to=dock)]
                self,
                move |reply| {
                    dock.querying.set(false);
                    if let Some(state) = reply.ok().and_then(|v| v.get::<Snapshot>()) {
                        dock.apply_snapshot(state);
                    }
                    if dock.pending.replace(false) {
                        dock.refresh();
                    }
                }
            ),
        );
    }

    fn apply_snapshot(self: &Rc<Self>, mut state: Snapshot) {
        model::stabilize(&mut state.0, &self.snapshot.borrow().0);
        let old = self.snapshot.replace(state);
        let current = self.snapshot.borrow();
        if *current == old {
            return;
        }
        if self.held.get() {
            self.render_pending.set(true);
            return;
        }
        // Switching between running apps should only touch the indicators.
        if current.0 == old.0 && current.2 == old.2 {
            let position = self.settings.string("dock-position");
            for tile in &*self.tiles.borrow() {
                if tile.id == current.1 || tile.id == old.1 {
                    tile.set_focus(&position, tile.id == current.1);
                }
            }
        } else {
            self.render();
        }
    }

    fn send(&self, method: &str, args: glib::Variant) {
        if let Some(proxy) = self.proxy.get() {
            proxy.call(
                method,
                Some(&args),
                gio::DBusCallFlags::NO_AUTO_START,
                1500,
                gio::Cancellable::NONE,
                |result| {
                    if let Err(e) = result {
                        eprintln!("Dock action: {e}");
                    }
                },
            );
        }
    }

    fn pins(&self) -> Vec<String> {
        self.shell
            .strv(PINS)
            .iter()
            .map(|s| model::display_id(s).to_string())
            .collect()
    }

    fn save(&self, mut pins: Vec<String>, id: &str) -> bool {
        if pins == self.pins() {
            return true;
        }
        if !self.shell.is_writable(PINS) {
            return false;
        }
        // GSettings can dispatch changed synchronously, or the next render
        // may wait for the drag or popover grab to finish.
        model::preserve_aliases(&mut pins, self.shell.strv(PINS).iter().map(|s| s.as_str()));
        self.feedback.replace(Some(id.to_owned()));
        if self.shell.set_strv(PINS, pins).is_err() {
            self.feedback.take();
            return false;
        }
        true
    }

    fn app(id: &str) -> Option<DesktopAppInfo> {
        if !model::candidate(id) {
            return None;
        }
        DesktopAppInfo::new(id).filter(|app| app.should_show() && app.id().as_deref() == Some(id))
    }

    fn render(self: &Rc<Self>) {
        if self.held.get() {
            self.render_pending.set(true);
            return;
        }
        self.render_pending.set(false);
        let (running, focused, length) = &*self.snapshot.borrow();
        let position = self.settings.string("dock-position");
        let vertical = matches!(position.as_str(), "LEFT" | "RIGHT");
        let direction = if vertical {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        let opacity = self.settings.double("background-opacity").clamp(0., 1.);
        if self.opacity.replace(Some(opacity)) != Some(opacity) {
            self.css.load_from_string(
                &include_str!("style.css").replace("@opacity", &opacity.to_string()),
            );
        }
        self.rail.set_orientation(direction);
        let mut apps = Vec::new();
        let pins = self.pins();
        for id in pins.iter().chain(running) {
            if !apps.iter().any(|(key, _)| key == id)
                && let Some(app) = Self::app(id)
            {
                apps.push((id.clone(), app));
            }
        }
        let pinned = apps.iter().take_while(|(id, _)| pins.contains(id)).count();
        let split = pinned > 0 && pinned < apps.len();
        let divider = if split { DIVIDER } else { 0 };
        let length = (*length).max(64);
        let size = model::icon_size(
            apps.len(),
            length - divider,
            self.settings.int("dash-max-icon-size"),
        );
        let side = size + PAD * 2;
        let span = ((side + GAP) * apps.len().max(1) as i32 - GAP + FRAME + divider).min(length);
        let breadth = side + FRAME;
        use gtk::PolicyType::{Automatic, Never};
        if vertical {
            self.scroll.set_policy(Never, Automatic);
        } else {
            self.scroll.set_policy(Automatic, Never);
        }
        self.scroll
            .set_min_content_width(if vertical { breadth } else { span });
        self.scroll
            .set_min_content_height(if vertical { span } else { breadth });
        self.window.set_default_size(1, 1);
        let mut tiles = self.tiles.borrow_mut();
        let previous = self.pinned.replace(pinned);
        if previous != pinned
            || self.rail.first_child().is_none()
            || !tiles
                .iter()
                .map(|t| &t.id)
                .eq(apps.iter().map(|(id, _)| id))
        {
            while let Some(child) = self.rail.first_child() {
                self.rail.remove(&child);
            }
            tiles.clear();
            for (index, (id, _)) in apps.iter().enumerate() {
                if split && index == pinned {
                    let line = gtk::Box::new(direction, 0);
                    line.add_css_class("divider");
                    self.rail.append(&line);
                }
                let tile = self.tile(id);
                self.rail.append(&tile.button);
                tiles.push(tile);
            }
            if tiles.is_empty() {
                let cue = gtk::Image::from_icon_name("list-add-symbolic");
                cue.add_css_class("empty");
                cue.set_tooltip_text(Some("Drag an app here to pin it"));
                self.rail.append(&cue);
            }
        }
        if tiles.is_empty()
            && let Some(cue) = self.rail.first_child().and_downcast::<gtk::Image>()
        {
            cue.set_size_request(side, side);
            cue.set_pixel_size(size.min(24));
        }
        let feedback = self.feedback.take();
        for (index, (tile, (id, app))) in tiles.iter().zip(apps).enumerate() {
            tile.update(
                &app,
                size,
                &position,
                running.contains(&id),
                focused == &id,
                index < pinned,
            );
            if feedback.as_ref() == Some(&id) {
                tile.button.add_css_class("placed");
            }
        }
    }

    fn tile(self: &Rc<Self>, id: &str) -> Tile {
        let image = gtk::Image::new();
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&image));
        let marker = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        marker.add_css_class("indicator");
        marker.set_can_target(false);
        overlay.add_overlay(&marker);
        let button = gtk::Button::builder()
            .child(&overlay)
            .focus_on_click(false)
            .build();
        button.add_css_class("tile");
        let dock = self;
        let id = id.to_owned();
        button.connect_clicked(glib::clone!(
            #[weak]
            dock,
            #[strong]
            id,
            move |_| {
                if dock.snapshot.borrow().0.contains(&id) {
                    dock.send("Action", (&id, "toggle").to_variant());
                } else {
                    dock.launch(&id, false);
                }
            }
        ));
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_SECONDARY);
        click.connect_pressed(glib::clone!(
            #[weak]
            dock,
            #[weak]
            button,
            #[strong]
            id,
            move |gesture, _, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                dock.menu(&button, &id);
            }
        ));
        button.add_controller(click);
        let middle = gtk::GestureClick::new();
        middle.set_button(gdk::BUTTON_MIDDLE);
        middle.connect_released(glib::clone!(
            #[weak]
            dock,
            #[strong]
            id,
            #[weak]
            button,
            move |_, _, x, y| {
                if button.contains(x, y) {
                    dock.launch(&id, true);
                }
            }
        ));
        button.add_controller(middle);
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::COPY);
        source.set_content(Some(&gdk::ContentProvider::for_value(&id.to_value())));
        source.connect_drag_begin(glib::clone!(
            #[weak]
            dock,
            #[weak]
            image,
            #[weak]
            button,
            move |source, _| {
                let half = image.pixel_size() / 2;
                if let Some(icon) = image.gicon() {
                    let theme = gtk::IconTheme::for_display(&image.display());
                    let paintable = theme.lookup_by_gicon(
                        &icon,
                        image.pixel_size(),
                        image.scale_factor(),
                        image.direction(),
                        gtk::IconLookupFlags::empty(),
                    );
                    source.set_icon(Some(&paintable), half, half);
                }
                button.add_css_class("dragging");
                dock.hold(true);
            }
        ));
        source.connect_drag_end(glib::clone!(
            #[weak]
            dock,
            #[weak]
            button,
            move |_, _, _| {
                button.remove_css_class("dragging");
                dock.hold(false);
            }
        ));
        button.add_controller(source);
        Tile {
            id,
            button,
            image,
            marker,
        }
    }

    fn launch(&self, id: &str, new_window: bool) {
        let Some(app) = Self::app(id) else {
            return;
        };
        let ctx = WidgetExt::display(&self.window).app_launch_context();
        if new_window
            && let Some(action) = app.list_actions().into_iter().find(|a| {
                a.eq_ignore_ascii_case("new-window") || a.eq_ignore_ascii_case("newwindow")
            })
        {
            app.launch_action(&action, Some(&ctx));
        } else {
            app.launch_uris_async(&[], Some(&ctx), gio::Cancellable::NONE, |result| {
                if let Err(e) = result {
                    eprintln!("Dock launch failed: {e}");
                }
            });
        }
    }

    fn hold(self: &Rc<Self>, enabled: bool) {
        self.held.set(enabled);
        self.send("Hold", (enabled,).to_variant());
        // Closing an unchanged menu or cancelling a drag needs no icon reload.
        if !enabled && self.render_pending.get() {
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to=dock)]
                self,
                move || {
                    if dock.render_pending.get() {
                        dock.render();
                    }
                }
            ));
        }
    }

    fn menu(self: &Rc<Self>, button: &gtk::Button, id: &str) {
        let Some(app) = Self::app(id) else {
            return;
        };
        let popover = gtk::Popover::new();
        popover.add_css_class("dock-menu");
        popover.set_parent(button);
        popover.set_position(match self.settings.string("dock-position").as_str() {
            "TOP" => gtk::PositionType::Bottom,
            "BOTTOM" => gtk::PositionType::Top,
            "RIGHT" => gtk::PositionType::Left,
            _ => gtk::PositionType::Right,
        });
        let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = gtk::Label::new(Some(&app.display_name()));
        title.add_css_class("title");
        title.set_xalign(0.);
        title.set_max_width_chars(28);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        content.append(&title);
        let dock = self;
        let id = id.to_string();
        let pinned = self.pins().contains(&id);
        let pin_label = if pinned {
            "Unpin from Dock"
        } else {
            "Pin to Dock"
        };
        let pin_icon = if pinned {
            "list-remove-symbolic"
        } else {
            "view-pin-symbolic"
        };
        for (label, icon) in [
            ("New Window", "window-new-symbolic"),
            (pin_label, pin_icon),
            ("Quit", "window-close-symbolic"),
        ] {
            if label == "Quit" && !self.snapshot.borrow().0.contains(&id) {
                continue;
            }
            if label == "Quit" {
                content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.append(&gtk::Image::from_icon_name(icon));
            row.append(&gtk::Label::new(Some(label)));
            let item = gtk::Button::builder().child(&row).build();
            item.update_property(&[gtk::accessible::Property::Label(label)]);
            item.add_css_class("flat");
            item.set_sensitive(label != pin_label || self.shell.is_writable(PINS));
            item.connect_clicked(glib::clone!(
                #[weak]
                dock,
                #[weak]
                popover,
                #[strong]
                id,
                move |_| {
                    popover.popdown();
                    match label {
                        "New Window" => dock.launch(&id, true),
                        "Quit" => dock.send("Action", (&id, "quit").to_variant()),
                        _ => {
                            let mut pins = dock.pins();
                            if pinned {
                                pins.retain(|p| p != &id);
                            } else if !pins.contains(&id) {
                                pins.push(id.clone());
                            }
                            dock.save(pins, &id);
                        }
                    }
                }
            ));
            content.append(&item);
        }
        popover.set_child(Some(&content));
        popover.connect_closed(glib::clone!(
            #[weak]
            dock,
            move |menu| {
                menu.unparent();
                dock.hold(false);
            }
        ));
        self.hold(true);
        popover.popup();
    }

    fn insertion(&self, x: f64, y: f64) -> usize {
        let vertical = self.rail.orientation() == gtk::Orientation::Vertical;
        let tiles = self.tiles.borrow();
        // A drop anywhere over running-only apps appends to favorites.
        // Never offer a position which cannot be saved in favorite-apps.
        let pins = &tiles[..self.pinned.get()];
        let before = |tile: &Tile| {
            let Some(rect) = tile.button.compute_bounds(&self.rail) else {
                return false;
            };
            if vertical {
                y < (rect.y() + rect.height() / 2.) as f64
            } else {
                x < (rect.x() + rect.width() / 2.) as f64
            }
        };
        // GtkBox allocates increasing midpoints except in horizontal RTL.
        if !vertical && self.rail.direction() == gtk::TextDirection::Rtl {
            pins.iter().position(before).unwrap_or(pins.len())
        } else {
            pins.partition_point(|tile| !before(tile))
        }
    }

    fn highlight(&self, slot: Option<usize>) {
        let tiles = self.tiles.borrow();
        let next = slot.and_then(|i| {
            let vertical = self.rail.orientation() == gtk::Orientation::Vertical;
            let before = i < self.pinned.get() || i == 0;
            let class = match (before, vertical) {
                (true, true) => "before-y",
                (true, false) => "before-x",
                (false, true) => "after-y",
                (false, false) => "after-x",
            };
            let tile = tiles.get(if before { i } else { i - 1 })?;
            Some((tile.button.clone(), class))
        });
        // Pointer motion within one slot needs no style invalidation.
        if *self.drop_mark.borrow() == next {
            return;
        }
        if let Some((button, class)) = self.drop_mark.take() {
            button.remove_css_class(class);
        }
        if let Some((button, class)) = &next {
            button.add_css_class(class);
        }
        self.drop_mark.replace(next);
    }

    fn install_drop(self: &Rc<Self>) {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        let dock = self;
        target.connect_motion(glib::clone!(
            #[weak]
            dock,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, x, y| {
                if !dock.shell.is_writable(PINS) {
                    return gdk::DragAction::empty();
                }
                dock.highlight(Some(dock.insertion(x, y)));
                gdk::DragAction::COPY
            }
        ));
        target.connect_leave(glib::clone!(
            #[weak]
            dock,
            move |_| dock.highlight(None)
        ));
        target.connect_drop(glib::clone!(
            #[weak]
            dock,
            #[upgrade_or]
            false,
            move |_, value, x, y| {
                dock.highlight(None);
                let Ok(id) = value.get::<String>() else {
                    return false;
                };
                if Self::app(&id).is_none() {
                    return false;
                }
                let mut pins = dock.pins();
                let slot = dock.insertion(x, y);
                {
                    let tiles = dock.tiles.borrow();
                    let before = tiles[..dock.pinned.get()].get(slot).map(|t| t.id.as_str());
                    model::pin(&mut pins, &id, before);
                }
                dock.save(pins, &id)
            }
        ));
        self.rail.add_controller(target);
    }
}

impl Tile {
    fn update(
        &self,
        app: &DesktopAppInfo,
        size: i32,
        position: &str,
        running: bool,
        focused: bool,
        pinned: bool,
    ) {
        let title = app.display_name();
        let status = match (pinned, running) {
            (true, true) => "Pinned, running",
            (true, false) => "Pinned",
            _ => "Running",
        };
        self.button
            .set_tooltip_text(Some(&format!("{title} · {status}")));
        self.button.update_property(&[
            gtk::accessible::Property::Label(&title),
            gtk::accessible::Property::Description(status),
        ]);
        self.button.set_size_request(size + 2 * PAD, size + 2 * PAD);
        self.image.set_pixel_size(size);
        if let Some(icon) =
            app_icon::resolve(app, &gtk::IconTheme::for_display(&self.image.display()))
        {
            self.image.set_from_gicon(&icon);
        } else {
            self.image.set_icon_name(Some("application-x-executable"));
        }
        self.marker.set_visible(running);
        self.set_focus(position, focused);
    }

    fn set_focus(&self, position: &str, focused: bool) {
        if focused {
            self.button.add_css_class("focused");
        } else {
            self.button.remove_css_class("focused");
        }
        use gtk::Align::{Center, End, Start};
        let length = if focused { 11 } else { 3 };
        let (x, y, w, h) = match position {
            "RIGHT" => (End, Center, 3, length),
            "TOP" => (Center, Start, length, 3),
            "BOTTOM" => (Center, End, length, 3),
            _ => (Start, Center, 3, length),
        };
        self.marker.set_halign(x);
        self.marker.set_valign(y);
        self.marker.set_size_request(w, h);
    }
}
