use super::{Interfaces, NM, Path, ROOT, display_name, get, path};
use crate::{services::*, widgets::info};
use adw::prelude::*;
use gtk::{gio, glib};

const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";

pub fn profiles(page: &adw::PreferencesPage) {
    panel(page, "Saved Connections", load);
}

async fn load(body: gtk::Box, refresh: Refresh) -> Result {
    let service = Service::new(NM).await?;
    let profiles = service
        .list(&format!("{ROOT}/Settings"), SETTINGS, "ListConnections")
        .await?;
    let vpn = section(&body, "VPN");
    let advanced = section(&body, "Network Preferences");
    advanced.set_description(Some(
        "Changes take effect on the next connection. Credentials stay with NetworkManager.",
    ));
    let mut active = std::collections::HashMap::new();
    for object in get::<Vec<Path>>(&service.properties(ROOT, NM).await?, "ActiveConnections") {
        if let Ok(properties) = service.properties(&object, ACTIVE).await
            && let Some(connection) = properties.get("Connection").and_then(|v| v.get::<Path>())
        {
            active.insert(connection, (object, get::<u32>(&properties, "State")));
        }
    }
    let mut vpn_count = 0;
    let mut count = 0;
    let mut failed = 0;
    for object in profiles {
        if body.parent().is_none() {
            return Ok(());
        }
        // Never call GetSecrets or send a whole settings dictionary back.
        let Some((settings,)) = service
            .call(&object, PROFILE, "GetSettings", None)
            .await
            .ok()
            .and_then(|v| v.get::<(Interfaces,)>())
        else {
            failed += 1;
            continue;
        };
        let Some(connection) = settings.get("connection") else {
            continue;
        };
        let kind = get::<String>(connection, "type");
        let title = display_name(&get::<String>(connection, "id"));
        let tunnel = matches!(&*kind, "vpn" | "wireguard");
        if tunnel {
            vpn_count += 1;
            let current = active.get(&object).cloned();
            let status = match current.as_ref().map(|(_, s)| s) {
                Some(1) => "Connecting…",
                Some(2) => "Connected",
                Some(3) => "Disconnecting…",
                _ => "Disconnected",
            };
            let row = info(
                &vpn,
                &title,
                &format!(
                    "{} · {status}",
                    if kind == "vpn" { "VPN" } else { "WireGuard" }
                ),
            );
            row.add_prefix(&gtk::Image::from_icon_name("network-vpn-symbolic"));
            // ActivateConnection returns before authentication completes.
            // Observe the active connection until the panel is replaced.
            if let Some((id, _)) = &current {
                let subscription = service.connection().subscribe_to_signal(
                    Some(NM),
                    Some(ACTIVE),
                    Some("StateChanged"),
                    Some(id),
                    None,
                    gio::DBusSignalFlags::NONE,
                    glib::clone!(
                        #[strong]
                        refresh,
                        move |_| refresh.reload()
                    ),
                );
                row.connect_destroy(move |_| {
                    let _keep_alive = &subscription;
                });
            }
            let bus = service.clone();
            let profile = object.clone();
            refresh.action(
                &row,
                if current.is_some() {
                    "Disconnect"
                } else {
                    "Connect"
                },
                move || {
                    let bus = bus.clone();
                    let (method, args) = if let Some((ref object, _)) = current {
                        ("DeactivateConnection", (object,).to_variant())
                    } else {
                        (
                            "ActivateConnection",
                            (&profile, path("/"), path("/")).to_variant(),
                        )
                    };
                    async move {
                        bus.call(ROOT, NM, method, Some(args)).await?;
                        Ok(())
                    }
                },
            );
        }
        let label = match &*kind {
            "802-11-wireless" => "Wi-Fi",
            "802-3-ethernet" => "Ethernet",
            "vpn" => "VPN",
            "wireguard" => "WireGuard",
            _ => continue,
        };
        count += 1;
        let expander = adw::ExpanderRow::builder()
            .title(&title)
            .subtitle(label)
            .use_markup(false)
            .build();
        advanced.add(&expander);
        if connection.get("read-only").and_then(|v| v.get::<bool>()) == Some(true)
            || glib::find_program_in_path("nmcli").is_none()
        {
            expander.set_subtitle("Read-only profile");
            expander.set_enable_expansion(false);
            continue;
        }
        if !tunnel {
            toggle(
                &expander,
                &refresh,
                &object,
                "Connect Automatically",
                "connection.autoconnect",
                connection
                    .get("autoconnect")
                    .and_then(|v| v.get())
                    .unwrap_or(true),
            );
            let metered = get::<u32>(connection, "metered");
            let row = adw::ComboRow::builder()
                .title("Metered Connection")
                .model(&gtk::StringList::new(&["Automatic", "Yes", "No"]))
                .selected(metered.min(2))
                .build();
            let id = object.clone();
            let reload = refresh.clone();
            row.connect_selected_notify(move |row| {
                let value = ["unknown", "yes", "no"][row.selected() as usize];
                reload.run(modify(id.clone(), "connection.metered", value));
            });
            expander.add_row(&row);
        }
        for (ip, key, title) in [
            (
                "ipv4",
                "ipv4.never-default",
                "Never Use as Default IPv4 Route",
            ),
            (
                "ipv6",
                "ipv6.never-default",
                "Never Use as Default IPv6 Route",
            ),
        ] {
            if let Some(props) = settings.get(ip)
                && !matches!(&*get::<String>(props, "method"), "disabled" | "ignore")
            {
                toggle(
                    &expander,
                    &refresh,
                    &object,
                    title,
                    key,
                    get(props, "never-default"),
                );
                // Do not replace legacy or DNS-over-TLS settings with a lossy edit.
                if (props.contains_key("dns-data") || !props.contains_key("dns"))
                    && let Some(servers) = props
                        .get("dns-data")
                        .map_or(Some(Vec::new()), |v| v.get::<Vec<String>>())
                    && dns_list(ip, &servers.join(", ")).is_ok()
                {
                    let entry = adw::EntryRow::builder()
                        .title(if ip == "ipv4" {
                            "Additional IPv4 DNS Servers"
                        } else {
                            "Additional IPv6 DNS Servers"
                        })
                        .text(servers.join(", "))
                        .show_apply_button(true)
                        .build();
                    let reload = refresh.clone();
                    let id = object.clone();
                    entry.connect_apply(move |entry| {
                        let servers = dns_list(ip, &entry.text());
                        let profile = id.clone();
                        reload.run(async move {
                            let key = if ip == "ipv4" { "ipv4.dns" } else { "ipv6.dns" };
                            modify(profile, key, &servers?).await
                        });
                    });
                    expander.add_row(&entry);
                }
            }
        }
    }
    if vpn_count == 0 {
        info(
            &vpn,
            "No saved VPNs",
            "NetworkManager VPN and WireGuard profiles appear here.",
        );
    }
    if count == 0 {
        info(
            &advanced,
            "No editable profiles",
            "Connect to a network to save a profile.",
        );
    }
    if failed > 0 {
        info(
            &advanced,
            "Some profiles are unavailable",
            "Refresh to try again.",
        );
    }
    Ok(())
}

fn toggle(
    parent: &adw::ExpanderRow,
    refresh: &Refresh,
    id: &Path,
    title: &str,
    key: &'static str,
    on: bool,
) {
    let row = adw::SwitchRow::builder().title(title).active(on).build();
    let reload = refresh.clone();
    let id = id.clone();
    row.connect_active_notify(move |row| {
        reload.run(modify(
            id.clone(),
            key,
            if row.is_active() { "yes" } else { "no" },
        ))
    });
    parent.add_row(&row);
}

async fn modify(id: Path, key: &str, value: &str) -> Result {
    // nmcli edits only the chosen property, preserving agent-owned secrets.
    command(&["nmcli", "connection", "modify", "path", &id, key, value]).await?;
    Ok(())
}

fn dns_list(ip: &str, text: &str) -> Result<String> {
    let mut list = Vec::new();
    if !text.trim().is_empty() {
        for value in text.split(',') {
            let Ok(addr) = value.trim().parse::<std::net::IpAddr>() else {
                return Err(unavailable("Enter IP addresses separated by commas."));
            };
            if addr.is_ipv4() != (ip == "ipv4") {
                return Err(unavailable("Use the matching IPv4 or IPv6 field."));
            }
            list.push(addr.to_string());
        }
    }
    Ok(list.join(","))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dns_inputs_are_family_specific() {
        use super::dns_list;
        assert_eq!(
            dns_list("ipv4", "192.0.2.1, 192.0.2.2").unwrap(),
            "192.0.2.1,192.0.2.2"
        );
        assert!(dns_list("ipv6", "2001:db8::1").is_ok());
        assert!(dns_list("ipv6", "192.0.2.1").is_err());
        assert!(dns_list("ipv4", "192.0.2.1#resolver").is_err());
        assert!(dns_list("ipv4", "192.0.2.1,").is_err());
        assert_eq!(dns_list("ipv4", "").unwrap(), "");
    }
}
