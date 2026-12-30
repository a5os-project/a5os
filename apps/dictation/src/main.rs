//! A single Myna owner's activity, sent to Shell over a private pipe.
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::Duration;

use gio::glib::{self, MainLoop, Variant};
use gio::prelude::*;
use gio::{DBusCallFlags, DBusConnection, DBusSignalFlags};

const MYNA: &str = "com.canonical.Myna.Dictation";
const PATH: &str = "/com/canonical/Myna/Dictation";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const FIELDS: [&str; 3] = ["State", "AudioRms", "AudioPeak"];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Loading,
    Recording,
    Transcribing,
    Finalizing,
    Notice,
    Error,
    Active,
}

impl Phase {
    fn parse(value: Option<&Variant>) -> Self {
        match value.and_then(Variant::str) {
            None | Some("" | "idle") => Self::Idle,
            Some("loading") => Self::Loading,
            Some("recording") => Self::Recording,
            Some("transcribing") => Self::Transcribing,
            Some("finalizing") => Self::Finalizing,
            Some("notice") => Self::Notice,
            Some("error") => Self::Error,
            Some(_) => Self::Active,
        }
    }
}

#[derive(Default)]
struct Indicator {
    phase: Phase,
    rms: f64,
    peak: f64,
    received: [bool; FIELDS.len()],
    dismiss: Option<glib::SourceId>,
    last: String,
}

fn amplitude(value: Option<&Variant>) -> f64 {
    value
        .and_then(Variant::get::<f64>)
        .filter(|v| v.is_finite())
        .unwrap_or_default()
        .clamp(0.0, 1.0)
}

impl Indicator {
    // All text, icons and numbers on this pipe originate here. No server string
    // becomes a Shell label, accessible name, icon lookup or log message.
    fn line(&self) -> String {
        let mic = "audio-input-microphone-symbolic";
        let (icon, label) = match self.phase {
            Phase::Idle => return String::new(),
            Phase::Loading => (mic, "Loading dictation"),
            Phase::Recording => (mic, "Listening"),
            Phase::Transcribing => (mic, "Transcribing"),
            Phase::Finalizing => (mic, "Finishing"),
            Phase::Notice => ("dialog-information-symbolic", "Try dictation again"),
            Phase::Error => (
                "microphone-sensitivity-muted-symbolic",
                "Dictation unavailable",
            ),
            Phase::Active => (mic, "Dictation active"),
        };
        // Give quieter voices more of the seven segments. A dash omits the meter.
        let level = if self.phase == Phase::Recording {
            let strength = self.rms.max(self.peak / 3.0).sqrt();
            ((strength * 7.0).round() as u8).to_string()
        } else {
            "-".into()
        };
        format!("{icon}\t{label}\t{level}")
    }

    fn publish(&mut self, event_loop: &MainLoop) {
        let line = self.line();
        if self.last != line {
            if writeln!(io::stdout(), "{line}").is_err() {
                event_loop.quit();
            }
            self.last = line;
        }
    }

    fn update(
        this: &Rc<RefCell<Self>>,
        event_loop: &MainLoop,
        field: usize,
        value: Option<&Variant>,
    ) {
        let mut state = this.borrow_mut();
        state.received[field] = true;
        match FIELDS[field] {
            "AudioRms" => state.rms = amplitude(value),
            "AudioPeak" => state.peak = amplitude(value),
            "State" => {
                let phase = Phase::parse(value);
                if phase == state.phase {
                    return;
                }
                if let Some(timer) = state.dismiss.take() {
                    timer.remove();
                }
                if phase == Phase::Notice {
                    let this = this.clone();
                    let event_loop = event_loop.clone();
                    state.dismiss = Some(glib::timeout_add_local_once(
                        Duration::from_millis(3500),
                        move || {
                            let mut state = this.borrow_mut();
                            state.dismiss = None;
                            state.phase = Phase::Idle;
                            state.publish(&event_loop);
                        },
                    ));
                }
                if state.phase == Phase::Recording {
                    // Ignore late level snapshots from the previous session.
                    state.received.fill(true);
                    state.rms = 0.0;
                    state.peak = 0.0;
                }
                state.phase = phase;
            }
            _ => unreachable!(),
        }
        state.publish(event_loop);
    }
}

fn observe(bus: &DBusConnection, owner: &str, event_loop: &MainLoop) -> gio::SignalSubscription {
    let indicator = Rc::new(RefCell::new(Indicator::default()));
    let changes = bus.subscribe_to_signal(
        Some(owner),
        Some(PROPERTIES),
        Some("PropertiesChanged"),
        Some(PATH),
        Some(MYNA),
        DBusSignalFlags::NONE,
        {
            let indicator = indicator.clone();
            let event_loop = event_loop.clone();
            move |signal| {
                let data = signal.parameters;
                if data.type_().as_str() != "(sa{sv}as)" {
                    return;
                }
                // Check the key before unboxing a value. Even a single
                // broadcast can mix activity with unrelated text properties.
                for entry in data.child_value(1).iter() {
                    let key = entry.child_value(0);
                    if let Some(i) = FIELDS.iter().position(|name| Some(*name) == key.str()) {
                        let value = entry.child_value(1).as_variant();
                        Indicator::update(&indicator, &event_loop, i, value.as_ref());
                    }
                }
                for key in data.child_value(2).array_iter_str().unwrap() {
                    if let Some(i) = FIELDS.iter().position(|name| *name == key) {
                        Indicator::update(&indicator, &event_loop, i, None);
                    }
                }
            }
        },
    );
    // Subscribe before the snapshot. A newer signal wins over a late Get
    // reply. GetAll would also fetch unrelated properties including drafts.
    for (i, field) in FIELDS.iter().enumerate() {
        let indicator = indicator.clone();
        let event_loop = event_loop.clone();
        bus.call(
            Some(owner),
            PATH,
            PROPERTIES,
            "Get",
            Some(&(MYNA, *field).to_variant()),
            Some(glib::VariantTy::new("(v)").unwrap()),
            DBusCallFlags::NO_AUTO_START,
            2000,
            gio::Cancellable::NONE,
            move |reply| {
                if !indicator.borrow().received[i]
                    && let Ok(data) = reply
                {
                    let value = data.child_value(0).as_variant();
                    Indicator::update(&indicator, &event_loop, i, value.as_ref());
                }
            },
        );
    }
    changes
}

fn main() {
    let Some(owner) = std::env::args()
        .nth(1)
        .filter(|s| gio::dbus_is_unique_name(s))
    else {
        return;
    };
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    let event_loop = MainLoop::new(None, false);
    // Shell holds the write end for exactly one unlocked name ownership.
    // EOF also covers an unexpected Shell exit while the service is idle.
    let stop = event_loop.clone();
    std::thread::spawn(move || {
        let _ = io::stdin().read(&mut [0]);
        glib::idle_add_once(move || stop.quit());
    });

    let _changes = observe(&bus, &owner, &event_loop);
    // Publishers without client registration still support activity updates.
    bus.call(
        Some(&owner),
        PATH,
        MYNA,
        "RegisterClient",
        None,
        None,
        DBusCallFlags::NO_AUTO_START,
        2000,
        gio::Cancellable::NONE,
        |_| {},
    );
    event_loop.run();
    let _ = bus.call_sync(
        Some(&owner),
        PATH,
        MYNA,
        "UnregisterClient",
        None,
        None,
        DBusCallFlags::NO_AUTO_START,
        250,
        gio::Cancellable::NONE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_labels_reach_shell() {
        let mut indicator = Indicator::default();
        for value in ["idle".to_variant(), 1u32.to_variant()] {
            indicator.phase = Phase::parse(Some(&value));
            assert!(indicator.line().is_empty());
        }
        indicator.phase = Phase::parse(Some(&"unknown\tstate\n".to_variant()));
        assert_eq!(
            indicator.line(),
            "audio-input-microphone-symbolic\tDictation active\t-"
        );
    }

    #[test]
    fn levels_are_finite_and_bounded() {
        for value in [-0.5, f64::NAN, f64::INFINITY] {
            assert_eq!(amplitude(Some(&value.to_variant())), 0.0);
        }
        assert_eq!(amplitude(Some(&2.0_f64.to_variant())), 1.0);
        assert_eq!(amplitude(Some(&"1.0".to_variant())), 0.0);
    }
}
