mod accounts;
mod activation;
mod connections;
mod desktop;
mod handlers;
mod hardware;
mod peripherals;
#[cfg(test)]
mod service_tests;
mod services;
mod system;
mod widgets;

use adw::prelude::*;
use gtk::{gio, glib};

struct Section {
    name: &'static str,
    icon: &'static str,
    keywords: &'static str,
    populate: fn(&adw::PreferencesPage),
}

impl Section {
    fn matches(&self, query: &str) -> bool {
        let terms = format!("{} {}", self.name, self.keywords).to_lowercase();
        query
            .split_whitespace()
            .all(|word| terms.contains(&word.to_lowercase()))
    }
}

const SECTIONS: &[Section] = &[
    Section {
        name: "Appearance",
        icon: "preferences-desktop-appearance-symbolic",
        keywords: "light dark style accent color theme wallpaper background horizon ascent beacon day dusk animation top bar desktop controls control center calendar notifications overview switcher system overlays power menu edge snapping tiling",
        populate: desktop::appearance,
    },
    Section {
        name: "Dock",
        icon: "view-grid-symbolic",
        keywords: "desktop position edge left top right bottom size icons opacity autohide auto-hide smart hide favorites pins",
        populate: desktop::dock,
    },
    Section {
        name: "Workspaces",
        icon: "preferences-desktop-multitasking-symbolic",
        keywords: "desktops dynamic fixed multitasking monitors window tiling gaps gap size center switcher",
        populate: desktop::workspaces,
    },
    Section {
        name: "Shortcuts",
        icon: "preferences-desktop-keyboard-shortcuts-symbolic",
        keywords: "keyboard bindings hotkeys keys terminal ghostty super f12 lumen screenshot screen capture workspace tiling layout resize gaps lock screen",
        populate: desktop::shortcuts,
    },
    Section {
        name: "Connections",
        icon: "preferences-system-network-symbolic",
        keywords: "network wi-fi wifi wireless wired ethernet password",
        populate: connections::connections,
    },
    Section {
        name: "Bluetooth",
        icon: "bluetooth-symbolic",
        keywords: "paired devices pair discover headphones headset keyboard mouse",
        populate: connections::bluetooth_devices,
    },
    Section {
        name: "VPN & Networks",
        icon: "network-vpn-symbolic",
        keywords: "saved connections advanced network profiles dns metered routes wireguard ipv4 ipv6",
        populate: connections::profiles::profiles,
    },
    Section {
        name: "Displays",
        icon: "video-display-symbolic",
        keywords: "screen scale monitor resolution placement primary layout",
        populate: hardware::displays,
    },
    Section {
        name: "Hardware",
        icon: "preferences-system-devices-symbolic",
        keywords: "screen text size sound audio volume microphone keyboard mouse touchpad power battery percentage night light",
        populate: hardware::hardware,
    },
    Section {
        name: "Printers",
        icon: "printer-symbolic",
        keywords: "cups print queue jobs cancel",
        populate: peripherals::printers,
    },
    Section {
        name: "Color",
        icon: "preferences-color-symbolic",
        keywords: "icc profile calibration colord display printer",
        populate: peripherals::color,
    },
    Section {
        name: "Default Apps",
        icon: "application-x-executable-symbolic",
        keywords: "applications files open with default email music photo pdf text video archive",
        populate: handlers::defaults,
    },
    Section {
        name: "Privacy",
        icon: "preferences-system-privacy-symbolic",
        keywords: "permissions notifications banners security lock location history camera microphone",
        populate: system::privacy,
    },
    Section {
        name: "Users",
        icon: "system-users-symbolic",
        keywords: "user accounts local role administrator password name",
        populate: accounts::users,
    },
    Section {
        name: "Language & Region",
        icon: "preferences-desktop-locale-symbolic",
        keywords: "language region formats numbers dates locale",
        populate: accounts::region,
    },
    Section {
        name: "System",
        icon: "preferences-system-symbolic",
        keywords: "password users online accounts date time clock seconds weekday accessibility contrast screen reader",
        populate: system::system,
    },
    Section {
        name: "Updates",
        icon: "software-update-available-symbolic",
        keywords: "software packages apt channels stable testing",
        populate: system::updates,
    },
    Section {
        name: "Developer",
        icon: "utilities-terminal-symbolic",
        keywords: "development tools agents worktree terminal podman containers rust cargo",
        populate: system::developer,
    },
    Section {
        name: "About",
        icon: "preferences-system-details-symbolic",
        keywords: "system information A5OS Horizon Ubuntu version kernel processor cpu memory ram architecture",
        populate: system::about,
    },
];

fn display(split: &adw::NavigationSplitView, index: usize) {
    let section = &SECTIONS[index];
    let page = adw::PreferencesPage::new();
    (section.populate)(&page);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    split.set_content(Some(&adw::NavigationPage::new(&view, section.name)));
    split.set_show_content(true);
}

fn activate(app: &adw::Application, index: usize) {
    if let Some(window) = app.active_window() {
        window
            .activate_action("win.section", Some(&(index as u32).to_variant()))
            .ok();
        window.present();
        return;
    }
    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(220.)
        .max_sidebar_width(268.)
        .sidebar_width_fraction(0.27)
        .build();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Settings")
        .icon_name("org.a5os.Settings")
        .default_width(980)
        .default_height(740)
        .width_request(340)
        .height_request(380)
        .content(&split)
        .build();
    a5os_ui::style_window(&window);
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 720sp").unwrap());
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);

    let sidebar = adw::ToolbarView::new();
    sidebar.add_css_class("a5os-sidebar");
    sidebar.add_top_bar(&adw::HeaderBar::new());
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search settings")
        .tooltip_text("Search settings (Ctrl+F)")
        .margin_start(12)
        .margin_end(12)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    sidebar.add_top_bar(&search);
    let list = gtk::ListBox::builder()
        .css_classes(["navigation-sidebar"])
        .build();
    let mut rows = Vec::new();
    for section in SECTIONS {
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        item.append(&gtk::Image::from_icon_name(section.icon));
        item.append(&gtk::Label::new(Some(section.name)));
        let row = gtk::ListBoxRow::builder().child(&item).build();
        list.append(&row);
        rows.push(row);
    }
    list.set_header_func(glib::clone!(
        #[weak]
        search,
        move |row, _| {
            if search.text().trim().is_empty()
                && matches!(
                    SECTIONS[row.index() as usize].name,
                    "Connections" | "Default Apps" | "System"
                )
            {
                row.set_header(Some(&gtk::Separator::new(gtk::Orientation::Horizontal)));
            } else {
                row.set_header(gtk::Widget::NONE);
            }
        }
    ));
    let empty = a5os_ui::empty_state("system-search-symbolic", "No matches", "Try another search");
    empty.set_visible(false);
    let results = gtk::Box::new(gtk::Orientation::Vertical, 12);
    results.append(&list);
    results.append(&empty);
    sidebar.set_content(Some(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&results)
            .build(),
    ));
    split.set_sidebar(Some(&adw::NavigationPage::new(&sidebar, "Settings")));
    list.connect_row_activated(glib::clone!(
        #[weak]
        split,
        #[strong]
        rows,
        move |_, row| {
            if let Some(index) = rows.iter().position(|item| item == row) {
                display(&split, index);
            }
        }
    ));
    search.connect_changed(glib::clone!(
        #[weak]
        list,
        #[strong]
        rows,
        move |entry| {
            let query = entry.text().trim().to_lowercase();
            let mut found = false;
            for (row, section) in rows.iter().zip(SECTIONS) {
                let show = section.matches(&query);
                row.set_visible(show);
                found |= show;
            }
            // Title matches come before keyword hits (e.g. Color before Appearance).
            let rank = rows
                .iter()
                .zip(SECTIONS)
                .enumerate()
                .map(|(i, (row, section))| {
                    (
                        row.clone(),
                        (!section.name.to_lowercase().contains(&query), i),
                    )
                })
                .collect::<std::collections::HashMap<_, _>>();
            list.set_sort_func(move |a, b| rank[a].cmp(&rank[b]).into());
            list.invalidate_headers();
            empty.set_visible(!found);
        }
    ));
    search.connect_activate(glib::clone!(
        #[weak]
        list,
        move |_| {
            if let Some(row) = (0..SECTIONS.len() as i32)
                .filter_map(|i| list.row_at_index(i))
                .find(|row| row.get_visible())
            {
                list.select_row(Some(&row));
                row.activate();
            }
        }
    ));
    search.connect_stop_search(|entry| entry.set_text(""));
    let find = gio::SimpleAction::new("find", None);
    find.connect_activate(glib::clone!(
        #[weak]
        split,
        #[weak]
        search,
        move |_, _| {
            split.set_show_content(false);
            search.grab_focus();
            search.select_region(0, -1);
        }
    ));
    window.add_action(&find);
    app.set_accels_for_action("win.find", &["<Control>f"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    let select = gio::SimpleAction::new("section", Some(glib::VariantTy::UINT32));
    select.connect_activate(glib::clone!(
        #[weak]
        list,
        #[weak]
        search,
        move |_, value| {
            if let Some(i) = value.and_then(|v| v.get::<u32>())
                && let Some(row) = rows.get(i as usize)
            {
                search.set_text("");
                list.select_row(Some(row));
                row.activate();
            }
        }
    ));
    window.add_action(&select);
    list.select_row(list.row_at_index(index as i32).as_ref());
    display(&split, index);
    window.present();
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("org.a5os.Settings")
        .build();
    app.connect_startup(|app| {
        activation::compatibility(app);
        a5os_ui::init();
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
    app.connect_activate(|app| activate(app, 0));
    app.set_flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    app.connect_command_line(|app, command| {
        let args = command.arguments();
        let mut words = args
            .iter()
            .skip(1)
            .filter_map(|s| s.to_str())
            .filter(|s| !s.starts_with('-'));
        let route = words.next().unwrap_or_default();
        activate(app, activation::section(route, words.next()));
        if route == "wallpaper"
            && let Some(window) = app.active_window()
        {
            desktop::wallpaper::editor().present(Some(&window));
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_matches_all_words_across_title_and_keywords() {
        assert!(SECTIONS[1].matches(" TOP  dock "));
        assert!(!SECTIONS[1].matches("dock bluetooth"));
        assert!(SECTIONS.iter().all(|s| s.matches(" ")));
        assert!(SECTIONS[0].matches("Beacon wallpaper"));
        assert!(SECTIONS[0].matches("ascent dusk"));
        assert!(SECTIONS[0].matches("system overlays"));
        assert!(SECTIONS[2].matches("tiling gaps"));
        assert!(SECTIONS[3].matches("resize keys"));
    }
}
