use crate::widgets::*;
use adw::prelude::*;
use gtk::glib;
use std::{fs, path::Path};

pub fn connections(page: &adw::PreferencesPage) {
    let network = group(page, "Network");
    panel(&network, "Wi-Fi", &["wifi"]);
    panel(&network, "Wired Networks and VPN", &["network"]);
    panel(&network, "Mobile Broadband", &["wwan"]);
    let nearby = group(page, "Devices and Sharing");
    panel(&nearby, "Bluetooth", &["bluetooth"]);
    panel(&nearby, "Sharing", &["sharing"]);
}

pub fn hardware(page: &adw::PreferencesPage) {
    let devices = group(page, "Displays and Sound");
    panel(&devices, "Displays", &["display"]);
    panel(&devices, "Color Profiles", &["color"]);
    panel(&devices, "Sound", &["sound"]);
    let input = group(page, "Input and Output");
    panel(&input, "Keyboard", &["keyboard"]);
    panel(&input, "Mouse and Touchpad", &["mouse"]);
    panel(&input, "Graphics Tablets", &["wacom"]);
    panel(&input, "Printers", &["printers"]);
    let power = group(page, "Power");
    if let Some(prefs) = settings(
        &power,
        "org.gnome.desktop.interface",
        &["show-battery-percentage"],
    ) {
        switch(
            &power,
            &prefs,
            "show-battery-percentage",
            "Battery Percentage",
            "Show the charge level beside the battery icon",
        );
    }
    panel(&power, "Power and Sleep", &["power"]);
}

pub fn privacy(page: &adw::PreferencesPage) {
    let alerts = group(page, "Notifications");
    if let Some(prefs) = settings(
        &alerts,
        "org.gnome.desktop.notifications",
        &["show-banners", "show-in-lock-screen"],
    ) {
        switch(
            &alerts,
            &prefs,
            "show-banners",
            "Notification Banners",
            "Show a banner when a notification arrives",
        );
        switch(
            &alerts,
            &prefs,
            "show-in-lock-screen",
            "Lock Screen Notifications",
            "Show notifications when the screen is locked",
        );
    }
    panel(&alerts, "Per-App Notifications", &["notifications"]);
    let apps = group(page, "Applications");
    panel(&apps, "Apps and Permissions", &["applications"]);
    panel(&apps, "Search Providers", &["search"]);
    panel(&apps, "Privacy and Security", &["privacy"]);
    panel(&apps, "Wellbeing", &["wellbeing"]);
}

pub fn system(page: &adw::PreferencesPage) {
    let people = group(page, "Accounts");
    panel(&people, "Users", &["system", "users"]);
    panel(&people, "Online Accounts", &["online-accounts"]);
    let clock = group(page, "Clock");
    if let Some(prefs) = settings(
        &clock,
        "org.gnome.desktop.interface",
        &[
            "clock-show-weekday",
            "clock-show-date",
            "clock-show-seconds",
        ],
    ) {
        switch(&clock, &prefs, "clock-show-weekday", "Show Weekday", "");
        switch(&clock, &prefs, "clock-show-date", "Show Date", "");
        switch(&clock, &prefs, "clock-show-seconds", "Show Seconds", "");
    }
    panel(&clock, "Date and Time", &["system", "datetime"]);
    let options = group(page, "Language and Access");
    panel(&options, "Region and Language", &["system", "region"]);
    panel(&options, "Accessibility", &["universal-access"]);
}

fn channel(source: &str) -> &'static str {
    // Report only a recognized suite. Source URIs can contain private information.
    let mut suites = source
        .lines()
        .filter_map(|line| line.strip_prefix("Suites:"))
        .map(str::trim);
    match (suites.next(), suites.next()) {
        (Some("stonking-stable"), None) => "Stable",
        (Some("stonking-testing"), None) => "Testing",
        _ => "Custom configuration",
    }
}

pub fn updates(page: &adw::PreferencesPage) {
    let updates = group(page, "Software Updates");
    updates.set_description(Some("Review updates from your configured Ubuntu and A5OS package sources before installing them."));
    launch(
        &updates,
        "Software Updater",
        "Check for updates in Ubuntu Software Updater",
        "/usr/bin/update-manager",
        &[],
    );
    let sources = group(page, "A5OS Packages");
    let suite = match fs::read_to_string("/etc/apt/sources.list.d/a5os.sources") {
        Ok(source) => channel(&source),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "No managed source file found",
        Err(_) => "Could not read the managed source file",
    };
    info(&sources, "Configured APT Suite", suite);
    info(
        &sources,
        "Source Installations",
        "In your A5OS checkout, run ./a5os updates to preview changes using cached APT indexes.",
    );
}

pub fn developer(page: &adw::PreferencesPage) {
    let tools = group(page, "Development Tools");
    tools.set_description(Some("Programs found in the system binary directory"));
    for (title, names) in [
        (
            "Compilers and Runtimes",
            &["rustc", "cargo", "clang", "go", "node", "python3"][..],
        ),
        (
            "Terminal and Utilities",
            &["ghostty", "git", "podman", "sculta"][..],
        ),
    ] {
        let installed = names
            .iter()
            .filter(|name| Path::new("/usr/bin").join(name).is_file())
            .copied()
            .collect::<Vec<_>>();
        info(
            &tools,
            title,
            &if installed.is_empty() {
                "None detected".to_string()
            } else {
                installed.join("  ·  ")
            },
        );
    }
    let agents = group(page, "Agent Workspaces");
    agents.set_description(Some(
        "Run these commands in a terminal. Workspaces share your file permissions.",
    ));
    for (title, command) in [
        ("Check workstation health", "agent-doctor"),
        ("Start a separate checkout", "agent-worktree NAME"),
        ("Limit a build’s resource use", "agent-job COMMAND"),
        ("List running workspaces", "agent-list"),
        (
            "Read the local guide",
            "less /usr/share/doc/a5os-desktop/agents.md",
        ),
    ] {
        let row = info(&agents, title, command);
        let copy = a5os_ui::button("edit-copy-symbolic", "Copy command");
        copy.set_valign(gtk::Align::Center);
        copy.add_css_class("flat");
        copy.connect_clicked(move |button| button.clipboard().set_text(command));
        row.add_suffix(&copy);
    }
}

fn field(text: &str, name: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(k, _)| k.trim() == name)
        .map(|(_, v)| v.trim().to_owned())
}

pub fn about(page: &adw::PreferencesPage) {
    let identity = group(page, "");
    let brand = gtk::Label::builder()
        .use_markup(true)
        .label("<b>A<span foreground=\"#f47745\">5</span>OS</b>")
        .css_classes(["title-1"])
        .margin_top(18)
        .build();
    identity.add(&brand);
    identity.add(
        &gtk::Label::builder()
            .label("Horizon")
            .css_classes(["dim-label"])
            .margin_bottom(8)
            .build(),
    );
    let software = group(page, "Software");
    info(&software, "Operating System", "A5OS Horizon");
    if let Some(base) = glib::os_info("PRETTY_NAME") {
        info(&software, "Ubuntu Base", &base);
    }
    if let Ok(kernel) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        info(&software, "Linux Kernel", kernel.trim());
    }
    let device = group(page, "Hardware");
    info(&device, "Architecture", std::env::consts::ARCH);
    if let Some(cpu) = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| field(&s, "model name"))
    {
        info(
            &device,
            "Processor",
            &format!("{cpu} × {}", glib::num_processors()),
        );
    }
    if let Some(kib) = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| field(&s, "MemTotal"))
        .and_then(|s| s.strip_suffix(" kB")?.parse::<u64>().ok())
    {
        info(
            &device,
            "Usable Memory",
            &format!("{:.1} GiB", kib as f64 / 1048576.),
        );
    }
    panel(&device, "System Details", &["system", "about"]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_only_recognized_suites() {
        assert_eq!(channel("Types: deb\nSuites: stonking-testing\n"), "Testing");
        assert_eq!(channel("Suites: stonking-stable  "), "Stable");
        for input in [
            "",
            "# Suites: stonking-stable",
            "Suites: stonking-stable-extra",
            "Suites: stonking-testing\nSuites: other",
        ] {
            assert_eq!(channel(input), "Custom configuration");
        }
    }

    #[test]
    fn parse_proc_fields_by_exact_name() {
        assert_eq!(
            field("model : 1\nmodel name\t: Sample CPU\n", "model name").as_deref(),
            Some("Sample CPU")
        );
        assert_eq!(field("MemFree: 42 kB", "MemTotal"), None);
    }
}
