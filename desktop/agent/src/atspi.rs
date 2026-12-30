//! Plain D-Bus calls to the accessibility bus of one private desktop.
use crate::tree::{Id, Node, role, state};
use crate::wake::Wake;
use gio::glib::{self, Variant, variant::ToVariant};
use gio::{Cancellable, DBusCallFlags, DBusConnection, DBusConnectionFlags, DBusError};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const REGISTRY: &str = "org.a11y.atspi.Registry";
const DAEMON: &str = "org.freedesktop.DBus";
const CALL_MS: i32 = 1000;
const ELEMENTS: usize = 5000;
const READ: Duration = Duration::from_secs(3);
const WATCHED: [&str; 2] = ["org.a11y.atspi.Event.Object", "org.a11y.atspi.Event.Window"];

#[derive(Debug, PartialEq)]
pub enum Fault {
    /// The object or its app no longer exists.
    Gone,
    /// The app did not answer in time.
    Silent,
    Other(String),
}

impl From<glib::Error> for Fault {
    fn from(error: glib::Error) -> Self {
        if error.matches(gio::IOErrorEnum::TimedOut) || error.matches(DBusError::Timeout) {
            return Self::Silent;
        }
        let gone = [
            DBusError::UnknownMethod,
            DBusError::UnknownObject,
            DBusError::UnknownInterface,
            DBusError::ServiceUnknown,
            DBusError::NameHasNoOwner,
            DBusError::NoReply,
        ];
        if gone.into_iter().any(|kind| error.matches(kind)) {
            return Self::Gone;
        }
        Self::Other(error.message().into())
    }
}

/// X, Y, width and height.
pub type Area = (i32, i32, i32, i32);

/// The windows that could be read, and why anything is missing.
#[derive(Default)]
pub struct Snapshot {
    pub windows: Vec<Node>,
    pub notes: Vec<String>,
}

pub struct Bus {
    bus: DBusConnection,
    wake: Arc<Wake>,
}

struct Read<'a> {
    bus: &'a Bus,
    request: &'a str,
    until: Instant,
    left: Cell<usize>,
    silent: RefCell<HashSet<String>>,
    unread: Cell<usize>,
}

/// Apps send events only while somebody listens. Dropping this stops them.
pub struct Listening<'a>(&'a Bus);

fn open(address: &str) -> Result<DBusConnection, String> {
    let flags =
        DBusConnectionFlags::AUTHENTICATION_CLIENT | DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
    DBusConnection::for_address_sync(address, flags, None, Cancellable::NONE)
        .map_err(|error| format!("Cannot reach the private desktop: {}", error.message()))
}

fn daemon(bus: &DBusConnection, method: &str, arg: &str) -> Result<Variant, glib::Error> {
    let path = "/org/freedesktop/DBus";
    let flags = DBusCallFlags::NO_AUTO_START;
    let args = (arg,).to_variant();
    bus.call_sync(
        Some(DAEMON),
        path,
        DAEMON,
        method,
        Some(&args),
        None,
        flags,
        CALL_MS,
        Cancellable::NONE,
    )
}

fn start(bus: &DBusConnection, name: &str) -> Result<Variant, glib::Error> {
    let path = "/org/freedesktop/DBus";
    let args = (name, 0u32).to_variant();
    bus.call_sync(
        Some(DAEMON),
        path,
        DAEMON,
        "StartServiceByName",
        Some(&args),
        None,
        DBusCallFlags::NONE,
        5000,
        Cancellable::NONE,
    )
}

fn owner(bus: &DBusConnection, name: &str) -> Option<u32> {
    daemon(bus, "GetConnectionUnixProcessID", name)
        .ok()?
        .child_value(0)
        .get()
}

/// Guards against mixing up buses, such as an address left over from the login
/// session. It is no boundary against programs of the same user.
fn belongs(bus: &DBusConnection, unit: Option<&str>) -> Result<(), String> {
    let Some(unit) = unit else {
        return Ok(());
    };
    let group = owner(bus, DAEMON)
        .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok());
    if group.is_some_and(|group| group.trim_end().split('/').any(|part| part == unit)) {
        return Ok(());
    }
    Err("The accessibility bus does not belong to this private desktop.".into())
}

impl Bus {
    /// `unit` is the workspace that must own both buses, if there are several.
    pub fn connect(address: &str, unit: Option<&str>, wake: Arc<Wake>) -> Result<Self, String> {
        let session = open(address)?;
        belongs(&session, unit)?;
        let name = "org.a11y.Bus";
        let flags = DBusCallFlags::NONE;
        let reply = session
            .call_sync(
                Some(name),
                "/org/a11y/bus",
                name,
                "GetAddress",
                None,
                None,
                flags,
                5000,
                Cancellable::NONE,
            )
            .map_err(|error| format!("Accessibility is unavailable: {}", error.message()))?;
        let bus = open(reply.child_value(0).str().unwrap_or_default())?;
        belongs(&bus, unit)?;
        // Later calls never start anything. An app that left must stay gone.
        daemon(&bus, "GetNameOwner", REGISTRY)
            .or_else(|_| start(&bus, REGISTRY))
            .map_err(|error| format!("Accessibility is unavailable: {}", error.message()))?;
        let events = wake.clone();
        bus.add_filter(move |_, message, incoming| {
            if incoming
                && message
                    .interface()
                    .is_some_and(|name| WATCHED.contains(&name.as_str()))
            {
                events.event(focused(message));
            }
            Some(message.clone())
        });
        Ok(Self { bus, wake })
    }

    pub fn closed(&self) -> bool {
        self.bus.is_closed()
    }

    fn call(
        &self,
        id: &Id,
        interface: &str,
        method: &str,
        args: Option<Variant>,
    ) -> Result<Variant, Fault> {
        let interface = if interface.contains('.') {
            interface.into()
        } else {
            format!("org.a11y.atspi.{interface}")
        };
        let flags = DBusCallFlags::NO_AUTO_START;
        Ok(self.bus.call_sync(
            Some(&id.bus),
            &id.path,
            &interface,
            method,
            args.as_ref(),
            None,
            flags,
            CALL_MS,
            Cancellable::NONE,
        )?)
    }

    fn property(&self, id: &Id, interface: &str, name: &str) -> Result<Variant, Fault> {
        let args = (format!("org.a11y.atspi.{interface}"), name).to_variant();
        let reply = self.call(id, "org.freedesktop.DBus.Properties", "Get", Some(args))?;
        reply.child_value(0).as_variant().ok_or(Fault::Gone)
    }

    pub fn states(&self, id: &Id) -> Result<u64, Fault> {
        let states: Vec<u32> = self
            .call(id, "Accessible", "GetState", None)?
            .child_value(0)
            .get()
            .unwrap_or_default();
        Ok(states
            .iter()
            .rev()
            .fold(0, |all, part| all << 32 | u64::from(*part)))
    }

    fn role(&self, id: &Id) -> Result<u32, Fault> {
        Ok(self
            .call(id, "Accessible", "GetRole", None)?
            .child_value(0)
            .get()
            .unwrap_or_default())
    }

    fn name(&self, id: &Id) -> Result<String, Fault> {
        Ok(self
            .property(id, "Accessible", "Name")?
            .get()
            .unwrap_or_default())
    }

    pub fn children(&self, id: &Id) -> Result<Vec<Id>, Fault> {
        Ok(references(
            &self
                .call(id, "Accessible", "GetChildren", None)?
                .child_value(0),
        ))
    }

    /// Everything above an element up to its window, nearest first.
    pub fn above(&self, id: &Id) -> Result<Vec<(Id, u32)>, Fault> {
        let mut chain: Vec<(Id, u32)> = Vec::new();
        let mut next = id.clone();
        while chain.len() < 100 {
            let parent =
                reference(&self.property(&next, "Accessible", "Parent")?).ok_or(Fault::Gone)?;
            let role = self.role(&parent)?;
            if role == role::APPLICATION {
                return Ok(chain);
            }
            chain.push((parent.clone(), role));
            next = parent;
        }
        Err(Fault::Gone)
    }

    /// Position in window coordinates, and size.
    pub fn extents(&self, id: &Id) -> Result<Area, Fault> {
        let reply = self.call(id, "Component", "GetExtents", Some((1u32,).to_variant()))?;
        reply.child_value(0).get().ok_or(Fault::Gone)
    }

    pub fn act(&self, id: &Id, index: i32) -> Result<bool, Fault> {
        let reply = self.call(id, "Action", "DoAction", Some((index,).to_variant()))?;
        Ok(reply.child_value(0).get().unwrap_or(false))
    }

    pub fn grab_focus(&self, id: &Id) -> Result<(), Fault> {
        self.call(id, "Component", "GrabFocus", None).map(drop)
    }

    pub fn text(&self, id: &Id, limit: i32) -> Result<String, Fault> {
        let reply = self.call(id, "Text", "GetText", Some((0, limit).to_variant()))?;
        Ok(reply.child_value(0).get().unwrap_or_default())
    }

    /// False when the app has no way to set this text.
    pub fn set_text(&self, id: &Id, text: &str) -> Result<bool, Fault> {
        if !self
            .interfaces(id)?
            .iter()
            .any(|name| name.ends_with(".EditableText"))
        {
            return Ok(false);
        }
        let reply = self.call(
            id,
            "EditableText",
            "SetTextContents",
            Some((text,).to_variant()),
        )?;
        Ok(reply.child_value(0).get().unwrap_or(false))
    }

    pub fn toolkit(&self, id: &Id) -> Option<String> {
        let root = Id {
            bus: id.bus.clone(),
            path: "/org/a11y/atspi/accessible/root".into(),
        };
        self.property(&root, "Application", "ToolkitName")
            .ok()?
            .get()
    }

    pub fn pid(&self, id: &Id) -> Option<u32> {
        owner(&self.bus, &id.bus)
    }

    fn interfaces(&self, id: &Id) -> Result<Vec<String>, Fault> {
        Ok(self
            .call(id, "Accessible", "GetInterfaces", None)?
            .child_value(0)
            .get()
            .unwrap_or_default())
    }

    /// An unnamed menu item points to the label that names it.
    fn labelled_by(&self, id: &Id) -> Result<String, Fault> {
        const LABELLED_BY: u32 = 2;
        let relations = self
            .call(id, "Accessible", "GetRelationSet", None)?
            .child_value(0);
        for relation in relations.iter() {
            if relation.child_value(0).get() == Some(LABELLED_BY)
                && let Some(label) = references(&relation.child_value(1)).first()
            {
                // GTK leaves this label out of its tree and out of its own name.
                let name = self.name(label)?;
                return if name.is_empty() {
                    self.text(label, 200)
                } else {
                    Ok(name)
                };
            }
        }
        Ok(String::new())
    }

    /// Reads one element with everything below it.
    pub fn element(&self, id: &Id, request: &str) -> Result<Node, Fault> {
        Ok(self.below(id, request)?.windows.remove(0))
    }

    /// Reads every window, or those whose title contains `title`.
    pub fn windows(&self, title: Option<&str>, request: &str) -> Result<Snapshot, String> {
        let read = self.reader(request);
        let title = title.map(str::to_lowercase);
        let mut found = Snapshot::default();
        let root = Id {
            bus: REGISTRY.into(),
            path: "/org/a11y/atspi/accessible/root".into(),
        };
        let apps = self
            .children(&root)
            .map_err(|_| "The accessibility registry does not answer.")?;
        for app in apps {
            for window in self
                .children(&app)
                .unwrap_or_else(|fault| read.fail(&app, &fault))
            {
                if let Some(title) = &title {
                    let name = self
                        .name(&window)
                        .unwrap_or_else(|fault| read.fail(&app, &fault));
                    if !name.to_lowercase().contains(title) {
                        continue;
                    }
                }
                found
                    .windows
                    .extend(read.node(&window, false).ok().flatten());
                self.wake.check(request)?;
            }
        }
        found.notes = read.notes();
        Ok(found)
    }

    /// Like `windows`, for one element.
    pub fn below(&self, id: &Id, request: &str) -> Result<Snapshot, Fault> {
        let read = self.reader(request);
        let node = read.node(id, true)?.ok_or(Fault::Gone)?;
        Ok(Snapshot {
            windows: vec![node],
            notes: read.notes(),
        })
    }

    fn reader<'a>(&'a self, request: &'a str) -> Read<'a> {
        let until = Instant::now() + READ;
        Read {
            bus: self,
            request,
            until,
            left: Cell::new(ELEMENTS),
            silent: RefCell::default(),
            unread: Cell::new(0),
        }
    }

    pub fn listen(&self) -> Listening<'_> {
        for interface in WATCHED {
            let _ = daemon(&self.bus, "AddMatch", &rule(interface));
        }
        self.register("RegisterEvent", |name| {
            (name, Vec::<String>::new(), "").to_variant()
        });
        Listening(self)
    }

    fn register(&self, method: &str, args: impl Fn(&str) -> Variant) {
        let id = Id {
            bus: REGISTRY.into(),
            path: "/org/a11y/atspi/registry".into(),
        };
        for name in ["object:", "window:"] {
            let _ = self.call(&id, "Registry", method, Some(args(name)));
        }
    }
}

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.0
            .register("DeregisterEvent", |name| (name,).to_variant());
        for interface in WATCHED {
            let _ = daemon(&self.0.bus, "RemoveMatch", &rule(interface));
        }
    }
}

impl Read<'_> {
    /// Remembers an app that hangs, so that it costs one timeout and not one
    /// per element. Elements that disappear while reading are no fault.
    fn fail<T: Default>(&self, id: &Id, fault: &Fault) -> T {
        match fault {
            Fault::Gone => {}
            Fault::Silent => drop(self.silent.borrow_mut().insert(id.bus.clone())),
            Fault::Other(_) => self.unread.set(self.unread.get() + 1),
        }
        T::default()
    }

    /// Why anything is missing. Nothing is left out silently.
    fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.left.get() == 0 {
            notes.push(format!(
                "… Reading stopped after {ELEMENTS} elements. Use window or root."
            ));
        } else if Instant::now() >= self.until {
            notes.push("… Reading stopped after 3 seconds. Use window or root.".into());
        }
        if self.unread.get() > 0 {
            notes.push(format!(
                "… {} elements could not be read.",
                self.unread.get()
            ));
        }
        for bus in self.silent.borrow().iter() {
            let name = owner(&self.bus.bus, bus)
                .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
                .unwrap_or_else(|| "An app".into());
            notes.push(format!("{} stopped responding.", name.trim()));
        }
        notes
    }

    /// None for elements that are not on screen, unless they were asked for.
    fn node(&self, id: &Id, asked: bool) -> Result<Option<Node>, Fault> {
        let spent = self.left.get() == 0 || Instant::now() >= self.until;
        if spent
            || self.silent.borrow().contains(&id.bus)
            || self.bus.wake.check(self.request).is_err()
        {
            return Ok(None);
        }
        self.left.set(self.left.get() - 1);
        let result = self.read(id, asked);
        if let Err(fault) = &result {
            self.fail::<()>(id, fault);
        }
        result
    }

    fn read(&self, id: &Id, asked: bool) -> Result<Option<Node>, Fault> {
        let bus = self.bus;
        let states = bus.states(id)?;
        if !asked && states >> state::SHOWING & 1 == 0 {
            return Ok(None);
        }
        let mut node = Node {
            id: id.clone(),
            states,
            role: bus.role(id)?,
            name: bus.name(id)?,
            ..Node::default()
        };
        if node.is(state::EDITABLE) && node.role != role::PASSWORD {
            node.text = bus.text(id, 201).ok();
        } else if role::VALUES.contains(&node.role) {
            let value = bus
                .property(id, "Value", "CurrentValue")
                .ok()
                .and_then(|value| value.get::<f64>());
            node.text = value.map(|value| value.to_string());
        } else if node.control() {
            (node.press, node.view_item) = self.actions(id);
        }
        for child in bus.children(id)? {
            node.children
                .extend(self.node(&child, false).ok().flatten());
        }
        node.settle();
        if node.name.is_empty() && node.control() {
            node.name = bus.labelled_by(id).unwrap_or_default();
        }
        Ok(Some(node))
    }

    /// GTK attaches clipboard and menu actions to labels, and submitting to
    /// fields. Only a press counts. Chromium leaves the name of its press empty.
    fn actions(&self, id: &Id) -> (Option<i32>, bool) {
        const PRESS: [&str; 10] = [
            "", "click", "press", "activate", "toggle", "check", "uncheck", "select", "open",
            "jump",
        ];
        let Ok(actions) = self.bus.call(id, "Action", "GetActions", None) else {
            return (None, false);
        };
        let actions = actions.child_value(0);
        let names: Vec<_> = actions
            .iter()
            .map(|action| action.child_value(0).str().unwrap_or("?").to_lowercase())
            .collect();
        let press = names.iter().position(|name| PRESS.contains(&name.as_str()));
        let view_item = names.iter().any(|name| name.starts_with("listitem."));
        (press.and_then(|index| index.try_into().ok()), view_item)
    }
}

fn rule(interface: &str) -> String {
    format!("type='signal',interface='{interface}'")
}

fn reference(pair: &Variant) -> Option<Id> {
    let (bus, path) = (pair.child_value(0), pair.child_value(1));
    let (bus, path) = (bus.str()?, path.str()?);
    (!path.ends_with("/null")).then(|| Id {
        bus: bus.into(),
        path: path.into(),
    })
}

fn references(list: &Variant) -> Vec<Id> {
    list.iter().filter_map(|pair| reference(&pair)).collect()
}

/// The sender of a `StateChanged` event that says it now has keyboard focus.
fn focused(message: &gio::DBusMessage) -> Option<(String, String)> {
    let body = message.body()?;
    let on = message.member()? == "StateChanged"
        && body.child_value(0).str() == Some("focused")
        && body.child_value(1).get() == Some(1i32);
    on.then(|| Some((message.sender()?.into(), message.path()?.into())))?
}
