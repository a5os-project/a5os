//! Shared GTK components for A5OS applications.
use gtk::prelude::*;

pub fn init() {
    adw::init().expect("GTK display");
}

pub fn button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .build()
}

pub fn header(title: &str) -> gtk::HeaderBar {
    let bar = gtk::HeaderBar::new();
    bar.set_title_widget(Some(&gtk::Label::new(Some(title))));
    bar
}

pub fn empty_state(icon: &str, title: &str, detail: &str) -> gtk::Box {
    let view = gtk::Box::new(gtk::Orientation::Vertical, 12);
    view.append(&gtk::Image::from_icon_name(icon));
    view.append(&gtk::Label::new(Some(title)));
    view.append(&gtk::Label::new(Some(detail)));
    view
}

pub fn style_window(window: &impl IsA<gtk::Window>) {
    window.add_css_class("a5os");
}
