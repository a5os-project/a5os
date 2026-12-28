//! Ubuntu's libadwaita 1.10 loads its base stylesheet more than once while
//! setting up the display. Load that same installed sheet once, after GTK
//! knows the preferred color scheme, contrast and motion settings.
use adw::prelude::*;
use gtk::{gdk, gio, pango};

const SHEET: &str = "/org/gnome/Adwaita/styles/gtk.css";

/// Called at single-threaded startup, before GTK, application registration
/// or any workers. Leave explicit theme choices and other runtimes alone.
pub fn prepare() -> bool {
    // SAFETY: libadwaita version getters return constants and require no display.
    let version = unsafe {
        (
            adw::ffi::adw_get_major_version(),
            adw::ffi::adw_get_minor_version(),
        )
    };
    if std::env::var_os("GTK_THEME").is_some()
        || version != (1, 10)
        || gio::resources_get_info(SHEET, gio::ResourceLookupFlags::NONE).is_err()
        || gio::resources_get_info(
            "/org/gnome/Adwaita/styles/default-dark-yaru-default.css",
            gio::ResourceLookupFlags::NONE,
        )
        .is_err()
    {
        return false;
    }
    // SAFETY: main calls this before starting threads. Empty is GTK's
    // built-in base for apps which supply their own theme provider.
    unsafe { std::env::set_var("GTK_THEME", "Empty") };
    true
}

pub fn install() {
    let display = gdk::Display::default().unwrap();
    let settings = gtk::Settings::for_display(&display);
    let provider = gtk::CssProvider::new();
    for key in ["color-scheme", "contrast", "reduced-motion"] {
        settings
            .bind_property(
                &format!("gtk-interface-{key}"),
                &provider,
                &format!("prefers-{key}"),
            )
            .sync_create()
            .build();
    }
    provider.load_from_resource(SHEET);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_THEME,
    );
    let style = adw::StyleManager::for_display(&display);
    let preferences = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &display,
        &preferences,
        gtk::STYLE_PROVIDER_PRIORITY_THEME,
    );
    let refresh = move |style: &adw::StyleManager| {
        let accent = style.accent_color_rgba();
        let mut css = format!(
            "@define-color accent_bg_color {accent}; @define-color accent_fg_color white; :root {{"
        );
        for key in ["document", "monospace"] {
            let font = pango::FontDescription::from_string(
                &style.property::<String>(&format!("{key}-font-name")),
            );
            if let Some(family) = font.family() {
                let family = family
                    .replace(['\n', '\r'], " ")
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"");
                css.push_str(&format!("--{key}-font-family: \"{family}\";"));
            }
            if font.size() > 0 {
                let size = f64::from(font.size()) / f64::from(pango::SCALE);
                let unit = if font.is_size_absolute() { "px" } else { "pt" };
                css.push_str(&format!("--{key}-font-size: {size}{unit};"));
            }
        }
        css.push('}');
        preferences.load_from_string(&css);
    };
    refresh(&style);
    style.connect_notify_local(None, move |style, property| {
        if matches!(
            property.name(),
            "accent-color-rgba" | "document-font-name" | "monospace-font-name"
        ) {
            refresh(style);
        }
    });
}
