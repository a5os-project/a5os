//! A row owns the target it displays, even while GIO refreshes the catalog.
use crate::Catalog;
use gio_unix::DesktopAppInfo;
use gtk::{glib, pango, prelude::*};
use lumen_search::{Match, Window, WindowIndex};

pub enum Row {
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
            Self::Window(_, None) => None,
        }
    }

    pub fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::App(_, a), Self::App(_, b)) => a.id() == b.id(),
            (Self::Window(a, _), Self::Window(b, _)) => a.id == b.id,
            _ => false,
        }
    }

    pub fn shortcuts(&self) -> &'static str {
        match self {
            Self::Window(_, Some(_)) => "Enter   Switch       Shift+Enter   New window",
            Self::Window(_, None) => "↑ ↓   Select       Enter   Switch",
            Self::App(..) => "↑ ↓   Select       Enter   Launch",
        }
    }
}

pub fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let image = gtk::Image::new();
        image.set_pixel_size(32);
        row.append(&image);
        let labels = gtk::Box::new(gtk::Orientation::Vertical, 1);
        labels.set_hexpand(true);
        for class in ["name", "detail"] {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .single_line_mode(true)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            label.add_css_class(class);
            labels.append(&label);
        }
        row.append(&labels);
        let badge = gtk::Label::builder()
            .max_width_chars(24)
            .ellipsize(pango::EllipsizeMode::End)
            .valign(gtk::Align::Center)
            .build();
        badge.add_css_class("hint");
        row.append(&badge);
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
        let detail = labels.last_child().and_downcast::<gtk::Label>().unwrap();
        let badge = row.last_child().and_downcast::<gtk::Label>().unwrap();
        let icon = target.application().and_then(|(_, app)| app.icon());
        if let Some(icon) = icon {
            image.set_from_gicon(&icon);
        } else {
            image.set_icon_name(Some("application-x-executable"));
        }

        match &*target {
            Row::App(_, app) => {
                let title = app.display_name();
                name.set_text(&title);
                detail.set_text("");
                detail.set_visible(false);
                badge.remove_css_class("workspace");
                badge.set_text(
                    app.generic_name()
                        .filter(|s| *s != title)
                        .as_deref()
                        .unwrap_or(""),
                );
                row.set_tooltip_text(app.description().as_deref());
            }
            Row::Window(window, _) => {
                let title = match (window.title.as_str(), window.app_name.as_str()) {
                    ("", "") => "Untitled window",
                    ("", app) => app,
                    (title, _) => title,
                };
                name.set_text(title);
                detail.set_text(&window.app_name);
                detail.set_visible(!window.app_name.is_empty() && title != window.app_name);
                badge.add_css_class("workspace");
                if window.workspace == 0 {
                    badge.set_text("All workspaces");
                } else {
                    badge.set_text(&format!("Workspace {}", window.workspace));
                }
                row.set_tooltip_text(Some(title));
            }
        }
    });
    factory
}
