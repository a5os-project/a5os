//! Per-session StatusNotifierWatcher and host. Only the supervising Shell
//! extension can initiate actions, through the child's private input pipe.
mod capture;
mod model;
use futures_util::StreamExt;
use gio::{
    DBusCallFlags, DBusConnection, DBusSignalFlags,
    glib::{self, Variant},
    prelude::*,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{self, BufRead, Write},
    rc::Rc,
    sync::mpsc::SyncSender,
    time::Duration,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const MENU: &str = "com.canonical.dbusmenu";
const DBUS: &str = "org.freedesktop.DBus";

struct Host {
    bus: DBusConnection,
    output: SyncSender<String>,
    items: RefCell<BTreeMap<u32, Rc<Item>>>,
    next: Cell<u32>,
}

struct Item {
    id: u32,
    owner: String,
    service: String,
    path: String,
    menu: RefCell<Option<String>>,
    signals: RefCell<Vec<gio::SignalSubscription>>,
    open: Cell<bool>,
    updating: Cell<bool>,
    dirty: Cell<bool>,
    menu_busy: Cell<bool>,
    menu_dirty: Cell<bool>,
    pending_show: Cell<Option<i32>>,
    last: RefCell<Value>,
}

fn address(request: &str, sender: &str) -> Option<(String, String)> {
    let (name, path) = request.split_at(request.find('/').unwrap_or(request.len()));
    let name = if name.is_empty() && !path.is_empty() {
        sender
    } else {
        name
    };
    let path = if path.is_empty() {
        "/StatusNotifierItem"
    } else {
        path
    };
    (gio::dbus_is_name(name) && Variant::is_object_path(path) && path.len() <= 1024)
        .then(|| (name.to_owned(), path.to_owned()))
}

impl Host {
    fn send(&self, event: Value) {
        // Never block the D-Bus main loop on a stalled or dead compositor.
        if self.output.try_send(event.to_string()).is_err() {
            std::process::exit(1);
        }
    }

    fn names(&self) -> Vec<String> {
        self.items
            .borrow()
            .values()
            .map(|i| format!("{}{}", i.service, i.path))
            .collect()
    }

    fn announce(&self, item: &Item, added: bool) {
        let signal = if added {
            "StatusNotifierItemRegistered"
        } else {
            "StatusNotifierItemUnregistered"
        };
        let _ = self.bus.emit_signal(
            None,
            PATH,
            WATCHER,
            signal,
            Some(&(format!("{}{}", item.service, item.path),).to_variant()),
        );
        let props = BTreeMap::from([("RegisteredStatusNotifierItems", self.names().to_variant())]);
        let _ = self.bus.emit_signal(
            None,
            PATH,
            PROPS,
            "PropertiesChanged",
            Some(&(WATCHER, props, Vec::<String>::new()).to_variant()),
        );
    }

    fn remove(&self, id: u32) {
        let old = self.items.borrow_mut().remove(&id);
        if let Some(item) = old {
            item.signals.borrow_mut().clear();
            self.send(json!({"id":id,"remove":true}));
            self.announce(&item, false);
        }
    }

    async fn register(
        self: &Rc<Self>,
        service: String,
        path: String,
        sender: Option<String>,
    ) -> Result<(), &'static str> {
        let reply = self
            .bus
            .call_future(
                Some(DBUS),
                "/org/freedesktop/DBus",
                DBUS,
                "GetNameOwner",
                Some(&(service.as_str(),).to_variant()),
                None,
                DBusCallFlags::NO_AUTO_START,
                2000,
            )
            .await
            .map_err(|_| "No owner for tray item")?;
        let owner = reply.child_get::<String>(0);
        if sender.is_some_and(|s| s != owner) {
            return Err("Tray service belongs to another connection");
        }
        if let Some(item) = self
            .items
            .borrow()
            .values()
            .find(|i| i.owner == owner && i.path == path)
        {
            self.refresh(item);
            return Ok(());
        }
        if self.items.borrow().len() >= 128 {
            return Err("Tray is full");
        }
        let id = self.next.get();
        self.next.set(id + 1);
        let item = Rc::new(Item {
            id,
            owner,
            service,
            path,
            menu: RefCell::default(),
            signals: RefCell::default(),
            open: Cell::default(),
            updating: Cell::default(),
            dirty: Cell::default(),
            menu_busy: Cell::default(),
            menu_dirty: Cell::default(),
            pending_show: Cell::default(),
            last: RefCell::default(),
        });
        self.items.borrow_mut().insert(id, item.clone());
        let weak = Rc::downgrade(self);
        let sub = self.bus.subscribe_to_signal(
            Some(&item.owner),
            None,
            None,
            None,
            None,
            DBusSignalFlags::NONE,
            move |signal| {
                let Some(host) = weak.upgrade() else { return };
                let Some(i) = host.items.borrow().get(&id).cloned() else {
                    return;
                };
                if signal.object_path == i.path && matches!(signal.interface_name, ITEM | PROPS) {
                    host.refresh(&i);
                } else if signal.interface_name == MENU
                    && i.menu.borrow().as_deref() == Some(signal.object_path)
                    && i.open.get()
                    && matches!(
                        signal.signal_name,
                        "LayoutUpdated" | "ItemsPropertiesUpdated"
                    )
                {
                    host.layout(&i, None);
                }
            },
        );
        item.signals.borrow_mut().push(sub);
        self.announce(&item, true);
        self.refresh(&item);
        Ok(())
    }

    fn refresh(self: &Rc<Self>, item: &Rc<Item>) {
        if item.updating.replace(true) {
            item.dirty.set(true);
            return;
        }
        let (host, i) = (self.clone(), item.clone());
        glib::spawn_future_local(async move {
            loop {
                glib::timeout_future(Duration::from_millis(25)).await;
                i.dirty.set(false);
                let result = host
                    .bus
                    .call_future(
                        Some(&i.owner),
                        &i.path,
                        PROPS,
                        "GetAll",
                        Some(&(ITEM,).to_variant()),
                        Some(glib::VariantTy::new("(a{sv})").unwrap()),
                        DBusCallFlags::NO_AUTO_START,
                        3000,
                    )
                    .await;
                if !host.items.borrow().contains_key(&i.id) {
                    return;
                }
                if let Ok(v) = result
                    && v.size() <= 8 * 1024 * 1024
                {
                    let p = v.child_get::<model::Properties>(0);
                    let menu = model::menu_path(&p);
                    if i.menu.replace(menu.clone()) != menu && i.open.get() {
                        host.layout(&i, Some(0));
                    }
                    let id = i.id;
                    if let Ok(event) = gio::spawn_blocking(move || model::item(id, &p)).await
                        && host.items.borrow().contains_key(&id)
                        && *i.last.borrow() != event
                    {
                        i.last.replace(event.clone());
                        host.send(event);
                    }
                } else if i.last.borrow().is_null() && !i.dirty.get() {
                    host.remove(i.id);
                    return;
                }
                if !i.dirty.get() {
                    break;
                }
            }
            i.updating.set(false);
        });
    }

    fn layout(self: &Rc<Self>, item: &Rc<Item>, show: Option<i32>) {
        let Some(path) = item.menu.borrow().clone() else {
            return;
        };
        if item.menu_busy.replace(true) {
            if show.is_some() {
                item.pending_show.set(show);
            }
            item.menu_dirty.set(true);
            return;
        }
        let (host, i) = (self.clone(), item.clone());
        glib::spawn_future_local(async move {
            let call = |method: &str, args: Variant| {
                host.bus.call_future(
                    Some(&i.owner),
                    &path,
                    MENU,
                    method,
                    Some(&args),
                    None,
                    DBusCallFlags::NO_AUTO_START,
                    2000,
                )
            };
            if let Some(key) = show {
                let _ = call("AboutToShow", (key,).to_variant()).await;
            }
            let props = [
                "label",
                "type",
                "enabled",
                "visible",
                "toggle-type",
                "toggle-state",
                "children-display",
            ];
            let result = call("GetLayout", (0i32, 6i32, props.as_slice()).to_variant()).await;
            i.menu_busy.set(false);
            if !host.items.borrow().contains_key(&i.id) || !i.open.get() {
                return;
            }
            if i.menu.borrow().as_ref() == Some(&path) {
                let rows = result
                    .ok()
                    .filter(|v| v.size() <= 1024 * 1024)
                    .and_then(|v| v.get::<(u32, model::Layout)>())
                    .map(|(_, (_, _, children))| model::entries(children, 0, &mut 256));
                host.send(json!({"id":i.id,"rows":rows.unwrap_or_default()}));
            }
            if i.menu_dirty.replace(false) {
                host.layout(&i, i.pending_show.take());
            }
        });
    }

    fn command(self: &Rc<Self>, cmd: Value) {
        let Some(id) = cmd["id"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
            return;
        };
        let Some(i) = self.items.borrow().get(&id).cloned() else {
            return;
        };
        let num = |key: &str| cmd[key].as_i64().unwrap_or(0) as i32;
        let key = num("key");
        let timestamp = num("time") as u32;
        let point = (num("x"), num("y")).to_variant();
        let menu = i.menu.borrow().clone();
        let (path, iface, method, args) = match cmd["action"].as_str().unwrap_or("") {
            "show" => {
                i.open.set(true);
                self.layout(&i, Some(key));
                return;
            }
            "close" => {
                i.open.set(false);
                i.menu_dirty.set(false);
                i.pending_show.set(None);
                return;
            }
            "event" => {
                let Some(path) = menu.as_deref() else { return };
                (
                    path,
                    MENU,
                    "Event",
                    (key, "clicked", 0i32.to_variant(), timestamp).to_variant(),
                )
            }
            "activate" => (i.path.as_str(), ITEM, "Activate", point),
            "context" => (i.path.as_str(), ITEM, "ContextMenu", point),
            "secondary" => (i.path.as_str(), ITEM, "SecondaryActivate", point),
            "scroll" => (
                i.path.as_str(),
                ITEM,
                "Scroll",
                (
                    num("delta"),
                    if num("horizontal") == 1 {
                        "horizontal"
                    } else {
                        "vertical"
                    },
                )
                    .to_variant(),
            ),
            _ => return,
        };
        let request = self.bus.call_future(
            Some(&i.owner),
            path,
            iface,
            method,
            Some(&args),
            None,
            DBusCallFlags::NO_AUTO_START,
            2000,
        );
        let host = self.clone();
        glib::spawn_future_local(async move {
            if request.await.is_ok() || !host.items.borrow().contains_key(&id) {
                return;
            }
            if method == "Activate" && menu.is_some() {
                host.send(json!({"id":id,"showMenu":true}));
            } else if method == "SecondaryActivate" {
                let _ = host
                    .bus
                    .call_future(
                        Some(&i.owner),
                        &i.path,
                        ITEM,
                        "XAyatanaSecondaryActivate",
                        Some(&(timestamp,).to_variant()),
                        None,
                        DBusCallFlags::NO_AUTO_START,
                        2000,
                    )
                    .await;
            }
        });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--camera-clients") => return capture::report(true),
        Some("--microphone-clients") => return capture::report(false),
        _ => {}
    }
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let (output, rx) = std::sync::mpsc::sync_channel::<String>(256);
    std::thread::spawn(move || {
        let mut out = io::stdout().lock();
        for line in rx {
            if writeln!(out, "{line}").is_err() {
                std::process::exit(0);
            }
        }
    });
    let host = Rc::new(Host {
        bus: bus.clone(),
        items: RefCell::default(),
        next: Cell::new(1),
        output,
    });
    let h = host.clone();
    let properties = host.clone();
    let xml = gio::DBusNodeInfo::for_xml(include_str!("../watcher.xml"))?;
    bus.register_object(PATH, &xml.lookup_interface(WATCHER).unwrap())
        .property(move |_, _, _, _, key| match key {
            "IsStatusNotifierHostRegistered" => true.to_variant(),
            "RegisteredStatusNotifierItems" => properties.names().to_variant(),
            _ => 0i32.to_variant(),
        })
        .method_call(move |_, sender, _, _, method, args, reply| {
            if method == "RegisterStatusNotifierHost" {
                reply.return_value(None);
                return;
            }
            let service = args.child_get::<String>(0);
            let Some((name, path)) = address(&service, sender.unwrap_or_default()) else {
                reply.return_dbus_error(
                    "org.freedesktop.DBus.Error.InvalidArgs",
                    "Invalid tray address",
                );
                return;
            };
            let sender = sender.map(str::to_owned);
            let h = h.clone();
            glib::spawn_future_local(async move {
                match h.register(name, path, sender).await {
                    Ok(()) => reply.return_value(None),
                    Err(message) => {
                        reply.return_dbus_error("org.freedesktop.DBus.Error.Failed", message)
                    }
                }
            });
        })
        .build()?;
    let h = host.clone();
    let _owners = bus.subscribe_to_signal(
        Some(DBUS),
        Some(DBUS),
        Some("NameOwnerChanged"),
        None,
        None,
        DBusSignalFlags::NONE,
        move |s| {
            let (name, old, _) = s.parameters.get::<(String, String, String)>().unwrap();
            if old.is_empty() {
                return;
            }
            let ids = h
                .items
                .borrow()
                .values()
                .filter(|i| i.owner == old && (name == old || name == i.service))
                .map(|i| i.id)
                .collect::<Vec<_>>();
            for id in ids {
                h.remove(id);
            }
        },
    );
    let h = host.clone();
    // GIO supplies no connection on bus loss. Use the nullable name-lost callback.
    let _watcher = gio::bus_own_name(
        gio::BusType::Session,
        WATCHER,
        gio::BusNameOwnerFlags::NONE,
        |_, _| {},
        move |bus, _| {
            let _ = bus.emit_signal(None, PATH, WATCHER, "StatusNotifierHostRegistered", None);
            // Recover already-running KDE clients when the shell restarts.
            let h = h.clone();
            glib::spawn_future_local(async move {
                if let Ok(names) = bus
                    .call_future(
                        Some(DBUS),
                        "/org/freedesktop/DBus",
                        DBUS,
                        "ListNames",
                        None,
                        None,
                        DBusCallFlags::NONE,
                        2000,
                    )
                    .await
                {
                    for name in names
                        .child_get::<Vec<String>>(0)
                        .into_iter()
                        .filter(|s| s.starts_with("org.kde.StatusNotifierItem-"))
                        .take(128)
                    {
                        let _ = h.register(name, "/StatusNotifierItem".into(), None).await;
                    }
                }
            });
        },
        |_, _| {},
    );
    let (mut tx, mut rx) = futures_channel::mpsc::channel(64);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str::<Value>(&line) {
                let _ = tx.try_send(command);
            }
        }
    });
    glib::MainContext::default().block_on(async move {
        while let Some(command) = rx.next().await {
            host.command(command);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_formats() {
        for (request, name, path) in [
            ("/Tray", ":1.5", "/Tray"),
            (
                "org.example.Test",
                "org.example.Test",
                "/StatusNotifierItem",
            ),
            ("org.example.App/Tray", "org.example.App", "/Tray"),
        ] {
            assert_eq!(address(request, ":1.5"), Some((name.into(), path.into())));
        }
        for bad in ["", "bad name", "/bad path"] {
            assert!(address(bad, ":1.5").is_none());
        }
    }
}
