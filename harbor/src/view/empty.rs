//! Artwork for a file view with no visible rows. Reuse the textures while
//! typing a query, even when each keystroke produces another empty result.
use gtk::{gdk, gdk_pixbuf, gio, prelude::*};
use std::sync::LazyLock;

fn illustration(svg: &'static [u8]) -> Option<gdk::Texture> {
    gdk_pixbuf::Pixbuf::from_read(svg)
        .ok()
        .as_ref()
        .map(gdk::Texture::for_pixbuf)
}

static FOLDER: LazyLock<Option<gdk::Texture>> =
    LazyLock::new(|| illustration(include_bytes!("../../data/empty-folder.svg")));
static TRASH: LazyLock<Option<gdk::Texture>> =
    LazyLock::new(|| illustration(include_bytes!("../../data/empty-trash.svg")));
static SEARCH: LazyLock<Option<gdk::Texture>> =
    LazyLock::new(|| illustration(include_bytes!("../../data/no-results.svg")));

pub(super) fn show(status: &adw::StatusPage, folder: Option<&gio::File>, search: bool) {
    let (image, title) = match folder {
        _ if search => (&SEARCH, "No Results"),
        Some(dir) if dir.equal(&gio::File::for_uri("trash:///")) => (&TRASH, "Trash Is Empty"),
        Some(dir) if dir.has_uri_scheme("recent") => (&FOLDER, "No Recent Files"),
        Some(dir) if dir.has_uri_scheme("network") => (&FOLDER, "No Locations Found"),
        None => (&FOLDER, "No Favorites"),
        _ => (&FOLDER, "This Folder Is Empty"),
    };
    status.set_paintable(image.as_ref());
    status.set_title(title);
    status.set_description(search.then_some("Try another name or change the filters."));
}
