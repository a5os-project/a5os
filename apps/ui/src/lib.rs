//! Shared GTK components for A5OS applications.
//!
//! Call [`init`] on the GTK thread, then [`style_window`] for each application
//! window. The embedded stylesheet is scoped to these windows.
//!
//! ```no_run
//! use gtk::prelude::*;
//!
//! a5os_ui::init();
//! let window = gtk::Window::new();
//! a5os_ui::style_window(&window);
//! let bar = a5os_ui::header("Notes");
//! bar.pack_start(&a5os_ui::button("list-add-symbolic", "New Note"));
//! window.set_titlebar(Some(&bar));
//! window.set_child(Some(&a5os_ui::empty_state(
//!     "document-edit-symbolic", "No notes yet", "Create a note to get started.",
//! )));
//! ```
use gtk::prelude::*;
use gtk::{Align, Orientation, accessible::Property, pango};

/// Initialize GTK and libadwaita once, following the desktop appearance.
///
/// Call before constructing widgets, on the main thread. A GTK display must
/// be available. Repeated calls do not stack style providers.
pub fn init() {
    thread_local! {
        static STYLES: () = {
            adw::init().expect("A5OS needs a graphical display");
            let display = gtk::gdk::Display::default().expect("GTK display");
            let provider = gtk::CssProvider::new();
            let style = adw::StyleManager::for_display(&display);
            // Leave room for app-specific rules and the user's GTK stylesheet.
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION - 1,
            );
            let refresh = move |style: &adw::StyleManager| {
                let css = match (style.is_high_contrast(), style.is_dark()) {
                    (true, _) => include_str!("layout.css"),
                    (false, true) => concat!(
                        include_str!("layout.css"),
                        include_str!("horizon.css"),
                        include_str!("dark.css"),
                    ),
                    (false, false) => concat!(include_str!("layout.css"), include_str!("horizon.css")),
                };
                provider.load_from_string(css);
            };
            refresh(&style);
            style.connect_dark_notify(refresh.clone());
            style.connect_high_contrast_notify(refresh);
        };
    }
    STYLES.with(|_| ());
}

/// Give an icon-only action a visible tooltip and an explicit accessible name.
pub fn button(icon: &str, tooltip: &str) -> gtk::Button {
    let action = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .css_classes(["flat", "a5os-icon-button"])
        .build();
    action.update_property(&[Property::Label(tooltip)]);
    action
}

/// Create a native title bar with a centered, single-line title. Keep GTK's
/// normal window controls and allow the title to yield space to actions.
pub fn header(title: &str) -> gtk::HeaderBar {
    let bar = gtk::HeaderBar::new();
    bar.add_css_class("a5os-header");
    let caption = gtk::Label::builder()
        .label(title)
        .css_classes(["title"])
        .single_line_mode(true)
        .ellipsize(pango::EllipsizeMode::Middle)
        .build();
    bar.set_title_widget(Some(&caption));
    bar
}

/// Center a symbolic illustration, heading and explanation. Append actions
/// directly to the returned box. All text is plain and wraps at narrow sizes.
pub fn empty_state(icon: &str, title: &str, detail: &str) -> gtk::Box {
    let view = gtk::Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .halign(Align::Center)
        .valign(Align::Center)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["a5os-empty"])
        .build();
    let symbol = gtk::Image::builder()
        .icon_name(icon)
        .pixel_size(40)
        .halign(Align::Center)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    view.append(&symbol);
    let heading = gtk::Label::builder()
        .label(title)
        .justify(gtk::Justification::Center)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .max_width_chars(32)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["a5os-heading"])
        .build();
    heading.update_property(&[Property::Level(1)]);
    view.append(&heading);
    let hint = gtk::Label::builder()
        .label(detail)
        .justify(gtk::Justification::Center)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .max_width_chars(44)
        .css_classes(["a5os-muted"])
        .visible(!detail.is_empty())
        .build();
    view.append(&hint);
    view
}

/// Opt a GTK or libadwaita window into the shared A5OS visual language.
pub fn style_window(window: &impl IsA<gtk::Window>) {
    window.as_ref().add_css_class("a5os");
}
