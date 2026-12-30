mod accounts;
mod auth;
mod controls;
mod ipc;
#[allow(dead_code)] // The greeter only takes the note. The session compares it.
mod sleeps;
mod ui;

use gtk::{gio, glib, prelude::*};
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use std::process::ExitCode;

// GTK synchronously asks for the AT-SPI bus when the first accessible
// widget is created. Give the service a head start during theme setup.
// GTK still does its own lookup and handles failures in the usual way.
fn prepare_accessibility() {
    if std::env::var_os("GTK_A11Y").is_some() || std::env::var_os("AT_SPI_BUS_ADDRESS").is_some() {
        return;
    }
    drop(gio::spawn_blocking(|| {
        if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
            let _ = bus.call_sync(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                "org.a11y.Bus",
                "GetAddress",
                None,
                None,
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
            );
        }
    }));
}

fn run() -> Result<(), &'static str> {
    let started = std::time::Instant::now();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (preview, users) = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--preview"] => (true, vec!["mira".into()]),
        ["--preview", "--recovery"] => (true, vec!["mira".into()]),
        ["--preview", "--multiple"] => (true, vec!["mira".into(), "leo".into()]),
        ["--greet"] => {
            set_dumpable_behavior(DumpableBehavior::NotDumpable)
                .map_err(|_| "Cannot disable process dumps.")?;
            let users = accounts::Accounts::local()
                .map_err(|_| "Requires the dedicated _greetd account.")?;
            (false, users.names)
        }
        _ => return Err("Usage: a5os-greeter --preview [--multiple | --recovery] | --greet"),
    };
    gtk::init().map_err(|_| "Cannot initialize GTK.")?;
    let display = gtk::gdk::Display::default().ok_or("Missing display.")?;
    if !preview && display.type_().name() != "GdkWaylandDisplay" {
        return Err("The greeter requires Wayland.");
    }
    prepare_accessibility();
    // Check compatibility and request a prompt while GTK prepares the window.
    // Only the worker's live prompt can enable input.
    let (events, incoming) = futures_channel::mpsc::unbounded();
    match users.as_slice() {
        _ if preview => {}
        [only] => auth::begin(only.clone(), events.clone()),
        _ => auth::precheck(events.clone()),
    }
    if !preview {
        // Cage 0.3.1 can crash on shutdown in "last" mode with two outputs.
        // Use extend mode, then choose one head and its fastest refresh
        // rate even when there is just one screen. Recheck new outputs.
        let monitors = display.monitors();
        let arrange = || {
            drop(gio::spawn_blocking(|| {
                controls::display(false, controls::DisplayAction::Initial)
            }));
        };
        arrange();
        monitors.connect_items_changed(move |_, _, _, added| {
            if added > 0 {
                arrange();
            }
        });
    }
    let style = gtk::CssProvider::new();
    style.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let loop_ = glib::MainLoop::new(None, false);
    let window = gtk::Window::builder()
        .title("A5OS")
        .decorated(false)
        .build();
    window.connect_close_request(glib::clone!(
        #[strong]
        loop_,
        move |_| {
            loop_.quit();
            glib::Propagation::Proceed
        }
    ));
    if preview {
        window.connect_map(move |window| {
            if let Some(clock) = window.frame_clock() {
                let first = std::cell::Cell::new(true);
                clock.connect_after_paint(move |_| {
                    if first.replace(false) {
                        println!("Preview first paint: {} ms", started.elapsed().as_millis());
                    }
                });
            }
        });
    }
    window.fullscreen();
    ui::show(
        &window,
        users,
        preview,
        args.last().is_some_and(|s| s == "--recovery"),
        &loop_,
        events,
        incoming,
    );
    window.present();
    loop_.run();
    Ok(())
}

fn main() -> ExitCode {
    if let Err(message) = run() {
        eprintln!("{message}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
