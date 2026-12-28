mod gpu;
mod graph;
mod metrics;
mod process;
mod table;

use adw::prelude::*;
use gtk::{
    Orientation::{Horizontal, Vertical},
    accessible::Property,
    gdk, gio, glib,
};
use std::time::{Duration, Instant};

fn main() -> glib::ExitCode {
    glib::set_application_name("System Monitor");
    let app = adw::Application::builder()
        .application_id("org.a5os.Monitor")
        .build();
    app.set_accels_for_action("window.close", &["<Ctrl>w", "<Ctrl>q"]);
    app.set_accels_for_action("win.find", &["<Ctrl>f"]);
    app.set_accels_for_action("win.pause", &["<Ctrl>p"]);
    app.connect_startup(|_| {
        a5os_ui::init();
        let style = gtk::CssProvider::new();
        style.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        show(app);
    });
    app.run()
}

fn show(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("System Monitor")
        .default_width(1040)
        .default_height(700)
        .build();
    a5os_ui::style_window(&window);
    window.add_css_class("monitor");
    let style = adw::StyleManager::default();
    let palette = glib::clone!(
        #[weak]
        window,
        move |style: &adw::StyleManager| {
            if style.is_dark() {
                window.add_css_class("dark");
            } else {
                window.remove_css_class("dark");
            }
        }
    );
    palette(&style);
    style.connect_dark_notify(palette);
    let header = a5os_ui::header("System Monitor");
    let pause = gtk::ToggleButton::builder()
        .icon_name("media-playback-pause-symbolic")
        .tooltip_text("Pause Updates (Ctrl+P)")
        .css_classes(["flat", "a5os-icon-button"])
        .build();
    pause.update_property(&[Property::Label("Pause Updates")]);
    let status = gtk::Label::new(Some("Live"));
    status.set_css_classes(&["a5os-muted", "a5os-caption"]);
    header.pack_start(&pause);
    header.pack_start(&status);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    let page = gtk::Box::new(Vertical, 20);
    page.add_css_class("a5os-page");
    let cards = gtk::Box::new(Horizontal, 12);
    cards.set_homogeneous(true);
    cards.set_vexpand(false);
    let graphs = [
        graph::Graph::new("CPU", "cpu", "Total CPU usage across all cores", true),
        graph::Graph::new(
            "Memory",
            "ram",
            "Physical memory in use, excluding available cache",
            true,
        ),
        graph::Graph::new(
            "Disk",
            "disk",
            "Total bytes read and written per second",
            false,
        ),
        graph::Graph::new(
            "Network",
            "network",
            "Total bytes received and sent per second, excluding loopback",
            false,
        ),
        graph::Graph::new(
            "GPU",
            "gpu",
            "Utilization of the busiest supported GPU",
            true,
        ),
    ];
    graphs[4].card.set_visible(false);
    for graph in &graphs {
        cards.append(&graph.card);
    }
    page.append(&cards);
    let table = table::Table::new(&window);
    page.append(&table.view);
    toolbar.set_content(Some(&page));
    window.set_content(Some(&toolbar));

    let find = gio::SimpleAction::new("find", None);
    find.connect_activate(glib::clone!(
        #[weak]
        table,
        move |_, _| {
            table.search.grab_focus();
            table.search.select_region(0, -1);
        }
    ));
    window.add_action(&find);
    let toggle = gio::SimpleAction::new("pause", None);
    toggle.connect_activate(glib::clone!(
        #[weak]
        pause,
        move |_, _| pause.set_active(!pause.is_active())
    ));
    window.add_action(&toggle);
    pause.connect_toggled(move |button| {
        let paused = button.is_active();
        status.set_label(if paused { "Paused" } else { "Live" });
        button.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        let tip = if paused {
            "Resume Updates (Ctrl+P)"
        } else {
            "Pause Updates (Ctrl+P)"
        };
        button.set_tooltip_text(Some(tip));
        button.update_property(&[Property::Label(tip)]);
    });
    window.present();
    let weak = window.downgrade();
    glib::spawn_future_local(async move {
        let mut sampler = metrics::Sampler::default();
        while weak.upgrade().is_some() {
            let start = Instant::now();
            if !pause.is_active() {
                let (next, sample) = gio::spawn_blocking(move || {
                    let sample = sampler.sample();
                    (sampler, sample)
                })
                .await
                .unwrap();
                sampler = next;
                if !pause.is_active() {
                    graphs[4].card.set_visible(sample.readings[4].is_some());
                    for (graph, reading) in graphs.iter().zip(sample.readings) {
                        graph.update(reading);
                    }
                    table.load(sample.groups, sample.count);
                }
            }
            glib::timeout_future(Duration::from_secs(1).saturating_sub(start.elapsed())).await;
        }
    });
}
