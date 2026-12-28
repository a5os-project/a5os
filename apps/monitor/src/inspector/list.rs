use super::label;
use adw::prelude::*;
use gtk::{
    Orientation::{Horizontal, Vertical},
    gio, glib, pango,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

type Row = [String; 4];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Threads,
    Files,
    Network,
}

fn line(kind: Kind) -> (gtk::Box, Vec<gtk::Label>) {
    let line = gtk::Box::new(Horizontal, 12);
    line.add_css_class("thread-row");
    let widths: &[i32] = match kind {
        Kind::Threads => &[0, 9, 12, 8],
        Kind::Files => &[6, 0],
        Kind::Network => &[7, 0, 0, 11],
    };
    let labels = widths
        .iter()
        .enumerate()
        .map(|(i, &width)| {
            let label = gtk::Label::builder()
                .width_chars(width)
                .hexpand(width == 0)
                .xalign(if kind == Kind::Threads && i > 0 {
                    1.
                } else {
                    0.
                })
                .ellipsize(pango::EllipsizeMode::Middle)
                .build();
            line.append(&label);
            label
        })
        .collect();
    (line, labels)
}

pub(crate) struct List {
    pub page: gtk::Box,
    search: gtk::SearchEntry,
    store: gio::ListStore,
    data: RefCell<Vec<Row>>,
    scroll: gtk::ScrolledWindow,
    status: gtk::Label,
    kind: Kind,
    list: gtk::ListView,
    partial: Cell<Option<bool>>,
}

impl List {
    pub fn new(kind: Kind, dialog: &adw::Dialog) -> Rc<Self> {
        let page = gtk::Box::new(Vertical, 10);
        let (hint, names): (_, &[_]) = match kind {
            Kind::Threads => (
                "Search name or thread ID",
                &["Thread", "ID", "State", "CPU"],
            ),
            Kind::Files => (
                "Search path or file descriptor",
                &["FD", "Open files and directories"],
            ),
            Kind::Network => (
                "Search address, port or protocol",
                &["Type", "Local", "Remote", "State"],
            ),
        };
        let search = gtk::SearchEntry::builder().placeholder_text(hint).build();
        page.append(&search);
        let card = gtk::Box::new(Vertical, 0);
        card.set_css_classes(&["a5os-card", "processes"]);
        let (header, labels) = line(kind);
        header.add_css_class("titles");
        for (label, name) in labels.iter().zip(names) {
            label.set_label(name);
        }
        card.append(&header);
        card.append(&gtk::Separator::new(Horizontal));
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_, object| {
            let item = object.downcast_ref::<gtk::ListItem>().unwrap();
            let (row, columns) = line(kind);
            item.set_child(Some(&row));
            item.connect_item_notify(move |item| {
                if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
                    for (column, text) in columns.iter().zip(obj.borrow::<Row>().iter()) {
                        column.set_label(text);
                        column.set_tooltip_text(Some(text));
                    }
                }
            });
        });
        let list = gtk::ListView::new(
            Some(gtk::NoSelection::new(Some(store.clone()))),
            Some(factory),
        );
        list.set_single_click_activate(kind == Kind::Threads);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        card.append(&scroll);
        page.append(&card);
        let status = label("Reading…", "caption");
        page.append(&status);
        let table = Rc::new(Self {
            page,
            search,
            store,
            data: RefCell::default(),
            scroll,
            status,
            kind,
            list,
            partial: Cell::new(None),
        });
        table.search.connect_search_changed(glib::clone!(
            #[weak]
            table,
            move |search| {
                table.refresh();
                if table.kind == Kind::Threads
                    && !search.text().is_empty()
                    && table.store.n_items() == 1
                {
                    table.list.emit_by_name::<()>("activate", &[&0u32]);
                }
            }
        ));
        table.search.connect_stop_search(glib::clone!(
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
        table
    }

    pub fn focus(&self) {
        self.search.grab_focus();
    }

    pub fn on_activate(&self, callback: impl Fn(&str) + 'static) {
        let store = self.store.clone();
        self.list.connect_activate(move |_, position| {
            if let Some(row) = store.item(position).and_downcast::<glib::BoxedAnyObject>() {
                callback(&row.borrow::<Row>()[1]);
            }
        });
    }

    pub fn update(&self, rows: Vec<Row>, partial: bool) {
        self.search.set_sensitive(true);
        if self.partial.replace(Some(partial)) == Some(partial) && *self.data.borrow() == rows {
            return;
        }
        self.data.replace(rows);
        self.status.set_tooltip_text(
            partial.then_some("Some entries were inaccessible or exceeded the inspection limit"),
        );
        self.refresh();
    }

    pub fn unavailable(&self) {
        self.partial.set(None);
        self.data.borrow_mut().clear();
        self.store.remove_all();
        self.search.set_sensitive(false);
        self.status.set_label("Access to this list is unavailable.");
    }

    fn refresh(&self) {
        let text = self.search.text().trim().to_lowercase();
        let data = self.data.borrow();
        let visible: Vec<_> = data
            .iter()
            .filter(|row| {
                text.is_empty()
                    || match self.kind {
                        Kind::Threads => row[1] == text || row[0].to_lowercase().contains(&text),
                        Kind::Files => row[0] == text || row[1].to_lowercase().contains(&text),
                        Kind::Network => row.iter().any(|v| v.to_lowercase().contains(&text)),
                    }
            })
            .map(|row| glib::BoxedAnyObject::new(row.clone()))
            .collect();
        let offset = self.scroll.vadjustment().value();
        self.store.splice(0, self.store.n_items(), &visible);
        self.scroll.vadjustment().set_value(offset);
        let (name, hint) = match self.kind {
            Kind::Threads => (
                "thread",
                "  ·  Select a thread for its history  ·  100% CPU equals one logical processor",
            ),
            Kind::Files => ("open path", ""),
            Kind::Network => ("connection", "  ·  Connected TCP and UDP sockets"),
        };
        let count = match visible.len() {
            0 if !text.is_empty() => format!("No matching {name}s"),
            0 => format!("No {name}s"),
            1 => format!("1 {name}"),
            n => format!("{n} {name}s"),
        };
        let suffix = if self.partial.get() == Some(true) {
            "  ·  Partial list"
        } else {
            hint
        };
        self.status.set_label(&format!("{count}{suffix}"));
    }
}
