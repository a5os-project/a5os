//! Typed launcher actions. Only the explicit terminal mode accepts shell text.
use crate::{calculate::Answer, files::FileHit};
use gtk::gio;
use std::ffi::OsStr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Copy(Answer),
    File(FileHit),
    Panel(&'static str, &'static str),
    Updates,
    Power(&'static str, &'static str),
    Terminal(String),
    Cancel,
    Save,
    Clip(String),
    Clear,
}

// The panel argument is always a known A5OS Settings route.
pub fn shortcut(query: &str) -> Option<Action> {
    let (label, route) = match query.to_ascii_lowercase().as_str() {
        "update" | "check for updates" => return Some(Action::Updates),
        "restart" | "reboot" => return Some(Action::Power("Restart", "--reboot")),
        "shutdown" | "power off" => return Some(Action::Power("Power Off", "--power-off")),
        "logout" | "log out" => return Some(Action::Power("Log Out", "--logout")),
        "bluetooth" => ("Bluetooth", "bluetooth"),
        "vpn" | "wireguard" => ("VPN & Networks", "vpn"),
        "printer" | "printers" => ("Printers", "printers"),
        "users" | "accounts" => ("Users", "users"),
        "language" | "region" => ("Language & Region", "region"),
        "color" | "colour" => ("Color", "color"),
        "top bar" | "control center" => ("Desktop Controls", "appearance"),
        "network" | "connections" => ("Connections", "network"),
        "wifi" | "wi-fi" => ("Wi-Fi", "wifi"),
        "volume" | "sound" => ("Sound", "sound"),
        "display" | "displays" => ("Displays", "display"),
        "background" | "appearance" | "wallpaper" => ("Appearance", "background"),
        "dock" => ("Dock", "dock"),
        "workspaces" => ("Workspaces", "workspaces"),
        "keyboard" | "shortcuts" => ("Shortcuts", "shortcuts"),
        "default apps" => ("Default Apps", "applications"),
        "privacy" => ("Privacy", "privacy"),
        "power" => ("Power", "power"),
        "system" => ("System", "system"),
        "updates" => ("Updates", "updates"),
        "developer" => ("Developer", "developer"),
        "about" => ("About", "about"),
        _ => return None,
    };
    Some(Action::Panel(label, route))
}

impl Action {
    pub fn presentation(&self) -> (&str, &str, &str) {
        match self {
            Self::Copy(answer) => (
                "accessories-calculator-symbolic",
                &answer.text,
                if answer.css {
                    "1 rem = 16 px"
                } else {
                    "Calculator"
                },
            ),
            Self::File(hit) => ("text-x-generic-symbolic", &hit.name, &hit.folder),
            Self::Panel(label, _) => ("preferences-system-symbolic", label, "Settings"),
            Self::Updates => (
                "software-update-available-symbolic",
                "Check for updates",
                "Software Updater",
            ),
            Self::Power(label, _) => ("system-shutdown-symbolic", label, "GNOME confirmation"),
            Self::Terminal(command) => ("utilities-terminal-symbolic", command, "Terminal"),
            Self::Cancel => ("go-previous-symbolic", "Cancel", "Esc"),
            Self::Save => (
                "list-add-symbolic",
                "Save clipboard text once",
                "This session only",
            ),
            Self::Clip(text) => ("edit-paste-symbolic", text, "Saved text"),
            Self::Clear => (
                "edit-clear-all-symbolic",
                "Clear saved text",
                "This session",
            ),
        }
    }

    pub fn shortcuts(&self, review: bool) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Copy(_) => ("Copy result", Some("Copy equation")),
            Self::File(_) => ("Open", Some("Show in Files")),
            Self::Panel(..) => ("Open Settings", None),
            Self::Updates => ("Check for updates", Some("Update settings")),
            Self::Power(..) if review => ("Ask GNOME to confirm", None),
            Self::Terminal(_) if review => ("Run in Terminal", None),
            Self::Power(..) | Self::Terminal(_) => ("Review", None),
            Self::Cancel => ("Cancel", None),
            Self::Save => ("Save once", None),
            Self::Clip(_) => ("Copy", Some("Remove")),
            Self::Clear => ("Clear all", None),
        }
    }

    // GSubprocess reaps the child without blocking the GTK thread. GNOME
    // retains its own confirmation and application inhibitor handling.
    pub fn launch(&self) -> Result<(), &'static str> {
        let argv: &[&str] = match self {
            Self::Panel(_, route) => &["a5os-settings", route],
            Self::Updates => &["update-manager"],
            Self::Power(_, flag) => &["gnome-session-quit", flag],
            Self::Terminal(text) => &[
                "ghostty",
                "--wait-after-command=true",
                "-e",
                "/bin/sh",
                "-c",
                text,
            ],
            _ => return Err("Unsupported action"),
        };
        let args = argv.iter().map(OsStr::new).collect::<Vec<_>>();
        gio::Subprocess::newv(&args, gio::SubprocessFlags::NONE)
            .map(|_| ())
            .map_err(|_| "Could not start the application. Check that it is installed.")
    }
}
