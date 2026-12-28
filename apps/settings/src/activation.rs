//! GNOME Shell uses both the control-center command and the launch-panel
//! application action. Keep one window and route both to the same section.
use super::SECTIONS;
use adw::prelude::*;
use gtk::{gio, glib};

pub fn section(panel: &str, detail: Option<&str>) -> usize {
    let name = match (panel, detail) {
        ("system", Some("about")) | ("about" | "ubuntu-certified", _) => "About",
        ("wallpaper" | "background" | "appearance", _) => "Appearance",
        ("ubuntu" | "dock", _) => "Dock",
        ("multitasking" | "workspaces", _) => "Workspaces",
        ("keyboard" | "shortcuts", _) => "Shortcuts",
        ("vpn" | "network-profiles", _) | ("network", Some("vpn")) => "VPN & Networks",
        ("wifi" | "wwan" | "network" | "connections" | "sharing", _) => "Connections",
        ("bluetooth", _) => "Bluetooth",
        ("display" | "displays", _) => "Displays",
        ("color", _) => "Color",
        ("printers", _) => "Printers",
        ("users", _) | ("system", Some("users")) => "Users",
        ("region", _) | ("system", Some("region")) => "Language & Region",
        ("sound" | "mouse" | "wacom" | "power" | "hardware", _) => "Hardware",
        ("applications" | "default-apps", _) => "Default Apps",
        ("notifications" | "privacy" | "search" | "wellbeing", _) => "Privacy",
        ("datetime" | "system" | "online-accounts" | "universal-access", _) => "System",
        ("updates", _) => "Updates",
        ("developer", _) => "Developer",
        _ => "Appearance",
    };
    SECTIONS
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_default()
}

pub fn compatibility(app: &adw::Application) {
    let alias = gio::Application::new(
        Some("org.gnome.Settings"),
        gio::ApplicationFlags::IS_SERVICE,
    );
    alias.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_| app.activate()
    ));
    let launch =
        gio::SimpleAction::new("launch-panel", Some(glib::VariantTy::new("(sav)").unwrap()));
    launch.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, arg| {
            if let Some((panel, args)) = arg.and_then(|a| a.get::<(String, Vec<glib::Variant>)>()) {
                let detail = args.first().and_then(|v| v.str());
                super::activate(&app, section(&panel, detail));
            }
        }
    ));
    alias.add_action(&launch);
    if let Err(err) = alias.register(gio::Cancellable::NONE) {
        eprintln!("Shell panel activation unavailable: {err}");
    }
    app.set_default();
    app.connect_shutdown(move |_| {
        let _keep_registered = &alias;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_routes() {
        for (panel, detail, name) in [
            ("background", None, "Appearance"),
            ("wallpaper", None, "Appearance"),
            ("updates", None, "Updates"),
            ("system", Some("about"), "About"),
            ("vpn", None, "VPN & Networks"),
            ("network", Some("vpn"), "VPN & Networks"),
            ("display", None, "Displays"),
            ("color", None, "Color"),
            ("printers", None, "Printers"),
            ("region", None, "Language & Region"),
            ("system", Some("users"), "Users"),
            ("bluetooth", None, "Bluetooth"),
            ("wifi", None, "Connections"),
            ("sound", None, "Hardware"),
            ("ubuntu", None, "Dock"),
            ("applications", None, "Default Apps"),
        ] {
            assert_eq!(SECTIONS[section(panel, detail)].name, name);
        }
    }
}
