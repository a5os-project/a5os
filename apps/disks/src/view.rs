use crate::{
    Window,
    storage::{Drive, Request, Volume, clean},
};
use adw::prelude::*;
use gtk::{
    Align,
    Orientation::{Horizontal, Vertical},
    gio, glib,
};
use std::rc::Rc;

fn bytes(size: u64) -> String {
    glib::format_size(size)
        .to_string()
        .replace(".0\u{a0}", "\u{a0}")
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::builder()
        .label(text)
        .accessible_role(if matches!(class, "a5os-heading" | "a5os-section") {
            gtk::AccessibleRole::Heading
        } else {
            gtk::AccessibleRole::Label
        })
        .xalign(0.)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    l.set_has_tooltip(true);
    l.connect_query_tooltip(|label, _, _, _, tooltip| {
        if !label.layout().is_ellipsized() {
            return false;
        }
        tooltip.set_text(Some(&label.label()));
        true
    });
    l.add_css_class(class);
    l
}

pub fn sidebar_item(d: &Drive) -> gtk::Box {
    let row = gtk::Box::new(Horizontal, 12);
    row.add_css_class("disk-item");
    let icon = if d.removable {
        "drive-removable-media-symbolic"
    } else {
        "drive-harddisk-symbolic"
    };
    row.append(&gtk::Image::builder().icon_name(icon).pixel_size(22).build());
    let details = gtk::Box::new(Vertical, 2);
    details.append(&label(&d.name, "heading"));
    details.append(&label(
        &format!("{}  ·  {}", bytes(d.size), d.kind),
        "a5os-muted",
    ));
    row.append(&details);
    row
}

const COLORS: [&str; 6] = [
    "#b94b1c", "#6950b9", "#137c75", "#346db1", "#a84176", "#836317",
];

// Sizes and offsets share the same scale. Reserve a small marker for each
// partition so even a tiny boot volume stays visible on a multi-TB drive.
fn map(d: &Drive) -> gtk::Box {
    let card = gtk::Box::new(Vertical, 14);
    card.add_css_class("a5os-card");
    let row = gtk::Box::new(Horizontal, 10);
    let total = label(&bytes(d.size), "title-2");
    total.set_hexpand(true);
    row.append(&total);
    let count = d.volumes.len();
    let noun = if count == 1 { "volume" } else { "volumes" };
    let table = if d.table.is_empty() {
        String::new()
    } else {
        format!("  ·  {}", d.table)
    };
    row.append(&label(&format!("{count} {noun}{table}"), "a5os-muted"));
    card.append(&row);
    let bar = gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .content_height(42)
        .css_classes(["disk-map"])
        .build();
    let parts: Vec<_> = d
        .volumes
        .iter()
        .map(|v| (v.offset, v.size, v.name.clone()))
        .collect();
    let size = d.size as f64;
    bar.set_draw_func(move |w, c, width, height| {
        let width = f64::from(width);
        let height = f64::from(height);
        let r = 9.;
        for (x, y, a) in [
            (width - r, r, -90_f64),
            (width - r, height - r, 0.),
            (r, height - r, 90.),
            (r, r, 180.),
        ] {
            c.arc(x, y, r, a.to_radians(), (a + 90.).to_radians());
        }
        c.clip();
        let min = 14_f64.min(width / (parts.len().max(1) as f64 * 2.));
        let scale = (width - min * parts.len() as f64) / size;
        for (index, (offset, length, name)) in parts.iter().enumerate() {
            let x = *offset as f64 * scale + index as f64 * min;
            let len = *length as f64 * scale + min;
            let color = gtk::gdk::RGBA::parse(COLORS[index % COLORS.len()]).unwrap();
            c.set_source_rgb(
                color.red() as f64,
                color.green() as f64,
                color.blue() as f64,
            );
            c.rectangle(
                x,
                0.,
                if index + 1 == parts.len() {
                    len
                } else {
                    len - 3_f64.min(len * 0.25)
                },
                height,
            );
            let _ = c.fill();
            if len > 80. {
                let layout = w.create_pango_layout(Some(name));
                layout.set_width(((len - 24.) as i32) * gtk::pango::SCALE);
                layout.set_ellipsize(gtk::pango::EllipsizeMode::End);
                let (_, h) = layout.pixel_size();
                let snapshot = gtk::Snapshot::new();
                snapshot.append_layout(&layout, &gtk::gdk::RGBA::WHITE);
                if let Some(node) = snapshot.to_node() {
                    let _ = c.save();
                    c.translate(x + 12., (height - h as f64) / 2.);
                    node.draw(c);
                    let _ = c.restore();
                }
            }
        }
    });
    card.append(&bar);
    let used = d
        .volumes
        .iter()
        .fold(0_u64, |sum, v| sum.saturating_add(v.size));
    let unused = d.size.saturating_sub(used);
    if unused > 4 * 1024 * 1024 {
        card.append(&label(
            &format!("{} outside volumes", bytes(unused)),
            "a5os-muted",
        ));
    }
    card
}

impl Window {
    fn button(self: &Rc<Self>, request: &Request) -> gtk::Button {
        let button = gtk::Button::with_label(request.method);
        button.set_valign(Align::Center);
        button.connect_clicked(glib::clone!(
            #[weak(rename_to=this)]
            self,
            #[strong]
            request,
            move |_| this.reload(Some(request.clone()), false)
        ));
        button
    }

    fn volume(self: &Rc<Self>, index: usize, v: &Volume, queries: &mut Vec<Usage>) -> gtk::Box {
        let row = gtk::Box::new(Horizontal, 12);
        row.add_css_class("disk-volume");
        let badge = label(&(index + 1).to_string(), "disk-number");
        badge.add_css_class(&format!("part{}", index % COLORS.len()));
        badge.set_xalign(0.5);
        badge.set_valign(Align::Start);
        row.append(&badge);
        let body = gtk::Box::new(Vertical, 2);
        body.set_hexpand(true);
        let heading = gtk::Box::new(Horizontal, 8);
        let name = label(&v.name, "heading");
        name.set_hexpand(true);
        heading.append(&name);
        heading.append(&label(&bytes(v.size), "heading"));
        body.append(&heading);
        let meta = gtk::Box::new(Horizontal, 0);
        let info = label(&format!("{}  ·  {}", v.device, v.format), "a5os-muted");
        info.set_selectable(true);
        meta.append(&info);
        if !v.mounts.is_empty() {
            let sep = label("  ·  ", "a5os-muted");
            self.split
                .bind_property("collapsed", &sep, "visible")
                .invert_boolean()
                .sync_create()
                .build();
            self.split
                .bind_property("collapsed", &meta, "orientation")
                .transform_to(|_, narrow: bool| Some(if narrow { Vertical } else { Horizontal }))
                .sync_create()
                .build();
            meta.append(&sep);
        }
        body.append(&meta);
        for (i, mount) in v.mounts.iter().enumerate() {
            let mount_row = gtk::Box::new(Horizontal, 8);
            if i == 0 {
                meta.append(&mount_row);
            } else {
                body.append(&mount_row);
            }
            let path = label(&clean(&mount.to_string_lossy()), "a5os-muted");
            path.set_selectable(true);
            path.set_hexpand(true);
            path.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            mount_row.append(&path);
            let open = gtk::Button::builder()
                .css_classes(["flat", "disk-open"])
                .tooltip_text("Open in Files")
                .build();
            let content = adw::ButtonContent::builder()
                .label("Open in Files")
                .icon_name("folder-open-symbolic")
                .build();
            self.split
                .bind_property("collapsed", &content, "label")
                .transform_to(|_, narrow: bool| Some(if narrow { "" } else { "Open in Files" }))
                .sync_create()
                .build();
            open.set_child(Some(&content));
            open.update_property(&[gtk::accessible::Property::Label("Open in Files")]);
            open.connect_clicked(glib::clone!(
                #[weak(rename_to=this)]
                self,
                #[strong]
                mount,
                move |_| {
                    let uri = gio::File::for_path(&mount).uri();
                    let this = this.clone();
                    glib::spawn_future_local(async move {
                        if let Err(e) = gio::AppInfo::launch_default_for_uri_future(
                            &uri,
                            gio::AppLaunchContext::NONE,
                        )
                        .await
                        {
                            this.message(&format!("Can’t open folder. {e}"));
                        }
                    });
                }
            ));
            mount_row.append(&open);
        }
        if let Some(path) = v.mounts.first() {
            let usage = label("Checking space…", "a5os-muted");
            body.append(&usage);
            let meter = gtk::ProgressBar::new();
            meter.set_margin_top(4);
            meter.add_css_class(&format!("meter{}", index % COLORS.len()));
            meter.set_visible(false);
            body.append(&meter);
            queries.push(Usage {
                file: gio::File::for_path(path),
                label: usage,
                meter,
            });
        }
        if let Some(action) = &v.action {
            let button = self.button(action);
            button.set_margin_top(6);
            button.set_halign(Align::Start);
            body.append(&button);
        }
        row.append(&body);
        row
    }

    pub fn cancel_usage(&self) {
        if let Some(job) = self.usage.take() {
            job.abort();
        }
    }

    pub fn show(self: &Rc<Self>, d: &Drive) {
        self.cancel_usage();
        let mut queries = vec![];
        let page = gtk::Box::new(Vertical, 12);
        page.add_css_class("a5os-page");
        let top = gtk::Box::new(Horizontal, 12);
        let icon = gio::BytesIcon::new(&glib::Bytes::from_static(include_bytes!(
            "../../data/org.a5os.Disks.svg"
        )));
        let hero = gtk::Image::from_gicon(&icon);
        self.split
            .bind_property("collapsed", &hero, "pixel-size")
            .transform_to(|_, narrow: bool| Some(if narrow { 48_i32 } else { 68_i32 }))
            .sync_create()
            .build();
        hero.set_accessible_role(gtk::AccessibleRole::Presentation);

        top.append(&hero);
        let details = gtk::Box::new(Vertical, 0);
        details.set_hexpand(true);
        details.append(&label(&d.name, "a5os-heading"));
        details.append(&label(
            &format!("{}  ·  {}", d.device, d.kind),
            "a5os-muted",
        ));
        if let Some((warning, text)) = &d.health {
            let status = label(text, if *warning { "warning" } else { "success" });
            details.append(&status);
        } else {
            details.append(&label("Health unavailable", "a5os-muted"));
        }
        top.append(&details);
        if let Some(request) = &d.eject {
            top.append(&self.button(request));
        }
        page.append(&top);
        page.append(&map(d));
        let title = label("Volumes", "a5os-section");
        title.set_margin_top(4);
        page.append(&title);
        let volumes = gtk::Box::new(Vertical, 0);
        volumes.add_css_class("a5os-card");
        volumes.add_css_class("volumes");
        for (index, v) in d.volumes.iter().enumerate() {
            if index > 0 {
                volumes.append(&gtk::Separator::new(Horizontal));
            }
            volumes.append(&self.volume(index, v, &mut queries));
        }
        if d.volumes.is_empty() {
            volumes.append(&a5os_ui::empty_state(
                "drive-harddisk-symbolic",
                "No volumes",
                "This disk has no visible partitions.",
            ));
        }
        page.append(&volumes);
        let clamp = adw::Clamp::builder()
            .tightening_threshold(680)
            .maximum_size(850)
            .child(&page)
            .build();
        self.page.set_child(Some(&clamp));
        self.page.vadjustment().set_value(0.);
        // Show the map immediately. Probe mounted filesystems one at a time
        // and drop outstanding GIO work whenever the selection changes.
        if !queries.is_empty() {
            self.usage
                .replace(Some(glib::spawn_future_local(async move {
                    for Usage { file, label, meter } in queries {
                        if let Some((total, free)) = space(file).await
                            && total > 0
                            && free <= total
                        {
                            label.set_label(&format!(
                                "{} used  ·  {} free",
                                bytes(total - free),
                                bytes(free)
                            ));
                            meter.set_fraction((total - free) as f64 / total as f64);
                            meter.set_visible(true);
                        } else {
                            label.set_label("Space unavailable");
                        }
                    }
                })));
        }
    }
}

struct Usage {
    file: gio::File,
    label: gtk::Label,
    meter: gtk::ProgressBar,
}

#[cfg(not(test))]
async fn space(file: gio::File) -> Option<(u64, u64)> {
    let info = file
        .query_filesystem_info_future("filesystem::size,filesystem::free", glib::Priority::DEFAULT)
        .await
        .ok()?;
    if !info.has_attribute("filesystem::free") {
        return None;
    }
    Some((
        info.attribute_uint64("filesystem::size"),
        info.attribute_uint64("filesystem::free"),
    ))
}

#[cfg(test)]
async fn space(file: gio::File) -> Option<(u64, u64)> {
    match file.path()?.to_str()? {
        "/" => Some((640_000_000_000, 248_000_000_000)),
        "/mnt/projects" => Some((359_000_000_000, 290_000_000_000)),
        "/media/studio" => Some((500_000_000_000, 312_000_000_000)),
        _ => None,
    }
}
