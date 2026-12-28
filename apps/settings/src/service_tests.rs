use crate::desktop::tests::find;
use adw::prelude::*;
use gtk::{gio, glib};
// Run on the same thread as the other GTK tests. No host service is used.
pub fn service_controls(log: &str) {
    use std::time::{Duration, Instant};
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
    assert_eq!(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap(), address);
    let logged = |message: &str| {
        std::fs::read_to_string(log)
            .unwrap()
            .lines()
            .any(|l| l == message)
    };
    assert!(logged("ready"));
    let window = adw::Window::builder()
        .default_width(680)
        .default_height(720)
        .build();
    let open = |route: &str| {
        let page = adw::PreferencesPage::new();
        (crate::SECTIONS[crate::activation::section(route, None)].populate)(&page);
        window.set_content(Some(&page));
        window.present();
    };
    fn wait<T>(label: &str, mut get: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = get() {
                return value;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Timed out waiting for {label}"
            );
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let click = |label: &str| {
        wait(label, || {
            find(&window, &|button: &gtk::Button| {
                button.is_sensitive() && button.label().as_deref() == Some(label)
            })
        })
        .emit_clicked();
    };
    let check = |action: &str| wait(action, || logged(action).then_some(()));
    let select = |title: &str, index: u32| {
        wait(title, || {
            find(&window, &|row: &adw::ComboRow| {
                row.is_sensitive() && row.title() == title
            })
        })
        .set_selected(index);
    };
    open("keyboard");
    let prefs = gio::Settings::new("org.gnome.desktop.wm.keybindings");
    let action = "switch-to-workspace-1";
    let workspace = wait("shortcut", || {
        find(&window, &|row: &adw::ActionRow| {
            row.title() == "Switch to Workspace 1"
        })
    });
    let respond = |label: &str| {
        let dialog = wait("shortcut dialog", || window.visible_dialog());
        wait(label, || {
            find(&dialog, &|button: &gtk::Button| {
                button.label().as_deref() == Some(label)
            })
        })
        .emit_clicked();
        wait("closed shortcut dialog", || {
            window.visible_dialog().is_none().then_some(())
        });
    };
    ActionRowExt::activate(&workspace);
    respond("Disable");
    assert!(prefs.strv(action).is_empty());
    ActionRowExt::activate(&workspace);
    respond("Reset");
    assert_eq!(prefs.value(action), prefs.default_value(action).unwrap());
    open("display");
    select("Arrangement", 2);
    select("Display Scale", 3);
    click("Apply");
    check("ApplyMonitorsConfig 0,0,2.0 0,900,1.0");
    check("MonitorsChanged");
    wait("restored display state", || {
        find(&window, &|row: &adw::ComboRow| {
            row.title() == "Display Scale" && row.selected() == 2
        })
    });
    open("bluetooth");
    click("Search");
    check("StartDiscovery");
    click("Pair");
    check("Pair");
    check("StopDiscovery");
    open("vpn");
    click("Connect");
    check("ActivateConnection /profile");
    click("Disconnect");
    check("DeactivateConnection /active");
    let expand_profile = |name: &str| {
        let profile = wait(name, || {
            find(&window, &|row: &adw::ExpanderRow| {
                row.is_sensitive() && row.title() == name
            })
        });
        assert!(find(&profile, &|_: &adw::EntryRow| true).is_none());
        profile.set_expanded(true);
        profile
    };
    expand_profile("Studio Wi-Fi");
    select("Metered Connection", 1);
    check("nmcli connection modify path /wifi connection.metered yes");
    let vpn = expand_profile("Office");
    let ipv4 = |entry: &adw::EntryRow| entry.title() == "Additional IPv4 DNS Servers";
    let dns = find(&vpn, &ipv4).unwrap();
    assert!(dns.is_sensitive());
    dns.set_text("192.0.2.1, 192.0.2.2");
    vpn.set_expanded(false);
    vpn.set_expanded(true);
    assert_eq!(dns.text(), "192.0.2.1, 192.0.2.2");
    assert_eq!(find(&vpn, &ipv4).as_ref(), Some(&dns));
    assert!(find(&vpn, &|entry| ipv4(entry) && entry != &dns).is_none());
    dns.emit_by_name::<()>("apply", &[]);
    check("nmcli connection modify path /profile ipv4.dns 192.0.2.1,192.0.2.2");
    open("users");
    let entry = wait("Full Name", || {
        find(&window, &|entry: &adw::EntryRow| {
            entry.is_sensitive() && entry.text() == "Alex"
        })
    });
    entry.set_text("Alex Smith");
    entry.emit_by_name::<()>("apply", &[]);
    check("SetRealName Alex Smith");
    click("Change Role");
    let dialog = wait("role prompt", || window.visible_dialog());
    dialog.force_close();
    wait("dismissed role prompt", || {
        window.visible_dialog().is_none().then_some(())
    });
    assert!(!logged("SetAccountType 1"));
    open("region");
    select("Formats", 2);
    assert_eq!(
        gio::Settings::new("org.gnome.system.locale").string("region"),
        "da_DK.UTF-8"
    );
    select("Language", 0);
    check("SetLanguage da_DK.UTF-8");
    open("color");
    click("Set Default");
    check("MakeProfileDefault /p3");
    let toggle = wait("color management", || {
        find(&window, &|row: &adw::SwitchRow| {
            row.is_sensitive() && row.title() == "Color Management"
        })
    });
    toggle.set_active(false);
    check("SetEnabled False");
    let prompt = wait("permission failure", || window.visible_dialog());
    prompt.force_close();
    wait("reloaded color state", || {
        find(&window, &|row: &adw::SwitchRow| {
            row.is_sensitive() && row.is_active() && row.title() == "Color Management"
        })
    });
    open("printers");
    click("Set Default");
    check("lpoptions -d Office");
    click("Cancel");
    let prompt = wait("cancel print job prompt", || window.visible_dialog());
    wait("confirm cancellation", || {
        find(&prompt, &|button: &gtk::Button| {
            button.label().as_deref() == Some("Cancel Job")
        })
    })
    .emit_clicked();
    check("cancel Office-13");
    open("updates");
    let status = |text: &str| {
        wait(text, || {
            find(&window, &|label: &gtk::Label| {
                label.text() == text && label.is_visible()
            })
        })
    };
    status("Software Updates");
    assert!(!logged("RefreshCache"));
    click("Check for Updates");
    check("RefreshCache");
    status("3 Updates Available");
    let security = find(&window, &|row: &adw::ExpanderRow| {
        row.title() == "libssl3t64"
    })
    .unwrap();
    assert_eq!(
        security.subtitle(),
        "Security update  ·  3.6.1-2ubuntu1 → 3.6.1-2ubuntu2"
    );
    let files = find(&window, &|row: &adw::ExpanderRow| {
        row.title() == "a5os-harbor"
    })
    .unwrap();
    files.set_expanded(true);
    assert!(
        find(&files, &|row: &adw::ActionRow| row.title()
            == "Files & archive manager")
        .is_some()
    );
    click("Install Updates");
    respond("Cancel");
    assert!(!logged("UpdatePackages"));
    let install = || {
        click("Install Updates");
        respond("Install");
    };
    install();
    check("UpdatePackages");
    open("about");
    open("updates");
    status("Downloading packages and metadata…");
    wait("live transaction", || {
        find(&window, &|bar: &gtk::ProgressBar| {
            bar.is_visible() && bar.fraction() == 0.42
        })
    });
    click("Cancel");
    check("Cancel transaction");
    status("Update Cancelled");
    click("Check for Updates");
    install();
    status("Authorization was denied. Check again to retry.");
    click("Check for Updates");
    install();
    status("Updates Installed");
    status("Restart Required");
    click("Check for Updates");
    status("You’re Up to Date");
    window.close();
}
