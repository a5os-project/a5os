//! Mutter owns the confirmation dialog and the timeout, even if Settings exits.
use crate::widgets::{error, group, info};
use adw::prelude::*;
use gtk::{gio, glib};
use std::collections::HashMap;

const BUS: &str = "org.gnome.Mutter.DisplayConfig";
const PATH: &str = "/org/gnome/Mutter/DisplayConfig";

// GetCurrentState and ApplyMonitorsConfig use different monitor tuples.
type Properties = HashMap<String, glib::Variant>;
type Spec = (String, String, String, String);
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Properties);
type Monitor = (Spec, Vec<Mode>, Properties);
type Logical = (i32, i32, f64, u32, bool, Vec<Spec>, Properties);
type State = (u32, Vec<Monitor>, Vec<Logical>, Properties);

pub(super) fn monitors(page: &adw::PreferencesPage) {
    let slot = group(page, "");
    slot.set_visible(false);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    slot.add(&content);
    glib::spawn_future_local(async move {
        let flags =
            gio::DBusProxyFlags::DO_NOT_AUTO_START | gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES;
        let Ok(proxy) =
            gio::DBusProxy::for_bus_future(gio::BusType::Session, flags, None, BUS, PATH, BUS)
                .await
        else {
            return;
        };
        // Refresh on hotplug, on apply and when Mutter rolls a change back.
        let id = proxy.connect_local(
            "g-signal",
            false,
            glib::clone!(
                #[weak]
                slot,
                #[weak]
                content,
                #[upgrade_or]
                None,
                move |args| {
                    if args[2].get::<String>().ok().as_deref() == Some("MonitorsChanged") {
                        refresh(&args[0].get::<gio::DBusProxy>().ok()?, &slot, &content);
                    }
                    None
                }
            ),
        );
        refresh(&proxy, &slot, &content);
        let subscription = std::cell::Cell::new(Some((proxy, id)));
        slot.connect_destroy(move |_| {
            if let Some((proxy, id)) = subscription.take() {
                proxy.disconnect(id);
            }
        });
    });
}

fn refresh(proxy: &gio::DBusProxy, slot: &adw::PreferencesGroup, content: &gtk::Box) {
    let proxy = proxy.clone();
    let content = content.downgrade();
    let slot = slot.downgrade();
    glib::spawn_future_local(async move {
        let result = proxy
            .call_future(
                "GetCurrentState",
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                3000,
            )
            .await;
        let (Some(slot), Some(content)) = (slot.upgrade(), content.upgrade()) else {
            return;
        };
        let Some(state) = result.ok().and_then(|v| v.get::<State>()) else {
            slot.set_visible(false);
            return;
        };
        if let Some(old) = content.first_child() {
            content.remove(&old);
        }
        let group = adw::PreferencesGroup::builder().title("Display").build();
        content.append(&group);
        if !single(&group, &proxy, &state) {
            // Leave mirrored, leased and multi-monitor layouts intact.
            for (spec, modes, props) in &state.1 {
                if let Some(current) = modes.iter().find(|mode| active(mode)) {
                    info(&group, name(spec, props), &label(current));
                }
            }
        }
        slot.set_visible(!state.2.is_empty());
    });
}

fn name<'a>(spec: &'a Spec, props: &'a Properties) -> &'a str {
    props
        .get("display-name")
        .and_then(|v| v.str())
        .unwrap_or(&spec.0)
}

fn active(mode: &Mode) -> bool {
    mode.6.get("is-current").and_then(|v| v.get::<bool>()) == Some(true)
}

fn label(mode: &Mode) -> String {
    format!("{} × {} · {:.2} Hz", mode.1, mode.2, mode.3)
}

fn single(group: &adw::PreferencesGroup, proxy: &gio::DBusProxy, state: &State) -> bool {
    let ([(spec, modes, properties)], [logical]) = (state.1.as_slice(), state.2.as_slice()) else {
        return false;
    };
    if logical.5.as_slice() != std::slice::from_ref(spec) || !logical.4 {
        return false;
    }
    let Some(current) = modes.iter().position(active) else {
        return false;
    };
    if !modes[current].5.contains(&logical.2) {
        return false;
    }
    group.set_title(name(spec, properties));
    let apply = gtk::Button::builder()
        .label("Apply")
        .sensitive(false)
        .valign(gtk::Align::Center)
        .build();
    group.set_header_suffix(Some(&apply));
    let labels = gtk::StringList::new(&[]);
    for mode in modes {
        labels.append(&label(mode));
    }
    let resolution = adw::ComboRow::builder()
        .title("Resolution and Refresh Rate")
        .use_subtitle(true)
        .model(&labels)
        .selected(current as u32)
        .build();
    group.add(&resolution);
    let scale = adw::ComboRow::builder().title("Display Scale").build();
    set_scales(&scale, &modes[current], logical.2);
    group.add(&scale);

    let state = std::rc::Rc::new(state.clone());
    resolution.connect_selected_notify(glib::clone!(
        #[strong]
        state,
        #[weak]
        scale,
        move |row| {
            if let Some(mode) = state.1[0].1.get(row.selected() as usize) {
                set_scales(&scale, mode, state.2[0].2);
            }
        }
    ));
    for row in [&resolution, &scale] {
        row.connect_selected_notify(glib::clone!(
            #[weak]
            resolution,
            #[weak]
            scale,
            #[weak]
            apply,
            #[strong]
            state,
            move |_| apply.set_sensitive(
                parameters(&state, resolution.selected(), scale.selected()).is_some()
            )
        ));
    }
    apply.connect_clicked(glib::clone!(
        #[weak]
        resolution,
        #[weak]
        scale,
        #[strong]
        proxy,
        #[weak]
        group,
        move |button| {
            let Some(config) = parameters(&state, resolution.selected(), scale.selected()) else {
                return;
            };
            button.set_sensitive(false);
            let request = proxy.call_future(
                "ApplyMonitorsConfig",
                Some(&config),
                gio::DBusCallFlags::NO_AUTO_START,
                5000,
            );
            let group = group.downgrade();
            let button = button.downgrade();
            glib::spawn_future_local(async move {
                if let Err(e) = request.await
                    && let (Some(group), Some(button)) = (group.upgrade(), button.upgrade())
                {
                    button.set_sensitive(true);
                    error(&group, "Could not apply display settings", &e.to_string());
                }
            });
        }
    ));
    true
}

fn set_scales(row: &adw::ComboRow, mode: &Mode, current: f64) {
    let model = gtk::StringList::new(&[]);
    for scale in &mode.5 {
        model.append(&format!("{:.0}%", scale * 100.));
    }
    let index = mode
        .5
        .iter()
        .position(|v| *v == current)
        .or_else(|| mode.5.iter().position(|v| *v == mode.4))
        .unwrap_or_default();
    row.set_model(Some(&model));
    row.set_selected(index as u32);
    row.set_sensitive(mode.5.len() > 1);
}

fn parameters(state: &State, index: u32, factor: u32) -> Option<glib::Variant> {
    let (serial, monitors, layout, props) = state;
    let ([(spec, modes, properties)], [logical]) = (monitors.as_slice(), layout.as_slice()) else {
        return None;
    };
    let mode = modes.get(index as usize)?;
    let scale = *mode.5.get(factor as usize)?;
    if active(mode) && scale == logical.2 {
        return None;
    }
    let mut options = Properties::new();
    for key in ["color-mode", "rgb-range"] {
        if let Some(value) = properties.get(key) {
            options.insert(key.into(), value.clone());
        }
    }
    if let Some(value) = properties.get("is-underscanning") {
        options.insert("underscanning".into(), value.clone());
    }
    let mut globals = Properties::new();
    if props
        .get("supports-changing-layout-mode")
        .and_then(|v| v.get::<bool>())
        == Some(true)
        && let Some(value) = props.get("layout-mode")
    {
        globals.insert("layout-mode".into(), value.clone());
    }
    let monitor = (&spec.0, &mode.0, options);
    let display = (
        logical.0,
        logical.1,
        scale,
        logical.3,
        logical.4,
        vec![monitor],
    );
    // Method 2 requests timed confirmation. Never persist temporary test modes
    // ourselves, and always pass the original serial to reject stale layouts.
    Some((serial, 2u32, vec![display], globals).to_variant())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_uses_current_serial_supported_scale_and_timed_confirmation() {
        let spec = ("DP-1".into(), "Test".into(), "".into(), "".into());
        let mode = (
            "native".into(),
            2560,
            1440,
            120.,
            1.,
            vec![1., 1.25],
            Properties::from([("is-current".into(), true.to_variant())]),
        );
        let monitor: Monitor = (
            spec.clone(),
            vec![mode],
            Properties::from([("color-mode".into(), 2u32.to_variant())]),
        );
        let logical: Logical = (0, 0, 1., 3, true, vec![spec], Properties::new());
        let mut state: State = (37, vec![monitor], vec![logical], Properties::new());
        assert_eq!(
            state.to_variant().type_().as_str(),
            "(ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv})"
        );
        assert!(parameters(&state, 0, 0).is_none());
        assert!(parameters(&state, 0, 2).is_none());
        assert!(parameters(&state, 1, 0).is_none());
        let args = parameters(&state, 0, 1).unwrap();
        assert_eq!(args.type_().as_str(), "(uua(iiduba(ssa{sv}))a{sv})");
        assert_eq!(args.child_get::<u32>(0), 37);
        assert_eq!(args.child_get::<u32>(1), 2);
        let display = args.child_value(2).child_value(0);
        assert_eq!(display.child_get::<f64>(2), 1.25);
        assert_eq!(display.child_get::<u32>(3), 3);
        let options = display
            .child_value(5)
            .child_value(0)
            .child_get::<Properties>(2);
        assert_eq!(options["color-mode"], 2u32.to_variant());
        state.1.push(state.1[0].clone());
        assert!(parameters(&state, 0, 1).is_none());
    }
}
