//! Where each setting in the catalog is stored, and how to put it back.
use crate::process::output;
use a5os_actions::{Change, Code, Error, Result, Setting, SettingValue};
use gio::{glib, prelude::*};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ffi::OsStr, time::Duration};

const INTERFACE: &str = "org.gnome.desktop.interface";
const A11Y: &str = "org.gnome.desktop.a11y.interface";
const DOCK: &str = "org.a5os.dock";
const TILING: &str = "org.a5os.tiling";
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const TIMEOUT: i32 = 10_000;

enum Backing {
    Key(&'static str, &'static str, Form),
    /// Three keys that only make sense together.
    DockHide,
    Bluetooth,
    Volume,
    Muted,
}

/// How a key stores the value.
enum Form {
    Plain,
    Percent,
    /// Pairs of our value and the stored one.
    Names(&'static [(&'static str, &'static str)]),
    /// The stored values for on and off.
    Words(&'static str, &'static str),
}

fn backing(setting: &Setting) -> Backing {
    use Backing::Key;
    use Form::{Names, Percent, Plain, Words};
    match setting.key {
        "appearance.style" => Key(
            INTERFACE,
            "color-scheme",
            Names(&[
                ("light", "prefer-light"),
                ("dark", "prefer-dark"),
                ("system", "default"),
            ]),
        ),
        "appearance.accent" => Key(INTERFACE, "accent-color", Plain),
        "appearance.animations" => Key(INTERFACE, "enable-animations", Plain),
        "clock.seconds" => Key(INTERFACE, "clock-show-seconds", Plain),
        "clock.weekday" => Key(INTERFACE, "clock-show-weekday", Plain),
        "battery.percentage" => Key(INTERFACE, "show-battery-percentage", Plain),
        "text.size" => Key(INTERFACE, "text-scaling-factor", Percent),
        "dock.position" => Key(
            DOCK,
            "dock-position",
            Names(&[
                ("left", "LEFT"),
                ("right", "RIGHT"),
                ("top", "TOP"),
                ("bottom", "BOTTOM"),
            ]),
        ),
        "dock.icon_size" => Key(DOCK, "dash-max-icon-size", Plain),
        "dock.opacity" => Key(DOCK, "background-opacity", Percent),
        "dock.hide" => Backing::DockHide,
        "windows.gaps" => Key(TILING, "gaps-enabled", Plain),
        "windows.gap_size" => Key(TILING, "gap-size", Plain),
        "windows.center_new" => Key("org.gnome.mutter", "center-new-windows", Plain),
        "notifications.banners" => Key("org.gnome.desktop.notifications", "show-banners", Plain),
        "accessibility.high_contrast" => Key(A11Y, "high-contrast", Plain),
        "accessibility.reduce_motion" => {
            Key(A11Y, "reduced-motion", Words("reduce", "no-preference"))
        }
        "touchpad.natural_scroll" => Key(
            "org.gnome.desktop.peripherals.touchpad",
            "natural-scroll",
            Plain,
        ),
        "mouse.natural_scroll" => Key(
            "org.gnome.desktop.peripherals.mouse",
            "natural-scroll",
            Plain,
        ),
        "bluetooth.enabled" => Backing::Bluetooth,
        "sound.volume" => Backing::Volume,
        "sound.muted" => Backing::Muted,
        _ => unreachable!("a test covers every setting in the catalog"),
    }
}

/// Enough to put a setting back, and to notice that someone changed it since.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Undo {
    Keys {
        keys: Vec<KeyUndo>,
    },
    Bluetooth {
        adapter: String,
        on: bool,
    },
    Volume {
        device: String,
        before: u32,
        after: u32,
    },
    Muted {
        device: String,
        on: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyUndo {
    schema: String,
    key: String,
    /// The person's own value as GVariant text. `None` if it was the default.
    before: Option<String>,
    after: String,
}

fn unavailable(message: &str) -> Error {
    Error::new(Code::Unavailable, message)
}

fn changed() -> Error {
    Error::new(Code::NotFound, "The setting has changed since.")
}

fn open(schema: &str, keys: &[&str]) -> Result<gio::Settings> {
    gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup(schema, true))
        .filter(|found| keys.iter().all(|key| found.has_key(key)))
        .map(|found| gio::Settings::new_full(&found, gio::SettingsBackend::NONE, None))
        .ok_or_else(|| unavailable("This setting is not available."))
}

/// The current value as the person reads it.
pub async fn current(setting: &Setting) -> Result<String> {
    let value = match backing(setting) {
        Backing::Key(schema, key, form) => {
            let stored = open(schema, &[key])?.value(key);
            match read(&form, &stored) {
                Some(value) => value,
                // Set by another program to something the catalog does not have.
                None => return Ok(stored.str().map_or_else(|| stored.to_string(), Into::into)),
            }
        }
        Backing::DockHide => SettingValue::Choice(dock_hide(&open(DOCK, &DOCK_KEYS)?)),
        Backing::Bluetooth => SettingValue::Switch(adapter().await?.on),
        Backing::Volume => SettingValue::Number(sound().await?.0),
        Backing::Muted => SettingValue::Switch(sound().await?.1),
    };
    Ok(setting.text(value))
}

fn read(form: &Form, stored: &glib::Variant) -> Option<SettingValue> {
    match form {
        Form::Plain => stored
            .get::<bool>()
            .map(SettingValue::Switch)
            .or_else(|| {
                let number = u32::try_from(stored.get::<i32>()?).ok()?;
                Some(SettingValue::Number(number))
            })
            .or_else(|| {
                let accents = Setting::find("appearance.accent")?;
                accents.value(&stored.str()?.into()).ok()
            }),
        Form::Percent => {
            let percent = (stored.get::<f64>()? * 100.).round();
            (0. ..10_000.)
                .contains(&percent)
                .then_some(SettingValue::Number(percent as u32))
        }
        Form::Names(pairs) => {
            let name = stored.str()?;
            let (value, _) = pairs.iter().find(|(_, stored)| *stored == name)?;
            Some(SettingValue::Choice(value))
        }
        Form::Words(on, _) => Some(SettingValue::Switch(stored.str()? == *on)),
    }
}

fn write(form: &Form, value: SettingValue) -> glib::Variant {
    match (form, value) {
        (Form::Plain, SettingValue::Switch(on)) => on.to_variant(),
        (Form::Plain, SettingValue::Choice(name)) => name.to_variant(),
        (Form::Plain, SettingValue::Number(n)) => (n as i32).to_variant(),
        (Form::Percent, SettingValue::Number(n)) => (f64::from(n) / 100.).to_variant(),
        (Form::Names(pairs), SettingValue::Choice(name)) => {
            let (_, stored) = pairs.iter().find(|(value, _)| *value == name).unwrap();
            stored.to_variant()
        }
        (Form::Words(on, off), SettingValue::Switch(value)) => {
            if value { on } else { off }.to_variant()
        }
        _ => unreachable!("Setting::value checks the kind"),
    }
}

const DOCK_KEYS: [&str; 3] = ["dock-fixed", "autohide", "intellihide"];

/// The same reading as the dock page in Settings.
fn dock_hide(prefs: &gio::Settings) -> &'static str {
    if prefs.boolean("dock-fixed") {
        "never"
    } else if prefs.boolean("intellihide") {
        "smart"
    } else if prefs.boolean("autohide") {
        "always"
    } else {
        "never"
    }
}

/// What the person should know before they approve this.
pub async fn warning(change: &Change) -> Option<String> {
    if change.setting.key != "bluetooth.enabled" || change.value != SettingValue::Switch(false) {
        return None;
    }
    let names = adapter().await.ok()?.input_devices;
    (!names.is_empty()).then(|| format!("This disconnects {}.", names.join(" and ")))
}

/// Change it, read it back and return how to undo it. `None` if it already had
/// this value.
pub async fn apply(change: &Change) -> Result<Option<Undo>> {
    let value = change.value;
    match (backing(change.setting), value) {
        (Backing::Key(schema, key, form), _) => {
            write_keys(schema, vec![(key, write(&form, value))])
        }
        (Backing::DockHide, SettingValue::Choice(mode)) => {
            let mut keys = vec![("dock-fixed", (mode == "never").to_variant())];
            if mode != "never" {
                keys.push(("autohide", true.to_variant()));
                keys.push(("intellihide", (mode == "smart").to_variant()));
            }
            write_keys(DOCK, keys)
        }
        (Backing::Bluetooth, SettingValue::Switch(on)) => {
            let found = adapter().await?;
            if found.on == on {
                return Ok(None);
            }
            power(&found, on).await?;
            Ok(Some(Undo::Bluetooth {
                adapter: found.address,
                on,
            }))
        }
        (Backing::Volume, SettingValue::Number(after)) => {
            let (before, _) = sound().await?;
            if before == after {
                return Ok(None);
            }
            let device = sink().await?;
            set_volume(after).await?;
            Ok(Some(Undo::Volume {
                device,
                before,
                after,
            }))
        }
        (Backing::Muted, SettingValue::Switch(on)) => {
            if sound().await?.1 == on {
                return Ok(None);
            }
            let device = sink().await?;
            set_muted(on).await?;
            Ok(Some(Undo::Muted { device, on }))
        }
        _ => unreachable!("Setting::value checks the kind"),
    }
}

fn write_keys(schema: &str, keys: Vec<(&str, glib::Variant)>) -> Result<Option<Undo>> {
    let names: Vec<_> = keys.iter().map(|(key, _)| *key).collect();
    let prefs = open(schema, &names)?;
    if keys.iter().all(|(key, value)| prefs.value(key) == *value) {
        return Ok(None);
    }
    let undo = keys
        .iter()
        .map(|(key, value)| KeyUndo {
            schema: schema.into(),
            key: (*key).into(),
            before: prefs.user_value(key).map(|value| value.print(true).into()),
            after: value.print(true).into(),
        })
        .collect();
    store(
        &prefs,
        &keys
            .into_iter()
            .map(|(key, value)| (key, Some(value)))
            .collect::<Vec<_>>(),
    )?;
    Ok(Some(Undo::Keys { keys: undo }))
}

/// Write all keys at once, or none. `None` resets a key.
fn store(prefs: &gio::Settings, keys: &[(&str, Option<glib::Variant>)]) -> Result<()> {
    if !keys.iter().all(|(key, _)| prefs.is_writable(key)) {
        return Err(unavailable("This setting is locked by an administrator."));
    }
    prefs.delay();
    for (key, value) in keys {
        match value {
            Some(value) if prefs.set_value(key, value).is_err() => {
                prefs.revert();
                return Err(unavailable("This setting does not accept that value."));
            }
            Some(_) => {}
            None => prefs.reset(key),
        }
    }
    prefs.apply();
    gio::Settings::sync();
    let kept = |(key, value): &(&str, Option<glib::Variant>)| prefs.user_value(key) == *value;
    if keys.iter().all(kept) {
        Ok(())
    } else {
        Err(unavailable("The setting did not change."))
    }
}

impl Undo {
    /// Why this can no longer be undone.
    pub async fn problem(&self) -> Option<Error> {
        self.check().await.err()
    }

    async fn check(&self) -> Result<()> {
        let same = match self {
            Self::Keys { keys } => {
                let mut same = true;
                for undo in keys {
                    let prefs = open(&undo.schema, &[&undo.key])?;
                    same &= Some(prefs.value(&undo.key)) == parse(&undo.after);
                }
                same
            }
            Self::Bluetooth {
                adapter: address,
                on,
            } => {
                let found = adapter().await?;
                found.address == *address && found.on == *on
            }
            Self::Volume { device, after, .. } => {
                sink().await? == *device && sound().await?.0 == *after
            }
            Self::Muted { device, on } => sink().await? == *device && sound().await?.1 == *on,
        };
        if same { Ok(()) } else { Err(changed()) }
    }

    /// Put the setting back, unless it is no longer the value we set.
    pub async fn run(&self) -> Result<()> {
        self.check().await?;
        match self {
            Self::Keys { keys } => {
                let Some(first) = keys.first() else {
                    return Err(changed());
                };
                let names: Vec<_> = keys.iter().map(|undo| undo.key.as_str()).collect();
                let prefs = open(&first.schema, &names)?;
                let mut values = vec![];
                for undo in keys {
                    let before = match &undo.before {
                        Some(text) => Some(parse(text).ok_or_else(changed)?),
                        None => None,
                    };
                    values.push((undo.key.as_str(), before));
                }
                store(&prefs, &values)
            }
            Self::Bluetooth { on, .. } => power(&adapter().await?, !on).await,
            Self::Volume { before, .. } => set_volume(*before).await,
            Self::Muted { on, .. } => set_muted(!on).await,
        }
    }
}

fn parse(text: &str) -> Option<glib::Variant> {
    glib::Variant::parse(None, text).ok()
}

struct Adapter {
    path: String,
    address: String,
    on: bool,
    input_devices: Vec<String>,
}

type Objects = HashMap<glib::variant::ObjectPath, HashMap<String, HashMap<String, glib::Variant>>>;

async fn bluez(
    path: &str,
    interface: &str,
    method: &str,
    args: Option<glib::Variant>,
) -> Result<glib::Variant> {
    let failed = |_| unavailable("Bluetooth is not available.");
    let bus = gio::bus_get_future(gio::BusType::System)
        .await
        .map_err(failed)?;
    bus.call_future(
        Some(BLUEZ),
        path,
        interface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        TIMEOUT,
    )
    .await
    .map_err(failed)
}

/// The first adapter, which is also BlueZ's default.
async fn adapter() -> Result<Adapter> {
    let reply = bluez(
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        None,
    )
    .await?;
    let missing = || unavailable("This computer has no Bluetooth adapter.");
    let (objects,) = reply.get::<(Objects,)>().ok_or_else(missing)?;
    let (path, interfaces) = objects
        .iter()
        .filter(|(_, interfaces)| interfaces.contains_key(ADAPTER))
        .min_by_key(|(path, _)| path.as_str().to_owned())
        .ok_or_else(missing)?;
    let values = &interfaces[ADAPTER];
    let text = |values: &HashMap<String, glib::Variant>, key: &str| {
        values
            .get(key)
            .and_then(|v| v.str())
            .unwrap_or_default()
            .to_owned()
    };
    let flag = |values: &HashMap<String, glib::Variant>, key: &str| {
        values.get(key).and_then(|v| v.get()).unwrap_or(false)
    };
    let mut input_devices: Vec<_> = objects
        .values()
        .filter_map(|interfaces| interfaces.get(DEVICE))
        .filter(|device| {
            flag(device, "Connected")
                && device.get("Adapter").and_then(|v| v.str()) == Some(path.as_str())
                && matches!(
                    text(device, "Icon").as_str(),
                    "input-keyboard" | "input-mouse" | "input-tablet"
                )
        })
        .map(|device| text(device, "Alias"))
        .collect();
    input_devices.sort();
    Ok(Adapter {
        path: path.as_str().to_owned(),
        address: text(values, "Address"),
        on: flag(values, "Powered"),
        input_devices,
    })
}

async fn power(found: &Adapter, on: bool) -> Result<()> {
    let args = (ADAPTER, "Powered", on.to_variant()).to_variant();
    bluez(
        &found.path,
        "org.freedesktop.DBus.Properties",
        "Set",
        Some(args),
    )
    .await?;
    let now = adapter().await?;
    if now.address == found.address && now.on == on {
        Ok(())
    } else {
        Err(unavailable("Bluetooth did not change."))
    }
}

async fn wpctl(words: &[&str]) -> Result<String> {
    let words: Vec<_> = std::iter::once("wpctl")
        .chain(words.iter().copied())
        .map(OsStr::new)
        .collect();
    output(&words, None, Duration::from_secs(3))
        .await?
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| unavailable("No sound output is available."))
}

/// The volume in percent, and whether it is muted.
async fn sound() -> Result<(u32, bool)> {
    parse_volume(&wpctl(&["get-volume", SINK]).await?)
        .ok_or_else(|| unavailable("No sound output is available."))
}

fn parse_volume(text: &str) -> Option<(u32, bool)> {
    let mut words = text.trim().strip_prefix("Volume:")?.split_whitespace();
    let volume = words.next()?.parse::<f64>().ok()?;
    let muted = match words.next() {
        None => false,
        Some("[MUTED]") => true,
        Some(_) => return None,
    };
    (0. ..100.)
        .contains(&volume)
        .then_some(((volume * 100.).round() as u32, muted))
}

/// The output's stable name. Another one can become the default at any time.
async fn sink() -> Result<String> {
    node_name(&wpctl(&["inspect", SINK]).await?)
        .ok_or_else(|| unavailable("No sound output is available."))
}

fn node_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| {
            line.trim_start_matches([' ', '*'])
                .strip_prefix("node.name = \"")
        })
        .and_then(|name| name.strip_suffix('"'))
        .map(Into::into)
}

async fn set_volume(percent: u32) -> Result<()> {
    wpctl(&["set-volume", SINK, &format!("{percent}%")]).await?;
    if sound().await?.0 == percent {
        Ok(())
    } else {
        Err(unavailable("The volume did not change."))
    }
}

async fn set_muted(on: bool) -> Result<()> {
    wpctl(&["set-mute", SINK, if on { "1" } else { "0" }]).await?;
    if sound().await?.1 == on {
        Ok(())
    } else {
        Err(unavailable("The sound did not change."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use a5os_actions::{Kind, SETTINGS};

    #[test]
    fn every_setting_is_stored_and_read_back() {
        for setting in SETTINGS {
            let Backing::Key(_, _, form) = backing(setting) else {
                continue;
            };
            let values = match setting.kind {
                Kind::Switch(..) => vec![SettingValue::Switch(true), SettingValue::Switch(false)],
                Kind::Choice(_, names) => names
                    .iter()
                    .map(|name| SettingValue::Choice(name))
                    .collect(),
                Kind::Number { min, max, .. } => (min..=max).map(SettingValue::Number).collect(),
            };
            for value in values {
                assert_eq!(
                    read(&form, &write(&form, value)),
                    Some(value),
                    "{}",
                    setting.key
                );
            }
        }
    }

    #[test]
    fn wireplumber_output() {
        assert_eq!(parse_volume("Volume: 0.37\n"), Some((37, false)));
        assert_eq!(parse_volume("Volume: 1.15 [MUTED]\n"), Some((115, true)));
        for bad in [
            "Volume: -0.5",
            "Volume: NaN",
            "Volume: 1.00 ???",
            "no device",
        ] {
            assert_eq!(parse_volume(bad), None);
        }
        let text = "id 35, type PipeWire:Interface:Node\n    alsa.name = \"x\"\n  * node.name = \"alsa_output.pci\"\n";
        assert_eq!(node_name(text), Some("alsa_output.pci".into()));
        assert_eq!(node_name("id 35"), None);
    }
}
