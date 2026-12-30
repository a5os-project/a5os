//! GTK-only clients share the Settings palette without pulling in libadwaita.
//! The dock and annotation editor always use the shade for a dark surface.
#[path = "../../../harbor/src/folder_icons.rs"]
mod folder_icons;
#[path = "palette.rs"]
mod palette;
use gtk::{gio, prelude::*};

pub fn install() {
    // One provider and subscription per process, including repeated captures.
    thread_local! {
        static ACCENT: Option<gio::Settings> = watch();
    }
    ACCENT.with(|_| ());
}

fn watch() -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?
        .lookup("org.gnome.desktop.interface", true)
        .filter(|schema| schema.has_key("accent-color"))?;
    let prefs = gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None);
    let display = gtk::gdk::Display::default()?;
    folder_icons::install(&display, &prefs);
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION - 1,
    );
    let refresh = move |prefs: &gio::Settings| {
        let name = prefs.string("accent-color");
        let css = palette::ACCENTS
            .iter()
            .find(|(key, _, _)| *key == name)
            .map(|(_, day, dusk)| format!("window {{ --a5os-day: {day}; --a5os-tint: {dusk}; }}"))
            .unwrap_or_default();
        provider.load_from_string(&css);
    };
    refresh(&prefs);
    prefs.connect_changed(Some("accent-color"), move |prefs, _| refresh(prefs));
    Some(prefs)
}
