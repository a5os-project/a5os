//! Sandbox sign-in tokens in the login keyring, through the Secret Service.
use crate::Res;
use gio::glib::VariantTy;
use gio::glib::variant::{ObjectPath, ToVariant, Variant};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SERVICE: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const SECRET: &str = "org.freedesktop.Secret";

struct Keyring(gio::DBusConnection);

fn path(text: &str) -> Res<ObjectPath> {
    Ok(ObjectPath::try_from(text.to_owned()).map_err(|_| "Unexpected object path")?)
}

fn attributes(client: &str) -> HashMap<String, String> {
    let pairs = [("application", "a5os-sandbox"), ("client", client)];
    pairs
        .map(|(name, value)| (name.into(), value.into()))
        .into()
}

impl Keyring {
    fn open() -> Res<Self> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE);
        Ok(Self(
            bus.map_err(|_| "The login keyring is not available.")?,
        ))
    }

    fn call(&self, object: &str, interface: &str, method: &str, args: &Variant) -> Res<Variant> {
        let reply = self.0.call_sync(
            Some(SERVICE),
            object,
            &format!("{SECRET}.{interface}"),
            method,
            Some(args),
            None,
            gio::DBusCallFlags::NONE,
            30_000,
            gio::Cancellable::NONE,
        );
        // The message could repeat an argument, and one of those is the token.
        Ok(reply.map_err(|e| {
            format!(
                "The login keyring refused {method} ({:?}).",
                e.kind::<gio::DBusError>()
            )
        })?)
    }

    fn session(&self) -> Res<ObjectPath> {
        let plain = ("plain", "".to_variant()).to_variant();
        let reply = self.call(ROOT, "Service", "OpenSession", &plain)?;
        Ok(reply.child_get::<ObjectPath>(1))
    }

    /// Shows the keyring's own dialog if it needs one, and waits for the answer.
    fn prompt(&self, prompt: &ObjectPath) -> Res<()> {
        if prompt.as_str() == "/" {
            return Ok(());
        }
        let (send, done) = mpsc::channel();
        let subscription = self.0.subscribe_to_signal(
            Some(SERVICE),
            Some(&format!("{SECRET}.Prompt")),
            Some("Completed"),
            Some(prompt.as_str()),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| _ = send.send(signal.parameters.child_get::<bool>(0)),
        );
        self.call(prompt.as_str(), "Prompt", "Prompt", &("",).to_variant())?;
        let end = Instant::now() + Duration::from_secs(120);
        let context = gio::glib::MainContext::default();
        while Instant::now() < end {
            context.iteration(false);
            match done.recv_timeout(Duration::from_millis(50)) {
                Ok(false) => return Ok(()),
                Ok(true) => break,
                Err(_) => {}
            }
        }
        drop(subscription);
        Err("The login keyring stayed locked.".into())
    }

    fn unlock(&self, object: &ObjectPath) -> Res<()> {
        let list = (vec![object.clone()],).to_variant();
        let reply = self.call(ROOT, "Service", "Unlock", &list)?;
        self.prompt(&reply.child_get::<ObjectPath>(1))
    }

    fn items(&self, client: &str) -> Res<Vec<ObjectPath>> {
        let query = (attributes(client),).to_variant();
        let reply = self.call(ROOT, "Service", "SearchItems", &query)?;
        let mut found = reply.child_get::<Vec<ObjectPath>>(0);
        found.extend(reply.child_get::<Vec<ObjectPath>>(1));
        Ok(found)
    }
}

pub fn has(client: &str) -> Res<bool> {
    Ok(!Keyring::open()?.items(client)?.is_empty())
}

pub fn read(client: &str) -> Res<Option<String>> {
    let keyring = Keyring::open()?;
    let Some(item) = keyring.items(client)?.into_iter().next() else {
        return Ok(None);
    };
    keyring.unlock(&item)?;
    let session = (keyring.session()?,).to_variant();
    let reply = keyring.call(item.as_str(), "Item", "GetSecret", &session)?;
    let value = reply.child_value(0).child_get::<Vec<u8>>(2);
    Ok(Some(String::from_utf8(value)?))
}

pub fn store(client: &str, token: &str) -> Res<()> {
    let keyring = Keyring::open()?;
    let reply = keyring.call(ROOT, "Service", "ReadAlias", &("default",).to_variant())?;
    let collection = reply.child_get::<ObjectPath>(0);
    if collection.as_str() == "/" {
        return Err("There is no default keyring.".into());
    }
    keyring.unlock(&collection)?;
    let label = format!("A5OS sandbox sign-in for {client}");
    let properties = HashMap::from([
        (format!("{SECRET}.Item.Label"), label.to_variant()),
        (
            format!("{SECRET}.Item.Attributes"),
            attributes(client).to_variant(),
        ),
    ]);
    let secret = (
        keyring.session()?,
        Vec::<u8>::new(),
        token.as_bytes().to_vec(),
        "text/plain",
    );
    let item = (properties, secret, true).to_variant();
    let expected = VariantTy::new("(a{sv}(oayays)b)")?;
    if item.type_() != expected {
        return Err("Unexpected keyring format.".into());
    }
    let reply = keyring.call(collection.as_str(), "Collection", "CreateItem", &item)?;
    keyring.prompt(&path(reply.child_get::<ObjectPath>(1).as_str())?)
}

pub fn remove(client: &str) -> Res<bool> {
    let keyring = Keyring::open()?;
    let items = keyring.items(client)?;
    for item in &items {
        let reply = keyring.call(item.as_str(), "Item", "Delete", &().to_variant())?;
        keyring.prompt(&reply.child_get::<ObjectPath>(0))?;
    }
    Ok(!items.is_empty())
}
