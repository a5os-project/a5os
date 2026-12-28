//! Inspect just one process while its dialog is open. Never signal a thread.
use crate::process::{self, Target};
use adw::prelude::*;
use gtk::{
    Orientation::{Horizontal, Vertical},
    gio, glib, pango,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn line() -> (gtk::Box, [gtk::Label; 4]) {
    let line = gtk::Box::new(Horizontal, 12);
    line.add_css_class("thread-row");
    let labels = [0, 9, 13, 9].map(|width| {
        let label = gtk::Label::builder()
            .width_chars(width)
            .hexpand(width == 0)
            .xalign(if width == 0 { 0. } else { 1. })
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        line.append(&label);
        label
    });
    (line, labels)
}

pub fn show(window: &adw::ApplicationWindow, target: Target) {
    let dialog = adw::Dialog::builder()
        .title("Threads")
        .content_width(630)
        .content_height(500)
        .build();
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(
        "Threads",
        &format!("{} · PID {}", target.owner.name, target.pid),
    );
    header.set_title_widget(Some(&title));
    toolbar.add_top_bar(&header);
    let page = gtk::Box::new(Vertical, 10);
    page.add_css_class("a5os-page");
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search name or thread ID")
        .build();
    page.append(&search);
    let card = gtk::Box::new(Vertical, 0);
    card.set_css_classes(&["a5os-card", "processes"]);
    let (columns, labels) = line();
    columns.add_css_class("titles");
    for (label, name) in labels.iter().zip(["Thread", "ID", "State", "CPU"]) {
        label.set_label(name);
    }
    card.append(&columns);
    card.append(&gtk::Separator::new(Horizontal));
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let (row, columns) = line();
        item.set_child(Some(&row));
        item.connect_item_notify(move |item| {
            if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
                for (column, text) in columns.iter().zip(obj.borrow::<[String; 4]>().iter()) {
                    column.set_label(text);
                }
            }
        });
    });
    let list = gtk::ListView::new(
        Some(gtk::NoSelection::new(Some(store.clone()))),
        Some(factory),
    );
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    card.append(&scroll);
    page.append(&card);
    let status = gtk::Label::builder()
        .label("Reading threads…")
        .xalign(0.)
        .css_classes(["a5os-muted", "a5os-caption"])
        .build();
    page.append(&status);
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));
    let rows = Rc::new(RefCell::new(Vec::<[String; 4]>::new()));
    let refresh = glib::clone!(
        #[strong]
        rows,
        #[weak]
        search,
        #[strong]
        status,
        move || {
            let text = search.text().trim().to_lowercase();
            let data = rows.borrow();
            let visible: Vec<_> = data
                .iter()
                .filter(|row| row[1] == text || row[0].to_lowercase().contains(&text))
                .map(|r| glib::BoxedAnyObject::new(r.clone()))
                .collect();
            let offset = scroll.vadjustment().value();
            store.splice(0, store.n_items(), &visible);
            scroll.vadjustment().set_value(offset);
            let count = match visible.len() {
                0 => "No matching threads".into(),
                1 => "1 thread".into(),
                n => format!("{n} threads"),
            };
            status.set_label(&format!("{count} · 100% CPU equals one logical processor"));
        }
    );
    search.connect_search_changed(glib::clone!(
        #[strong]
        refresh,
        move |_| refresh()
    ));
    search.connect_stop_search(glib::clone!(
        #[weak]
        dialog,
        move |search| {
            if search.text().is_empty() {
                dialog.close();
            } else {
                search.set_text("");
            }
        }
    ));
    dialog.present(Some(window));
    let weak = dialog.downgrade();
    glib::spawn_future_local(async move {
        let mut sampler = process::Threads::default();
        let mut delay = Duration::from_millis(250);
        while weak.upgrade().is_some_and(|d| d.is_mapped()) {
            let proc = target.clone();
            let (next, result) = gio::spawn_blocking(move || {
                let result = sampler.sample(&proc);
                (sampler, result)
            })
            .await
            .unwrap();
            sampler = next;
            match result {
                Ok(data) => {
                    rows.replace(data);
                    refresh();
                }
                Err(_) => {
                    search.set_sensitive(false);
                    status.set_label("The process exited or its threads are no longer available.");
                    break;
                }
            }
            glib::timeout_future(delay).await;
            delay = Duration::from_secs(1);
        }
    });
}
