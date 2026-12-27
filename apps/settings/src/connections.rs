//! Native system-bus controls. NetworkManager and the session secret agent
//! handle authentication. Never request, store or log network credentials.
use crate::widgets::{error, group, info};
use adw::prelude::*;
use glib::{Variant, variant::ObjectPath as Path};
use gtk::{gio, glib};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

pub mod profiles;

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const BT_DEVICE: &str = "org.bluez.Device1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";

type Values = HashMap<String, Variant>;
type Interfaces = HashMap<String, Values>;
type Objects = HashMap<Path, Interfaces>;

fn get<T: glib::variant::FromVariant + Default>(values: &Values, key: &str) -> T {
    values.get(key).and_then(Variant::get).unwrap_or_default()
}

fn display_name(name: &str) -> String {
    // Network names may contain arbitrary bytes, including NUL. Keep controls
    // and directional overrides out of GTK labels and accessible names.
    name.chars()
        .map(|c| match c {
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '�',
            c if c.is_control() => '�',
            c => c,
        })
        .collect()
}

fn path(s: &str) -> Path {
    Path::try_from(s).expect("static D-Bus path")
}

#[derive(Clone, PartialEq)]
enum Action {
    Power(Path, bool),
    Scan(Path),
    Ethernet(Path),
    Disconnect(Path),
    Join {
        device: Path,
        ap: Path,
        ssid: Vec<u8>,
        profiles: Rc<Vec<Path>>,
        secure: bool,
    },
    Bluetooth(Path, bool),
    Discover(Path, bool),
    Pair(Path),
}

#[derive(PartialEq)]
struct Row {
    icon: &'static str,
    title: String,
    detail: String,
    label: &'static str,
    action: Option<Action>,
}

fn network(objects: &Objects) -> Vec<Row> {
    let Some(settings) = objects.get(&path(ROOT)).and_then(|i| i.get(NM)) else {
        return vec![];
    };
    let mut rows = vec![];
    let mut devices: Vec<_> = objects
        .iter()
        .filter(|(_, i)| i.contains_key(DEVICE))
        .collect();
    devices.sort_by_key(|(id, _)| *id);
    for (device, interfaces) in &devices {
        let Some(wired) = interfaces.get(WIRED) else {
            continue;
        };
        let properties = &interfaces[DEVICE];
        if !get::<bool>(properties, "Managed") {
            continue;
        }
        let state = get::<u32>(properties, "State");
        let speed = get::<u32>(wired, "Speed");
        let (detail, label, action) = match state {
            100 => (
                if speed > 0 {
                    format!("Connected · {speed} Mb/s")
                } else {
                    "Connected".into()
                },
                "Disconnect",
                Some(Action::Disconnect((*device).clone())),
            ),
            40..100 => (
                "Connecting…".into(),
                "Cancel",
                Some(Action::Disconnect((*device).clone())),
            ),
            30 | 120 if get::<bool>(wired, "Carrier") => (
                "Disconnected".into(),
                "Connect",
                Some(Action::Ethernet((*device).clone())),
            ),
            _ => ("Cable unplugged".into(), "", None),
        };
        rows.push(Row {
            icon: "network-wired-symbolic",
            title: format!("Ethernet · {}", get::<String>(properties, "Interface")),
            detail,
            label,
            action,
        });
    }
    let wireless = devices
        .into_iter()
        .filter(|(_, i)| i.contains_key(WIFI) && get::<bool>(&i[DEVICE], "Managed"))
        .collect::<Vec<_>>();
    if wireless.is_empty() {
        return rows;
    }
    let hardware = get::<bool>(settings, "WirelessHardwareEnabled");
    let enabled = get::<bool>(settings, "WirelessEnabled") && hardware;
    rows.push(Row {
        icon: "network-wireless-symbolic",
        title: "Wi-Fi".into(),
        detail: if hardware { "" } else { "Disabled by hardware" }.into(),
        label: "",
        action: hardware.then(|| Action::Power(path(ROOT), enabled)),
    });
    if !enabled {
        return rows;
    }
    for (device, interfaces) in wireless {
        let radio = &interfaces[WIFI];
        let properties = &interfaces[DEVICE];
        let state = get::<u32>(properties, "State");
        let current = radio
            .get("ActiveAccessPoint")
            .and_then(Variant::get::<Path>);
        let profiles = Rc::new(get::<Vec<Path>>(properties, "AvailableConnections"));
        let mut networks = get::<Vec<Path>>(radio, "AccessPoints")
            .into_iter()
            .filter_map(|ap| {
                let item = objects.get(&ap)?.get(AP)?;
                let ssid = get::<Vec<u8>>(item, "Ssid");
                if ssid.is_empty() {
                    return None;
                }
                let secure = get::<u32>(item, "Flags") & 1 != 0
                    || get::<u32>(item, "WpaFlags") != 0
                    || get::<u32>(item, "RsnFlags") != 0;
                let active = Some(&ap) == current.as_ref();
                Some((active, get::<u8>(item, "Strength"), ssid, secure, ap))
            })
            .collect::<Vec<_>>();
        networks.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        let mut seen = std::collections::HashSet::new();
        for (active, strength, ssid, secure, ap) in networks {
            // Differentiate an open network from a protected one of the same name.
            if !seen.insert((ssid.clone(), secure)) {
                continue;
            }
            let title = display_name(&String::from_utf8_lossy(&ssid));
            let (status, label, action) = if active {
                (
                    if state == 100 {
                        "Connected"
                    } else {
                        "Connecting…"
                    },
                    "Disconnect",
                    Action::Disconnect(device.clone()),
                )
            } else {
                (
                    if secure { "Secured" } else { "Open network" },
                    "Connect",
                    Action::Join {
                        device: device.clone(),
                        ap,
                        ssid,
                        profiles: profiles.clone(),
                        secure,
                    },
                )
            };
            rows.push(Row {
                title,
                detail: format!("{status} · {strength}%"),
                label,
                action: Some(action),
                icon: match strength {
                    80.. => "network-wireless-signal-excellent-symbolic",
                    55.. => "network-wireless-signal-good-symbolic",
                    30.. => "network-wireless-signal-ok-symbolic",
                    _ => "network-wireless-signal-weak-symbolic",
                },
            });
        }
        rows.push(Row {
            title: "Find Networks".into(),
            detail: String::new(),
            icon: "view-refresh-symbolic",
            label: "Scan",
            action: Some(Action::Scan(device.clone())),
        });
    }
    rows
}

fn bluetooth(objects: &Objects, scanning: Option<&Path>) -> Vec<Row> {
    let mut rows = vec![];
    for (id, interfaces) in objects {
        let Some(adapter) = interfaces.get(ADAPTER) else {
            continue;
        };
        let enabled = get::<bool>(adapter, "Powered");
        rows.push(Row {
            icon: "bluetooth-active-symbolic",
            title: "Bluetooth".into(),
            detail: if enabled { "Paired devices" } else { "Off" }.into(),
            label: "",
            action: Some(Action::Power(id.clone(), enabled)),
        });
        if !enabled {
            continue;
        }
        let discovering = scanning == Some(id);
        rows.push(Row {
            icon: "system-search-symbolic",
            title: if discovering {
                "Looking for devices…"
            } else {
                "Pair a New Device"
            }
            .into(),
            detail: if discovering {
                "Select a device below"
            } else {
                "Put the device in pairing mode"
            }
            .into(),
            label: if discovering { "Stop" } else { "Search" },
            action: (scanning.is_none() || discovering)
                .then(|| Action::Discover(id.clone(), discovering)),
        });
        let mut devices = objects
            .iter()
            .filter_map(|(path, i)| {
                let props = i.get(BT_DEVICE)?;
                let paired = get::<bool>(props, "Paired");
                if props.get("Adapter")?.get::<Path>()?.ne(id) || (!paired && !discovering) {
                    return None;
                }
                let connected = get::<bool>(props, "Connected");
                Some(Row {
                    icon: match get::<String>(props, "Icon").as_str() {
                        "input-mouse" => "input-mouse-symbolic",
                        "input-keyboard" => "input-keyboard-symbolic",
                        "audio-headset" | "audio-headphones" => "audio-headphones-symbolic",
                        _ => "bluetooth-symbolic",
                    },
                    title: display_name(&get::<String>(props, "Alias")),
                    detail: if !paired {
                        display_name(&get::<String>(props, "Address"))
                    } else if connected {
                        "Connected".into()
                    } else {
                        "Paired".into()
                    },
                    label: if !paired {
                        "Pair"
                    } else if connected {
                        "Disconnect"
                    } else {
                        "Connect"
                    },
                    action: Some(if paired {
                        Action::Bluetooth(path.clone(), connected)
                    } else {
                        Action::Pair(path.clone())
                    }),
                })
            })
            .collect::<Vec<_>>();
        devices.sort_by(|a, b| a.title.cmp(&b.title));

        rows.extend(devices);
    }
    rows
}

struct Panel {
    service: &'static str,
    bus: gio::DBusConnection,
    group: adw::PreferencesGroup,
    shown: RefCell<Vec<(Row, adw::ActionRow)>>,
    changing: Cell<bool>,
    scanning: RefCell<Option<Path>>,
    scan_timer: RefCell<Option<glib::SourceId>>,
    generation: Cell<u64>,
    queued: Cell<bool>,
    subscription: RefCell<Option<gio::SignalSubscription>>,
}

impl Panel {
    async fn call(
        &self,
        object: &str,
        interface: &str,
        method: &str,
        args: Option<Variant>,
    ) -> Result<Variant, glib::Error> {
        self.bus
            .call_future(
                Some(self.service),
                object,
                interface,
                method,
                args.as_ref(),
                None,
                gio::DBusCallFlags::NONE,
                if method == "Pair" { 120000 } else { 15000 },
            )
            .await
    }

    fn stop_scan(&self) {
        if let Some(timer) = self.scan_timer.take() {
            timer.remove();
        }
        if let Some(path) = self.scanning.take() {
            let stop = self.bus.call_future(
                Some(BLUEZ),
                &path,
                ADAPTER,
                "StopDiscovery",
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                5000,
            );
            glib::spawn_future_local(async move {
                let _ = stop.await;
            });
        }
    }

    async fn apply(self: &Rc<Self>, action: Action) -> Result<(), glib::Error> {
        match action {
            Action::Discover(adapter, stop) => {
                if stop {
                    self.stop_scan();
                } else {
                    self.call(&adapter, ADAPTER, "StartDiscovery", None).await?;
                    self.scanning.replace(Some(adapter));
                    if !self.group.is_mapped() {
                        self.stop_scan();
                        return Ok(());
                    }
                    let weak = Rc::downgrade(self);
                    self.scan_timer.replace(Some(glib::timeout_add_local_once(
                        Duration::from_secs(30),
                        move || {
                            if let Some(panel) = weak.upgrade() {
                                panel.scan_timer.take();
                                panel.stop_scan();
                                panel.refresh(None);
                            }
                        },
                    )));
                }
            }
            Action::Pair(device) => {
                // BlueZ delegates PIN entry and confirmation to the session agent.
                self.call(&device, BT_DEVICE, "Pair", None).await?;
                self.stop_scan();
            }
            Action::Power(object, on) => {
                if on && self.service == BLUEZ {
                    self.stop_scan();
                }
                let (interface, key) = if self.service == NM {
                    (NM, "WirelessEnabled")
                } else {
                    (ADAPTER, "Powered")
                };
                self.call(
                    &object,
                    PROPERTIES,
                    "Set",
                    Some((interface, key, (!on).to_variant()).to_variant()),
                )
                .await?;
            }
            Action::Bluetooth(object, connected) => {
                self.call(
                    &object,
                    BT_DEVICE,
                    if connected { "Disconnect" } else { "Connect" },
                    None,
                )
                .await?;
            }
            Action::Scan(device) => {
                self.call(
                    &device,
                    WIFI,
                    "RequestScan",
                    Some((Values::new(),).to_variant()),
                )
                .await?;
            }
            Action::Disconnect(device) => {
                self.call(&device, DEVICE, "Disconnect", None).await?;
            }
            Action::Ethernet(device) => {
                self.call(
                    ROOT,
                    NM,
                    "ActivateConnection",
                    Some((path("/"), device, path("/")).to_variant()),
                )
                .await?;
            }
            Action::Join {
                device,
                ap,
                ssid,
                profiles,
                secure,
            } => {
                // GetSettings omits secrets. Match bytes, never the displayed SSID.
                for profile in profiles.iter() {
                    let settings = self
                        .call(
                            profile,
                            "org.freedesktop.NetworkManager.Settings.Connection",
                            "GetSettings",
                            None,
                        )
                        .await?;
                    if settings.get::<(Interfaces,)>().is_some_and(|(i,)| {
                        i.contains_key("802-11-wireless-security") == secure
                            && i.get("802-11-wireless")
                                .is_some_and(|w| get::<Vec<u8>>(w, "ssid") == ssid)
                    }) {
                        self.call(
                            ROOT,
                            NM,
                            "ActivateConnection",
                            Some((profile, device, ap).to_variant()),
                        )
                        .await?;
                        return Ok(());
                    }
                }
                // The selected access point supplies the SSID and security mode.
                self.call(
                    ROOT,
                    NM,
                    "AddAndActivateConnection",
                    Some((Interfaces::new(), device, ap).to_variant()),
                )
                .await?;
            }
        }
        Ok(())
    }

    fn refresh(self: &Rc<Self>, action: Option<Action>) {
        if self.changing.get() {
            return;
        }
        // A click can supersede an in-flight status read. A stale snapshot
        // must never roll back the new state or drop a user action.
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let changing = action.is_some();
        if changing {
            self.changing.set(true);
            self.group.set_sensitive(false);
        }
        let panel = self.clone();
        glib::spawn_future_local(async move {
            if let Some(action) = action
                && panel.apply(action).await.is_err()
                && panel.group.is_mapped()
            {
                error(
                    &panel.group,
                    "Connection change failed",
                    if panel.service == BLUEZ {
                        "Check pairing mode, the Bluetooth confirmation prompt and adapter power."
                    } else {
                        "Check that the device is available and you have permission to change this connection."
                    },
                );
            }
            let root = if panel.service == NM {
                "/org/freedesktop"
            } else {
                "/"
            };
            let objects = panel
                .call(root, MANAGER, "GetManagedObjects", None)
                .await
                .ok()
                .and_then(|v| v.get::<(Objects,)>().map(|(o,)| o));
            if panel.generation.get() != generation {
                return;
            }
            let mut rows = objects
                .as_ref()
                .map(|o| {
                    if panel.service == NM {
                        network(o)
                    } else {
                        bluetooth(o, panel.scanning.borrow().as_ref())
                    }
                })
                .unwrap_or_default();
            if rows.is_empty() {
                let message = match (panel.service, objects.is_some()) {
                    (NM, false) => "NetworkManager is unavailable",
                    (NM, true) => "No managed network adapters",
                    (_, false) => "Bluetooth service is unavailable",
                    (_, true) => "No Bluetooth adapter found",
                };
                rows.push(Row {
                    icon: "dialog-information-symbolic",
                    title: message.into(),
                    detail: String::new(),
                    label: "",
                    action: None,
                });
            }
            panel.render(rows, changing);
            panel.group.set_sensitive(true);
            panel.changing.set(false);
        });
    }

    fn render(self: &Rc<Self>, rows: Vec<Row>, force: bool) {
        let mut shown = self.shown.borrow_mut();
        if !force && shown.iter().map(|(r, _)| r).eq(rows.iter()) {
            return;
        }
        for (_, widget) in shown.drain(..) {
            self.group.remove(&widget);
        }
        for row in rows {
            let widget = adw::ActionRow::builder()
                .title(&row.title)
                .subtitle(&row.detail)
                .use_markup(false)
                .title_lines(1)
                .build();
            widget.add_prefix(&gtk::Image::from_icon_name(row.icon));
            if let Some(action) = row.action.clone() {
                let weak = Rc::downgrade(self);
                if let Action::Power(_, on) = &action {
                    let switch = gtk::Switch::builder()
                        .active(*on)
                        .valign(gtk::Align::Center)
                        .build();
                    switch.connect_state_set(move |_, _| {
                        if let Some(panel) = weak.upgrade() {
                            panel.refresh(Some(action.clone()));
                        }
                        glib::Propagation::Stop
                    });
                    widget.add_suffix(&switch);
                    widget.set_activatable_widget(Some(&switch));
                } else {
                    let button = gtk::Button::builder()
                        .label(row.label)
                        .valign(gtk::Align::Center)
                        .build();
                    button.update_property(&[gtk::accessible::Property::Label(&format!(
                        "{} {}",
                        row.label, row.title
                    ))]);
                    button.connect_clicked(move |_| {
                        if let Some(panel) = weak.upgrade() {
                            panel.refresh(Some(action.clone()));
                        }
                    });
                    widget.add_suffix(&button);
                }
            }
            self.group.add(&widget);
            shown.push((row, widget));
        }
    }

    fn watch(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let subscription = self.bus.subscribe_to_signal(
            Some(self.service),
            None,
            None,
            None,
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                match signal.signal_name {
                    "PropertiesChanged" => {
                        // Ignore unrelated traffic such as usage counters.
                        let interface = signal.parameters.child_get::<String>(0);
                        if !matches!(
                            interface.as_str(),
                            NM | DEVICE | WIRED | WIFI | AP | ADAPTER | BT_DEVICE
                        ) {
                            return;
                        }
                    }
                    "InterfacesAdded" | "InterfacesRemoved" => {}
                    _ => return,
                }
                let Some(panel) = weak.upgrade() else {
                    return;
                };
                if panel.queued.replace(true) {
                    return;
                }
                let weak = Rc::downgrade(&panel);
                glib::timeout_add_local_once(Duration::from_millis(400), move || {
                    if let Some(panel) = weak.upgrade() {
                        panel.queued.set(false);
                        if panel.group.is_mapped() {
                            panel.refresh(None);
                        }
                    }
                });
            },
        );
        self.subscription.replace(Some(subscription));
        self.refresh(None);
    }
}

pub fn connections(page: &adw::PreferencesPage) {
    let network = group(page, "Network");
    let bluetooth = group(page, "Bluetooth");
    let page = page.downgrade();
    glib::spawn_future_local(async move {
        let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
            info(
                &network,
                "System services unavailable",
                "Could not contact the system bus",
            );
            return;
        };
        let Some(page) = page.upgrade() else { return };
        for (service, group) in [(NM, network), (BLUEZ, bluetooth)] {
            let panel = Rc::new(Panel {
                service,
                bus: bus.clone(),
                group: group.clone(),
                shown: RefCell::default(),
                changing: Cell::new(false),
                scanning: RefCell::default(),
                scan_timer: RefCell::default(),
                generation: Cell::new(0),
                queued: Cell::new(false),
                subscription: RefCell::default(),
            });
            let reload = a5os_ui::button("view-refresh-symbolic", "Refresh");
            let weak = Rc::downgrade(&panel);
            reload.connect_clicked(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.refresh(None);
                }
            });
            group.set_header_suffix(Some(&reload));
            if group.is_mapped() {
                panel.watch();
            }
            let weak = Rc::downgrade(&panel);
            page.connect_unmap(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.subscription.take();
                    panel.stop_scan();
                }
            });
            page.connect_map(move |_| panel.watch());
        }
    });
}

#[cfg(test)]
mod tests;
