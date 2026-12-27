//! Small synthetic GetManagedObjects snapshots, without a real system bus.
use super::*;

fn props<const N: usize>(entries: [(&str, Variant); N]) -> Values {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn wireless() -> Objects {
    let mut objects = Objects::new();
    objects.entry(path(ROOT)).or_default().insert(
        NM.into(),
        props([
            ("WirelessEnabled", true.to_variant()),
            ("WirelessHardwareEnabled", true.to_variant()),
        ]),
    );
    let radio = objects.entry(path("/radio")).or_default();
    radio.insert(
        DEVICE.into(),
        props([
            ("Managed", true.to_variant()),
            ("State", 100u32.to_variant()),
        ]),
    );
    radio.insert(
        WIFI.into(),
        props([
            ("ActiveAccessPoint", path("/weak").to_variant()),
            (
                "AccessPoints",
                vec![
                    path("/weak"),
                    path("/strong"),
                    path("/public"),
                    path("/hidden"),
                ]
                .to_variant(),
            ),
        ]),
    );
    for (id, ssid, strength, secure) in [
        ("/weak", "Lounge", 30u8, 1u32),
        ("/strong", "Lounge", 90, 1),
        ("/public", "Lounge", 88, 0),
        ("/hidden", "", 60, 0),
    ] {
        objects.entry(path(id)).or_default().insert(
            AP.into(),
            props([
                ("Ssid", ssid.as_bytes().to_variant()),
                ("Strength", strength.to_variant()),
                ("Flags", secure.to_variant()),
            ]),
        );
    }
    objects
}

#[test]
fn active_radio_wins_and_an_open_network_is_not_a_saved_secured_one() {
    let rows = network(&wireless());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].detail, "Connected · 30%");
    assert!(matches!(rows[1].action, Some(Action::Disconnect(_))));
    assert!(
        matches!(&rows[2].action,Some(Action::Join {secure:false,ap,..}) if ap.as_str()=="/public")
    );
}

#[test]
fn hardware_block_does_not_offer_a_power_switch_or_scan() {
    let mut objects = wireless();
    objects
        .get_mut(&path(ROOT))
        .unwrap()
        .get_mut(NM)
        .unwrap()
        .insert("WirelessHardwareEnabled".into(), false.to_variant());
    let rows = network(&objects);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].action.is_none());
}

#[test]
fn raw_network_bytes_remain_distinct_from_safe_display_names() {
    assert_eq!(display_name("abc\0\n\u{202e}"), "abc���");
    let objects = wireless();
    let (decoded,) = (objects.clone(),).to_variant().get::<(Objects,)>().unwrap();
    assert_eq!(decoded, objects);
}

#[test]
fn bluetooth_only_shows_paired_devices_of_the_enabled_adapter() {
    let mut objects = Objects::new();
    objects
        .entry(path("/blue"))
        .or_default()
        .insert(ADAPTER.into(), props([("Powered", true.to_variant())]));
    for (id, adapter, paired) in [
        ("/mouse", "/blue", true),
        ("/other", "/red", true),
        ("/unknown", "/blue", false),
    ] {
        objects.entry(path(id)).or_default().insert(
            BT_DEVICE.into(),
            props([
                ("Adapter", path(adapter).to_variant()),
                ("Alias", id.to_variant()),
                ("Paired", paired.to_variant()),
                ("Connected", true.to_variant()),
            ]),
        );
    }
    let rows = bluetooth(&objects, None);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].title, "/mouse");
    assert_eq!(rows[2].label, "Disconnect");
    let rows = bluetooth(&objects, Some(&path("/blue")));
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].label, "Stop");
    assert!(matches!(rows[3].action, Some(Action::Pair(_))));
}
