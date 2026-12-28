use crate::process::{self, Group, OwnerName, Row, Target};
use adw::prelude::*;
use gtk::{
    Orientation::{Horizontal, Vertical},
    accessible::Property,
    gio, glib, pango,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Cpu,
    Memory,
}

struct Item {
    row: Row,
    expanded: bool,
    child: bool,
}

// Keep the list positions stable across samples. Removing every item on a
// refresh invalidates GTK's scroll anchor and can jump to the end of the list.
type Render = Rc<dyn Fn(&Item)>;
struct Slot {
    data: Item,
    render: Option<Render>,
}

pub struct Table {
    pub view: gtk::Box,
    pub search: gtk::SearchEntry,
    count: gtk::Label,
    empty: gtk::Label,
    store: gio::ListStore,
    groups: RefCell<Vec<Group>>,
    expanded: RefCell<HashSet<OwnerName>>,
    sort: Cell<(Sort, bool)>,
}

// The same widths apply to the headers and recycled row widgets.
fn columns() -> (gtk::Box, [gtk::Label; 5]) {
    let line = gtk::Box::new(Horizontal, 0);
    line.add_css_class("process-row");
    let labels = [0, 8, 9, 10, 12].map(|width| {
        gtk::Label::builder()
            .width_chars(width)
            .hexpand(width == 0)
            .xalign(if width == 0 { 0. } else { 1. })
            .ellipsize(pango::EllipsizeMode::End)
            .single_line_mode(true)
            .build()
    });
    (line, labels)
}

impl Table {
    pub fn new(window: &adw::ApplicationWindow) -> Rc<Self> {
        let view = gtk::Box::new(Vertical, 0);
        let toolbar = gtk::Box::new(Horizontal, 10);
        let title = gtk::Label::builder()
            .label("Processes")
            .css_classes(["a5os-heading"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build();
        let count = gtk::Label::new(None);
        count.add_css_class("a5os-muted");
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search name or PID")
            .hexpand(true)
            .halign(gtk::Align::End)
            .width_request(235)
            .search_delay(80)
            .build();
        search.update_property(&[Property::Label("Search by process name or PID")]);
        toolbar.append(&title);
        toolbar.append(&count);
        toolbar.append(&search);
        toolbar.set_margin_bottom(12);
        view.append(&toolbar);

        let body = gtk::Box::new(Vertical, 0);
        body.set_css_classes(&["a5os-card", "processes"]);
        view.append(&body);
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let empty = gtk::Label::builder()
            .label("Reading processes…")
            .vexpand(true)
            .css_classes(["a5os-muted"])
            .build();
        let this = Rc::new(Self {
            view,
            search,
            count,
            empty,
            store,
            groups: RefCell::default(),
            expanded: RefCell::default(),
            sort: Cell::new((Sort::Cpu, true)),
        });
        body.append(&this.headers());
        body.append(&gtk::Separator::new(Horizontal));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(glib::clone!(
            #[weak]
            window,
            move |_, obj| {
                setup_row(obj.downcast_ref().unwrap(), &window);
            }
        ));
        factory.connect_unbind(|_, obj| {
            let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
            if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
                obj.borrow_mut::<Slot>().render = None;
            }
        });
        let list = gtk::ListView::new(
            Some(gtk::NoSelection::new(Some(this.store.clone()))),
            Some(factory),
        );
        list.set_single_click_activate(true);
        list.connect_activate(glib::clone!(
            #[weak]
            this,
            move |_, index| {
                let Some(obj) = this
                    .store
                    .item(index)
                    .and_downcast::<glib::BoxedAnyObject>()
                else {
                    return;
                };
                let slot = obj.borrow::<Slot>();
                let item = &slot.data;
                if item.row.target.is_some() {
                    return;
                }
                let owner = &item.row.owner;
                if item.expanded {
                    this.expanded.borrow_mut().remove(owner);
                } else {
                    this.expanded.borrow_mut().insert(owner.clone());
                }
                drop(slot);
                this.refresh();
            }
        ));
        // Keep ListView directly in the scroller so GTK only binds nearby rows.
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .min_content_height(156)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        let content = gtk::Overlay::new();
        content.set_child(Some(&scroll));
        content.add_overlay(&this.empty);
        body.append(&content);
        this.search.connect_search_changed(glib::clone!(
            #[weak]
            this,
            move |_| {
                this.refresh();
                scroll.vadjustment().set_value(0.);
            }
        ));
        this.search.connect_stop_search(|entry| entry.set_text(""));
        this
    }

    fn headers(self: &Rc<Self>) -> gtk::Box {
        let (header, [name, user, id, cpu, memory]) = columns();
        header.add_css_class("titles");
        user.set_label("Owner");
        id.set_label("PID");
        let buttons = [
            ("Name", Sort::Name, name),
            ("CPU", Sort::Cpu, cpu),
            ("Memory", Sort::Memory, memory),
        ];
        let update = Rc::new({
            let buttons = buttons.clone();
            move |(column, descending)| {
                for (title, key, label) in &buttons {
                    let arrow = if *key != column {
                        ""
                    } else if descending {
                        " ↓"
                    } else {
                        " ↑"
                    };
                    label.set_label(&format!("{title}{arrow}"));
                }
            }
        });
        update(self.sort.get());
        for (title, key, label) in buttons {
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(["flat"])
                .tooltip_text(format!("Sort by {title}"))
                .build();
            button.connect_clicked(glib::clone!(
                #[weak(rename_to=this)]
                self,
                #[strong]
                update,
                move |_| {
                    let (column, down) = this.sort.get();
                    this.sort.set((
                        key,
                        if key == column {
                            !down
                        } else {
                            key != Sort::Name
                        },
                    ));
                    update(this.sort.get());
                    this.refresh();
                }
            ));
            header.append(&button);
            if key == Sort::Name {
                header.append(&user);
                header.append(&id);
            }
        }
        let space = gtk::Box::new(Horizontal, 0);
        space.set_width_request(44);
        header.append(&space);
        header
    }

    pub fn load(&self, mut groups: Vec<Group>, count: usize) {
        self.count.set_label(&count.to_string());
        self.empty.set_label(if count == 0 {
            "Process information unavailable"
        } else {
            "No matching processes"
        });
        self.expanded.borrow_mut().retain(|owner| {
            groups
                .iter()
                .any(|g| !g.children.is_empty() && g.summary.owner == *owner)
        });
        groups.sort_unstable_by(|a, b| {
            a.search
                .cmp(&b.search)
                .then(a.summary.owner.uid.cmp(&b.summary.owner.uid))
        });
        self.groups.replace(groups);
        self.refresh();
    }

    fn refresh(&self) {
        let query = self.search.text().trim().to_lowercase();
        let (sort, descending) = self.sort.get();
        let groups = self.groups.borrow();
        let mut matched: Vec<_> = groups
            .iter()
            .filter(|g| {
                g.search.contains(&query)
                    || g.summary.target.is_some() && g.summary.id == query
                    || g.children.iter().any(|r| r.id == query)
            })
            .collect();
        matched.sort_by(|a, b| {
            let order = match sort {
                Sort::Cpu => a
                    .summary
                    .cpu
                    .total_cmp(&b.summary.cpu)
                    .then(a.summary.rss.cmp(&b.summary.rss)),
                Sort::Memory => a.summary.rss.cmp(&b.summary.rss),
                Sort::Name => a.search.cmp(&b.search),
            };
            if descending { order.reverse() } else { order }
        });
        let expanded = self.expanded.borrow();
        let mut items = Vec::new();
        for group in matched {
            let open = expanded.contains(&group.summary.owner);
            if group.search.contains(&query) || group.summary.target.is_some() {
                items.push(Item {
                    row: group.summary.clone(),
                    expanded: open,
                    child: false,
                });
                if !open {
                    continue;
                }
            }
            for child in &group.children {
                if group.search.contains(&query) || child.id == query {
                    items.push(Item {
                        row: child.clone(),
                        expanded: false,
                        child: true,
                    });
                }
            }
        }
        self.empty.set_visible(items.is_empty());
        let kept = self.store.n_items().min(items.len() as u32);
        let mut items = items.into_iter();
        for index in 0..kept {
            let obj = self
                .store
                .item(index)
                .and_downcast::<glib::BoxedAnyObject>()
                .unwrap();
            let mut slot = obj.borrow_mut::<Slot>();
            slot.data = items.next().unwrap();
            if let Some(render) = &slot.render {
                render(&slot.data);
            }
        }
        let added: Vec<_> = items
            .map(|data| glib::BoxedAnyObject::new(Slot { data, render: None }))
            .collect();
        if !added.is_empty() || kept != self.store.n_items() {
            self.store.splice(kept, self.store.n_items() - kept, &added);
        }
    }
}

fn setup_row(item: &gtk::ListItem, window: &adw::ApplicationWindow) {
    let (line, [name, user, id, cpu, memory]) = columns();
    let arrow = gtk::Image::new();
    arrow.set_width_request(24);
    line.append(&arrow);
    for label in [&name, &user, &id, &cpu, &memory] {
        line.append(label);
    }
    let end = a5os_ui::button("process-stop-symbolic", "End Process…");
    end.set_margin_start(10);
    line.append(&end);
    item.set_child(Some(&line));
    end.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        item,
        move |_| {
            if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>()
                && let Some(target) = &obj.borrow::<Slot>().data.row.target
                && target.allowed()
            {
                confirm(&window, target.clone());
            }
        }
    ));
    let weak = item.downgrade();
    let render: Render = Rc::new(move |data| {
        let Some(item) = weak.upgrade() else {
            return;
        };
        let row = &data.row;
        let group = row.target.is_none();
        item.set_activatable(group);
        if group {
            arrow.set_icon_name(Some(if data.expanded {
                "pan-down-symbolic"
            } else {
                "pan-end-symbolic"
            }));
            name.add_css_class("group");
        } else {
            arrow.clear();
            name.remove_css_class("group");
        }
        name.set_margin_start(if data.child { 24 } else { 0 });
        name.set_label(&row.owner.name);
        name.set_tooltip_text(Some(&row.owner.name));
        user.set_label(&row.user);
        id.set_label(&row.id);
        cpu.set_label(&row.cpu_text);
        memory.set_label(&row.memory);
        let can_end = row.target.as_ref().is_some_and(Target::allowed);
        if can_end {
            end.update_property(&[Property::Label(&format!(
                "End {}, PID {}",
                row.owner.name, row.id
            ))]);
        }
        end.set_sensitive(can_end);
        end.set_opacity(if can_end { 0.75 } else { 0. });
        end.set_can_target(can_end);
    });
    item.connect_item_notify(move |item| {
        if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
            let mut slot = obj.borrow_mut::<Slot>();
            render(&slot.data);
            slot.render = Some(render.clone());
        }
    });
}

fn confirm(window: &adw::ApplicationWindow, target: Target) {
    let dialog = adw::AlertDialog::new(
        Some(&format!("End “{}”?", target.owner.name)),
        Some(&format!(
            "Process {} will receive a request to quit. Unsaved work may be lost.",
            target.pid
        )),
    );
    dialog.add_responses(&[("cancel", "Cancel"), ("end", "End Process")]);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("end", adw::ResponseAppearance::Destructive);
    dialog.connect_response(
        Some("end"),
        glib::clone!(
            #[weak]
            window,
            move |_, _| {
                let target = target.clone();
                glib::spawn_future_local(glib::clone!(
                    #[weak]
                    window,
                    async move {
                        if let Err(e) = gio::spawn_blocking(move || process::end(&target))
                            .await
                            .unwrap()
                        {
                            a5os_ui::error_dialog("Couldn’t end process", &e.to_string())
                                .present(Some(&window));
                        }
                    }
                ));
            }
        ),
    );
    dialog.present(Some(window));
}
