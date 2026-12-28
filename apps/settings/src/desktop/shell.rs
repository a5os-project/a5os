//! User overrides for components enabled by the Ubuntu session mode.
//! Leave the personal enabled list and all unrelated extensions alone.
use crate::widgets::{group, settings};
use adw::prelude::*;

const DISABLED: &str = "disabled-extensions";
const COMPONENTS: &[(&str, &str, &str)] = &[
    (
        "panel@a5os",
        "Top Bar",
        "Switch workspaces with the numbered buttons",
    ),
    (
        "controls@a5os",
        "Control Center",
        "Open sound, privacy and system controls with Super+S",
    ),
    (
        "calendar@a5os",
        "Notifications and Calendar",
        "View notifications and your calendar with Super+M",
    ),
    (
        "overview@a5os",
        "Workspace Overview",
        "Preview workspaces and drag windows between them",
    ),
    (
        "switcher@a5os",
        "Window Switcher",
        "Show window previews when pressing Alt+Tab",
    ),
    (
        "osd@a5os",
        "System Overlays",
        "Show levels for sound, microphone and brightness",
    ),
    (
        "power@a5os",
        "Power Menu",
        "Open session and power controls with Super+Escape",
    ),
    (
        "system@a5os",
        "Desktop and Dialogs",
        "Show desktop actions, system prompts and removable drive notifications",
    ),
    (
        "tiling@a5os",
        "Window Tiling",
        "Arrange windows with shortcuts and edge snapping",
    ),
];

pub(super) fn controls(page: &adw::PreferencesPage) {
    let section = group(page, "Desktop Controls");
    section.set_description(Some("Choose which controls are active for this account."));
    let Some(prefs) = settings(&section, "org.gnome.shell", &[DISABLED]) else {
        return;
    };
    for &(uuid, title, detail) in COMPONENTS {
        let row = adw::SwitchRow::builder()
            .title(title)
            .subtitle(detail)
            .build();
        let source = prefs.downgrade();
        prefs
            .bind(DISABLED, &row, "active")
            .mapping(move |v, _| {
                let disabled = v.get::<Vec<String>>()?;
                Some((!disabled.iter().any(|id| id == uuid)).to_value())
            })
            .set_mapping(move |v, _| {
                let mut disabled = source.upgrade()?.get::<Vec<String>>(DISABLED);
                disabled.retain(|id| id != uuid);
                if !v.get::<bool>().ok()? {
                    disabled.push(uuid.to_owned());
                }
                Some(disabled.to_variant())
            })
            .build();
        section.add(&row);
    }
}
