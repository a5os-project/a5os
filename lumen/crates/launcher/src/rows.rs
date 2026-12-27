//! A row owns the target it displays, even while GIO refreshes the catalog.
#[path = "../../app_icon.rs"]
mod app_icon;
use crate::{Catalog, actions::Action};
use gio_unix::DesktopAppInfo;
use gtk::{gdk, gio, glib, pango, prelude::*};
use lumen_search::{Match, Window, WindowIndex};
use std::{cell::Cell, rc::Rc};

pub enum Row {
    Action(Action),
    App(usize, DesktopAppInfo),
    Window(Window, Option<(usize, DesktopAppInfo)>),
}

impl Row {
    pub fn new(hit: Match, catalog: &Catalog, windows: &WindowIndex) -> Self {
        match hit {
            Match::App(i) => Self::App(i, catalog.apps[i].clone()),
            Match::Window { index, app } => Self::Window(
                windows.entries()[index].clone(),
                app.map(|i| (i, catalog.apps[i].clone())),
            ),
        }
    }

    pub fn application(&self) -> Option<(usize, &DesktopAppInfo)> {
        match self {
            Self::App(i, app) | Self::Window(_, Some((i, app))) => Some((*i, app)),
            Self::Action(_) | Self::Window(_, None) => None,
        }
    }

    pub fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Action(a), Self::Action(b)) => a == b,
            (Self::App(_, a), Self::App(_, b)) => a.id() == b.id(),
            (Self::Window(a, _), Self::Window(b, _)) => a.id == b.id,
            _ => false,
        }
    }
}

// Many clients append their name to the title. Keep it visible even when
// the document name is ellipsized, without showing the same name twice.
fn window_labels<'a>(title: &'a str, app: &'a str) -> (&'a str, &'a str) {
    match (title, app) {
        ("", "") => ("Untitled window", ""),
        ("", _) => (app, ""),
        (_, "") => (title, ""),
        _ if title == app => (title, ""),
        _ => {
            let document = title.strip_suffix(app).and_then(|prefix| {
                [" — ", " – ", " - "]
                    .into_iter()
                    .find_map(|sep| prefix.strip_suffix(sep))
            });
            (document.filter(|s| !s.is_empty()).unwrap_or(title), app)
        }
    }
}

pub fn factory(dragging: Rc<Cell<bool>>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row.add_css_class("result");
        let image = gtk::Image::new();
        image.set_pixel_size(32);
        row.append(&image);
        let labels = gtk::Box::new(gtk::Orientation::Vertical, 0);
        labels.set_valign(gtk::Align::Center);
        let label = || {
            gtk::Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .single_line_mode(true)
                .ellipsize(pango::EllipsizeMode::End)
                .build()
        };
        let name = label();
        name.add_css_class("name");
        labels.append(&name);
        let app_name = label();
        app_name.add_css_class("hint");
        labels.append(&app_name);
        row.append(&labels);
        let badge = gtk::Label::builder()
            .max_width_chars(24)
            .ellipsize(pango::EllipsizeMode::End)
            .valign(gtk::Align::Center)
            .build();
        badge.add_css_class("hint");
        row.append(&badge);
        // GTK single-click mode also selects on hover. A stationary pointer
        // over new results must never change Enter's target or arm a command.
        let click = gtk::GestureClick::new();
        let pressed = Rc::new(glib::WeakRef::new());
        click.connect_pressed(glib::clone!(
            #[weak]
            item,
            #[strong]
            pressed,
            move |_, _, _, _| pressed.set(item.item().as_ref())
        ));
        click.connect_stopped(glib::clone!(
            #[strong]
            pressed,
            move |_| pressed.set(None)
        ));
        click.connect_released(glib::clone!(
            #[weak]
            item,
            #[strong]
            dragging,
            move |_, count, x, y| {
                if count == 1
                    && !dragging.get()
                    && let Some(target) = pressed.upgrade()
                    && Some(target) == item.item()
                    && let Some(row) = item.child()
                    && row.contains(x, y)
                {
                    let _ = row
                        .activate_action("list.activate-item", Some(&item.position().to_variant()));
                }
            }
        ));
        row.add_controller(click);
        install_drag(&row, item, dragging.clone());
        item.set_child(Some(&row));
    });
    factory.connect_bind(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let data = item.item().and_downcast::<glib::BoxedAnyObject>().unwrap();
        let target = data.borrow::<Row>();
        let row = item.child().unwrap();
        let image = row.first_child().and_downcast::<gtk::Image>().unwrap();
        let labels = image.next_sibling().unwrap();
        let name = labels.first_child().and_downcast::<gtk::Label>().unwrap();
        let app_name = labels.last_child().and_downcast::<gtk::Label>().unwrap();
        app_name.set_visible(false);
        let badge = row.last_child().and_downcast::<gtk::Label>().unwrap();
        badge.set_visible(!matches!(*target, Row::App(..)));
        let icon = target.application().and_then(|(_, app)| {
            app_icon::resolve(app, &gtk::IconTheme::for_display(&image.display()))
        });
        if let Some(icon) = icon {
            image.set_from_gicon(&icon);
        } else {
            image.set_icon_name(Some("application-x-executable"));
        }

        match &*target {
            Row::Action(action) => {
                let (icon, title, hint) = action.presentation();
                image.set_icon_name(Some(icon));
                name.set_text(title);
                row.set_tooltip_text(None);
                badge.set_text(hint);
            }
            Row::App(_, app) => {
                let title = app.display_name();
                name.set_text(&title);
                row.set_tooltip_text(app.description().as_deref());
            }
            Row::Window(window, _) => {
                let (title, app) = window_labels(&window.title, &window.app_name);
                name.set_text(title);
                app_name.set_text(app);
                app_name.set_visible(!app.is_empty());
                if window.workspace == 0 {
                    badge.set_text("All workspaces");
                } else {
                    badge.set_text(&format!("Workspace {}", window.workspace));
                }
                if app.is_empty() {
                    row.set_tooltip_text(Some(title));
                } else {
                    row.set_tooltip_text(Some(&format!("{title} — {app}")));
                }
            }
        }
    });
    factory
}

#[test]
fn window_labels_keep_the_app_visible_once() {
    assert_eq!(
        window_labels("Outline — Editor", "Editor"),
        ("Outline", "Editor")
    );
    assert_eq!(
        window_labels("Open Editor", "Editor"),
        ("Open Editor", "Editor")
    );
    assert_eq!(window_labels("Files", "Files"), ("Files", ""));
    assert_eq!(window_labels("", "Files"), ("Files", ""));
    assert_eq!(window_labels("Draft", ""), ("Draft", ""));
    assert_eq!(window_labels("", ""), ("Untitled window", ""));
}

// Let GTK own the complete Wayland drag, including Escape and off-dock
// cancellation. The only payload is an installed application's desktop ID.
fn install_drag(row: &gtk::Box, item: &gtk::ListItem, dragging: Rc<Cell<bool>>) {
    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::COPY);
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    drag.connect_prepare(glib::clone!(
        #[weak]
        item,
        #[upgrade_or]
        None,
        move |source, _, _| {
            let data = item.item().and_downcast::<glib::BoxedAnyObject>()?;
            let target = data.borrow::<Row>();
            let (_, app) = target.application()?;
            let id = app.id()?;
            let widget = source.widget()?;
            let theme = gtk::IconTheme::for_display(&widget.display());
            let icon = app_icon::resolve(app, &theme)
                .unwrap_or_else(|| gio::ThemedIcon::new("application-x-executable").upcast());
            let image = theme.lookup_by_gicon(
                &icon,
                40,
                widget.scale_factor(),
                widget.direction(),
                gtk::IconLookupFlags::empty(),
            );
            source.set_icon(Some(&image), 20, 20);
            Some(gdk::ContentProvider::for_value(&id.as_str().to_value()))
        }
    ));
    let started = dragging.clone();
    drag.connect_drag_begin(move |_, _| {
        started.set(true);
        reveal_dock(true);
    });
    drag.connect_drag_end(move |_, _, _| {
        dragging.set(false);
        reveal_dock(false);
    });
    row.add_controller(drag);
}

fn reveal_dock(dragging: bool) {
    if let Some(bus) = gio::Application::default().and_then(|app| app.dbus_connection()) {
        bus.call(
            Some("org.gnome.Shell"),
            "/org/a5os/Dock",
            "org.a5os.Dock",
            "Dragging",
            Some(&(dragging,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            1000,
            gio::Cancellable::NONE,
            |_| {},
        );
    }
}
