// Snap launchers usually specify an absolute file. Prefer an installed
// desktop-ID icon when available, preserving the original in other themes.
use gtk::{gio, prelude::*};

pub fn resolve(app: &impl IsA<gio::AppInfo>, theme: &gtk::IconTheme) -> Option<gio::Icon> {
    let icon = app.icon()?;
    if let Some(file) = icon.downcast_ref::<gio::FileIcon>()
        && file.file().path().is_some_and(|p| p.starts_with("/snap"))
        && let Some(id) = app.id()
        && let Some(name) = id.strip_suffix(".desktop")
        && theme.has_icon(name)
    {
        return Some(gio::ThemedIcon::new(name).upcast());
    }
    Some(icon)
}
