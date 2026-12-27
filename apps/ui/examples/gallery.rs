//! An in-memory exercise of the A5OS components. No preferences are saved.
use gtk::{Align, Orientation, glib, prelude::*};

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.a5os.Gallery")
        .build();
    app.connect_startup(|_| a5os_ui::init());
    app.connect_activate(show);
    app.run()
}

fn show(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("A5OS Gallery")
        .default_width(760)
        .default_height(520)
        .build();
    a5os_ui::style_window(&window);
    let header = a5os_ui::header("Component Gallery");
    let style = adw::StyleManager::default();
    let dark = a5os_ui::button(
        if style.is_dark() {
            "weather-clear-symbolic"
        } else {
            "weather-clear-night-symbolic"
        },
        "Switch appearance",
    );
    println!("Dark = {}", style.is_dark());
    println!("High contrast = {}", style.is_high_contrast());
    dark.connect_clicked(move |button| {
        let light = style.is_dark();
        style.set_color_scheme(if light {
            adw::ColorScheme::ForceLight
        } else {
            adw::ColorScheme::ForceDark
        });
        button.set_icon_name(if light {
            "weather-clear-night-symbolic"
        } else {
            "weather-clear-symbolic"
        });
        println!("Dark = {}", style.is_dark());
    });
    header.pack_start(&dark);
    window.set_titlebar(Some(&header));

    let root = gtk::Box::new(Orientation::Vertical, 0);
    let stack = gtk::Stack::builder()
        .vexpand(true)
        .vhomogeneous(false)
        .hhomogeneous(false)
        .build();
    root.append(&stack);
    let empty = a5os_ui::empty_state(
        "document-edit-symbolic",
        "No notes yet",
        "Start a temporary note to try the controls. Closing this window clears the note.",
    );
    let new = gtk::Button::builder()
        .label("New Note")
        .halign(Align::Center)
        .css_classes(["suggested-action", "a5os-primary"])
        .build();
    empty.append(&new);
    stack.add_named(&empty, Some("empty"));

    let page = gtk::Box::new(Orientation::Vertical, 0);
    let actions = gtk::Box::new(Orientation::Horizontal, 6);
    actions.add_css_class("a5os-toolbar");
    let back = a5os_ui::button("go-previous-symbolic", "Clear note and return to gallery");
    actions.append(&back);
    actions.append(&gtk::Label::new(Some("Temporary note")));
    page.append(&actions);
    let content = gtk::Box::new(Orientation::Vertical, 12);
    content.add_css_class("a5os-page");
    let card = gtk::Box::new(Orientation::Vertical, 10);
    card.add_css_class("a5os-card");
    let label = gtk::Label::builder()
        .label("Untitled")
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["a5os-heading"])
        .build();
    let entry = gtk::Entry::builder().placeholder_text("Note title").build();
    card.append(&label);
    entry.connect_changed(move |entry| {
        let title = entry.text();
        label.set_text(if title.is_empty() { "Untitled" } else { &title });
    });
    card.append(&entry);
    content.append(&card);
    page.append(&content);
    stack.add_named(&page, Some("note"));
    let footer = gtk::Label::builder()
        .label("Sandbox  •  Changes stay in this window")
        .xalign(0.0)
        .wrap(true)
        .css_classes(["a5os-status", "a5os-muted"])
        .build();
    root.append(&footer);
    window.set_child(Some(&root));

    new.connect_clicked(glib::clone!(
        #[weak]
        stack,
        #[weak]
        entry,
        move |_| {
            stack.set_visible_child_name("note");
            entry.grab_focus();
            println!("Note opened");
        }
    ));
    back.connect_clicked(glib::clone!(
        #[weak]
        stack,
        #[weak]
        entry,
        #[weak]
        new,
        move |_| {
            entry.set_text("");
            stack.set_visible_child_name("empty");
            new.grab_focus();
            println!("Note cleared");
        }
    ));
    entry.connect_activate(glib::clone!(
        #[weak]
        back,
        move |entry| {
            println!("Entry length = {}", entry.text_length());
            back.grab_focus();
        }
    ));
    window.present();
    new.grab_focus();
}
