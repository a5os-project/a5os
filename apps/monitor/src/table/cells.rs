use super::*;
use gtk::pango;

pub(super) fn load_icons(table: &Rc<Table>) {
    glib::spawn_future_local(glib::clone!(
        #[weak]
        table,
        async move {
            let Ok(entries) = gio::spawn_blocking(|| {
                let mut entries = HashMap::new();
                for app in gio::AppInfo::all() {
                    let Some(icon) = app.icon().and_then(|i| i.to_string()) else {
                        continue;
                    };
                    if let Some(id) = app.id() {
                        entries
                            .insert(id.trim_end_matches(".desktop").to_lowercase(), icon.clone());
                    }
                    if app.should_show()
                        && let Some(name) = app
                            .executable()
                            .as_deref()
                            .and_then(|p| p.file_name())
                            .and_then(|n| n.to_str())
                    {
                        entries.entry(name.to_lowercase()).or_insert(icon);
                    }
                }
                entries
            })
            .await
            else {
                return;
            };
            table.icons.replace(
                entries
                    .into_iter()
                    .filter_map(|(name, icon)| Some((name, gio::Icon::for_string(&icon).ok()?)))
                    .collect(),
            );
            // The first sample may have arrived while GIO indexed the apps.
            for obj in table.store.iter::<glib::BoxedAnyObject>().flatten() {
                let slot = obj.borrow::<Slot>();
                for (key, render) in &slot.cells {
                    if *key == Name {
                        render(&slot.data);
                    }
                }
            }
        }
    ));
}

pub(super) fn factory(
    key: Column,
    table: &Rc<Table>,
    window: &adw::ApplicationWindow,
) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(glib::clone!(
        #[weak]
        window,
        #[weak]
        table,
        move |_, obj| {
            let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
            let render = match key {
                Name => name_cell(item, &table),
                Actions => actions(item, &window, &table),
                _ => value_cell(item, key, &table),
            };
            item.connect_item_notify(move |item| {
                if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
                    let mut slot = obj.borrow_mut::<Slot>();
                    render(&slot.data);
                    slot.cells.push((key, render.clone()));
                }
            });
        }
    ));
    factory.connect_unbind(move |_, obj| {
        let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
        if let Some(obj) = item.item().and_downcast::<glib::BoxedAnyObject>() {
            obj.borrow_mut::<Slot>()
                .cells
                .retain(|(col, _)| *col != key);
        }
    });
    factory
}

fn name_cell(item: &gtk::ListItem, table: &Rc<Table>) -> Render {
    let line = gtk::Box::new(Horizontal, 6);
    let arrow = gtk::Image::new();
    arrow.set_width_request(16);
    let icon = gtk::Image::builder().pixel_size(22).build();
    let name = gtk::Label::builder()
        .xalign(0.)
        .hexpand(true)
        .ellipsize(pango::EllipsizeMode::End)
        .single_line_mode(true)
        .build();
    line.append(&arrow);
    line.append(&icon);
    line.append(&name);
    item.set_child(Some(&line));
    let click = gtk::GestureClick::new();
    // A group expands on a single click. Keep the second press from
    // activating the row a second time via ColumnView's double-click.
    click.connect_pressed(glib::clone!(
        #[weak]
        item,
        #[weak]
        table,
        move |gesture, n, _, _| {
            if n == 2
                && table
                    .row(item.position())
                    .is_some_and(|row| row.target.is_none())
            {
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        }
    ));
    click.connect_released(glib::clone!(
        #[weak]
        item,
        #[weak]
        table,
        move |_, n, _, _| {
            if n == 1
                && let Some(row) = table.row(item.position())
                && row.target.is_none()
                && table.mode.get() != Mode::History
            {
                table.toggle(&row.owner);
            }
        }
    ));
    line.add_controller(click);
    Rc::new(glib::clone!(
        #[weak]
        table,
        move |data: &Item| {
            let row = &data.row;
            arrow.set_icon_name(if data.group {
                Some(if data.expanded {
                    "pan-down-symbolic"
                } else {
                    "pan-end-symbolic"
                })
            } else {
                None
            });
            arrow.set_margin_start(if data.child { 16 } else { 0 });
            if data.group {
                name.add_css_class("group");
            } else {
                name.remove_css_class("group");
            }
            name.set_label(&row.owner.name);
            name.set_tooltip_text(Some(&row.owner.name));
            if data.group && table.mode.get() == Mode::Users {
                icon.set_icon_name(Some("avatar-default-symbolic"));
            } else if let Some(app) = table.icons.borrow().get(&row.owner.name.to_lowercase()) {
                icon.set_from_gicon(app);
            } else {
                icon.set_icon_name(Some(if row.owner.uid == 0 {
                    "preferences-system-symbolic"
                } else {
                    "application-x-executable-symbolic"
                }));
            }
        }
    ))
}

fn value_cell(item: &gtk::ListItem, key: Column, table: &Rc<Table>) -> Render {
    let label = gtk::Label::builder()
        .xalign(if key == Owner { 0. } else { 1. })
        .ellipsize(pango::EllipsizeMode::End)
        .single_line_mode(true)
        .build();
    if matches!(key, Owner | Pid) {
        label.add_css_class("process-meta");
        item.set_child(Some(&label));
        return Rc::new(move |data| {
            label.set_label(if key == Owner {
                &data.row.user
            } else {
                &data.row.id
            })
        });
    }
    let overlay = gtk::Overlay::new();
    let bar = gtk::ProgressBar::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .valign(gtk::Align::Center)
        .build();
    bar.set_css_classes(&[
        "heat",
        match key {
            Cpu => "cpu",
            Memory => "ram",
            Vram => "gpu",
            Read | Write => "disk",
            _ => "network",
        },
    ]);
    overlay.set_child(Some(&bar));
    label.set_margin_end(6);
    overlay.add_overlay(&label);
    item.set_child(Some(&overlay));
    Rc::new(glib::clone!(
        #[weak]
        table,
        move |data: &Item| {
            let value = key.value(&data.row);
            let peak = table.peaks.get()[key as usize - Cpu as usize];
            bar.set_fraction(if peak > 0. {
                value.unwrap_or_default() / peak
            } else {
                0.
            });
            match key {
                Cpu => label.set_label(&data.row.cpu_text),
                Memory => label.set_label(&data.row.memory),
                Vram => label.set_label(
                    &value
                        .map(crate::metrics::bytes)
                        .unwrap_or_else(|| "—".into()),
                ),
                _ => {
                    if let Some(v) = value {
                        label.set_label(&format!("{}/s", crate::metrics::bytes(v)));
                    } else {
                        label.set_label("—");
                    }
                }
            }
        }
    ))
}

fn actions(item: &gtk::ListItem, window: &adw::ApplicationWindow, table: &Rc<Table>) -> Render {
    let line = gtk::Box::new(Horizontal, 0);
    let threads = a5os_ui::button("view-list-bullet-symbolic", "View Threads");
    let end = a5os_ui::button("process-stop-symbolic", "End Process…");
    end.add_css_class("end-process");
    for (button, stop) in [(&threads, false), (&end, true)] {
        button.connect_clicked(glib::clone!(
            #[weak]
            window,
            #[weak]
            item,
            #[weak]
            table,
            move |_| {
                if let Some(row) = table.row(item.position())
                    && let Some(target) = &row.target
                {
                    if !stop {
                        crate::threads::show(&window, target.clone());
                    } else if target.allowed() {
                        confirm(&window, target.clone());
                    }
                }
            }
        ));
        line.append(button);
    }
    item.set_child(Some(&line));
    Rc::new(move |data| {
        let row = &data.row;
        for (button, visible, action) in [
            (&threads, row.target.is_some(), "View threads for"),
            (
                &end,
                row.target.as_ref().is_some_and(Target::allowed),
                "End",
            ),
        ] {
            button.set_sensitive(visible);
            button.set_can_target(visible);
            button.set_opacity(if visible { 1. } else { 0. });
            if visible && let Some(target) = &row.target {
                button.update_property(&[Property::Label(&format!(
                    "{action} {}, PID {}",
                    target.owner.name, target.pid
                ))]);
            }
        }
    })
}
