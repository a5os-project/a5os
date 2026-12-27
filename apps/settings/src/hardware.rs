mod display;
mod sound;

use crate::widgets::*;
use adw::prelude::*;
use gtk::glib;

pub fn displays(page: &adw::PreferencesPage) {
    display::monitors(page);
    screen(page);
}

pub fn hardware(page: &adw::PreferencesPage) {
    sound::controls(page);
    screen(page);
    power(page);
    pointer(page, false);
    pointer(page, true);
    keyboard(page);
}

fn screen(page: &adw::PreferencesPage) {
    let group = group(page, "Screen");
    if let Some(prefs) = settings(
        &group,
        "org.gnome.desktop.interface",
        &["text-scaling-factor"],
    ) {
        let size = adw::SpinRow::with_range(50., 300., 5.);
        size.set_title("Text Size (%)");
        prefs
            .bind("text-scaling-factor", &size, "value")
            .mapping(|v, _| Some((v.get::<f64>()? * 100.).round().to_value()))
            .set_mapping(|v, _| Some((v.get::<f64>().ok()? / 100.).to_variant()))
            .build();
        group.add(&size);
    }
    if let Some(prefs) = settings(
        &group,
        "org.gnome.settings-daemon.plugins.color",
        &[
            "night-light-enabled",
            "night-light-temperature",
            "night-light-schedule-automatic",
            "night-light-schedule-from",
            "night-light-schedule-to",
        ],
    ) {
        let enabled = switch(
            &group,
            &prefs,
            "night-light-enabled",
            "Night Light",
            "Use warmer colors at night",
        );
        let automatic = switch(
            &group,
            &prefs,
            "night-light-schedule-automatic",
            "Sunset to Sunrise",
            "Follow the local daylight schedule",
        );
        for (key, title) in [
            ("night-light-schedule-from", "Start Time"),
            ("night-light-schedule-to", "End Time"),
        ] {
            let time = adw::SpinRow::with_range(0., 1439., 1.);
            time.set_title(title);
            time.set_numeric(false);
            time.set_wrap(true);
            time.set_update_policy(gtk::SpinButtonUpdatePolicy::IfValid);
            time.connect_output(|spin| {
                let minutes = spin.value().round() as u32;
                spin.set_text(&format!("{:02}:{:02}", minutes / 60, minutes % 60));
                true
            });
            time.connect_input(|spin| Some(parse_time(&spin.text()).ok_or(())));
            prefs
                .bind(key, &time, "value")
                .mapping(|v, _| Some((v.get::<f64>()? * 60.).round().to_value()))
                .set_mapping(|v, _| Some((v.get::<f64>().ok()? / 60.).to_variant()))
                .build();
            let update = gtk::ClosureExpression::new::<bool>(
                [
                    enabled.property_expression("active"),
                    automatic.property_expression("active"),
                ],
                glib::closure_local!(|_: Option<glib::Object>, enabled: bool, automatic: bool| {
                    enabled && !automatic
                }),
            );
            update.bind(&time, "visible", None::<&gtk::Widget>);
            group.add(&time);
        }
        let kelvin = adw::SpinRow::with_range(1000., 10000., 100.);
        kelvin.set_title("Temperature (K)");
        kelvin.set_subtitle("Lower values are warmer");
        prefs
            .bind("night-light-temperature", &kelvin, "value")
            .build();
        group.add(&kelvin);
        reveal(&enabled, &automatic);
        reveal(&enabled, &kelvin);
    }
}

fn parse_time(input: &str) -> Option<f64> {
    let (hour, minute) = input.trim().split_once(':')?;
    let hour = hour.parse::<u32>().ok()?;
    let minute = minute.parse::<u32>().ok()?;
    (hour < 24 && minute < 60).then(|| (hour * 60 + minute) as f64)
}

fn reveal(toggle: &adw::SwitchRow, row: &impl IsA<gtk::Widget>) {
    toggle
        .bind_property("active", row, "visible")
        .sync_create()
        .build();
}

fn power(page: &adw::PreferencesPage) {
    let group = group(page, "Power");
    if let Some(prefs) = settings(&group, "org.gnome.desktop.session", &["idle-delay"]) {
        let mut seconds = vec![60u32, 120, 180, 300, 600, 900, 1800, 3600, 0];
        let current = prefs.uint("idle-delay");
        if !seconds.contains(&current) {
            seconds.push(current);
        }
        let model = gtk::StringList::new(&[]);
        for value in &seconds {
            model.append(&match value {
                0 => "Never".into(),
                60 => "1 minute".into(),
                s if s % 60 == 0 => format!("{} minutes", s / 60),
                s => format!("{s} seconds"),
            });
        }
        let delay = adw::ComboRow::builder()
            .title("Blank Screen After")
            .model(&model)
            .build();
        prefs
            .bind("idle-delay", &delay, "selected")
            .mapping({
                let seconds = seconds.clone();
                move |v, _| {
                    let value = v.get::<u32>()?;
                    let index = seconds
                        .iter()
                        .position(|s| *s == value)
                        .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
                    Some(index.to_value())
                }
            })
            .set_mapping(move |v, _| Some(seconds.get(v.get::<u32>().ok()? as usize)?.to_variant()))
            .build();
        group.add(&delay);
    }
    if let Some(prefs) = settings(
        &group,
        "org.gnome.settings-daemon.plugins.power",
        &["idle-dim", "power-saver-profile-on-low-battery"],
    ) {
        switch(&group, &prefs, "idle-dim", "Dim When Idle", "");
        switch(
            &group,
            &prefs,
            "power-saver-profile-on-low-battery",
            "Power Saver on Low Battery",
            "",
        );
    }
    if let Some(prefs) = settings(
        &group,
        "org.gnome.desktop.interface",
        &["show-battery-percentage"],
    ) {
        switch(
            &group,
            &prefs,
            "show-battery-percentage",
            "Battery Percentage",
            "",
        );
    }
}

fn pointer(page: &adw::PreferencesPage, touchpad: bool) {
    let (title, schema, keys) = if touchpad {
        (
            "Touchpad",
            "org.gnome.desktop.peripherals.touchpad",
            &[
                "speed",
                "natural-scroll",
                "tap-to-click",
                "disable-while-typing",
            ][..],
        )
    } else {
        (
            "Mouse",
            "org.gnome.desktop.peripherals.mouse",
            &["speed", "natural-scroll", "left-handed"][..],
        )
    };
    let group = group(page, title);
    let Some(prefs) = settings(&group, schema, keys) else {
        return;
    };
    let row = adw::ActionRow::builder().title("Pointer Speed").build();
    let speed = gtk::Scale::with_range(gtk::Orientation::Horizontal, -1., 1., 0.05);
    speed.set_width_request(144);
    speed.set_valign(gtk::Align::Center);
    speed.add_mark(0., gtk::PositionType::Bottom, None);
    speed.update_property(&[gtk::accessible::Property::Label(&format!("{title} speed"))]);
    prefs.bind("speed", &speed.adjustment(), "value").build();
    prefs.bind_writable("speed", &speed, "sensitive", false);
    row.add_suffix(&speed);
    group.add(&row);
    switch(
        &group,
        &prefs,
        "natural-scroll",
        "Natural Scrolling",
        "Content moves with your fingers",
    );
    if touchpad {
        switch(&group, &prefs, "tap-to-click", "Tap to Click", "");
        switch(
            &group,
            &prefs,
            "disable-while-typing",
            "Disable While Typing",
            "",
        );
    } else {
        switch(&group, &prefs, "left-handed", "Right Button as Primary", "");
    }
}

fn keyboard(page: &adw::PreferencesPage) {
    let group = group(page, "Keyboard");
    if let Some(prefs) = settings(
        &group,
        "org.gnome.desktop.peripherals.keyboard",
        &[
            "repeat",
            "delay",
            "repeat-interval",
            "remember-numlock-state",
        ],
    ) {
        let enabled = switch(
            &group,
            &prefs,
            "repeat",
            "Repeat Keys",
            "Repeat a key while it’s held down",
        );
        for (key, title, min, max, step) in [
            ("delay", "Initial Delay (ms)", 100., 2000., 50.),
            ("repeat-interval", "Repeat Interval (ms)", 10., 500., 5.),
        ] {
            let time = adw::SpinRow::with_range(min, max, step);
            time.set_title(title);
            prefs.bind(key, &time, "value").build();
            reveal(&enabled, &time);
            group.add(&time);
        }
        switch(
            &group,
            &prefs,
            "remember-numlock-state",
            "Remember Num Lock",
            "",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_light_clock() {
        assert_eq!(parse_time("00:00"), Some(0.));
        assert_eq!(parse_time("23:59"), Some(1439.));
        assert_eq!(parse_time("8:15"), Some(495.));
        for invalid in ["24:00", "12:60", "07", "noon", "4294967295:39"] {
            assert_eq!(parse_time(invalid), None);
        }
    }
}
