use gtk::{gdk, glib, prelude::*};

fn texture(bytes: &'static [u8], size: i32) -> gdk::Texture {
    gdk::MemoryTexture::new(
        size,
        size,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &glib::Bytes::from_static(bytes),
        size as usize * 4,
    )
    .upcast()
}

// Cage leaves cursor drawing to GTK. Give Wayland both the texture and
// logical hotspot so scaling the image never moves the click point.
fn pointer(one: &'static [u8], two: &'static [u8], hotspot: (i32, i32)) -> Option<gdk::Cursor> {
    let normal = texture(one, 24);
    let large = texture(two, 48);
    gdk::Cursor::from_callback(
        move |_, _, scale, w, h, x, y| {
            (*w, *h) = (24, 24);
            (*x, *y) = hotspot;
            if scale > 1.0 {
                large.clone()
            } else {
                normal.clone()
            }
        },
        None,
    )
}

pub(super) fn install(window: &gtk::Window, password: &gtk::PasswordEntry, plain: &gtk::Entry) {
    let arrow = pointer(
        include_bytes!(concat!(env!("OUT_DIR"), "/default-24.bgra")),
        include_bytes!(concat!(env!("OUT_DIR"), "/default-48.bgra")),
        include!(concat!(env!("OUT_DIR"), "/default.rs")),
    );
    // GTK stops cursor inheritance at native surfaces. Keep the same
    // fallback during grabs and when focus moves into a popup menu.
    window.connect_realize(glib::clone!(
        #[strong]
        arrow,
        move |window| {
            if let Some(surface) = window.surface() {
                surface.set_cursor(arrow.as_ref());
            }
        }
    ));
    let Some(beam) = pointer(
        include_bytes!(concat!(env!("OUT_DIR"), "/text-24.bgra")),
        include_bytes!(concat!(env!("OUT_DIR"), "/text-48.bgra")),
        include!(concat!(env!("OUT_DIR"), "/text.rs")),
    ) else {
        return;
    };
    for entry in [password.upcast_ref::<gtk::Editable>(), plain.upcast_ref()] {
        if let Some(text) = entry.delegate().and_downcast::<gtk::Text>() {
            install_beam(&text, &beam);
        }
    }
    window.connect_focus_widget_notify(move |window| {
        let Some(focus) = GtkWindowExt::focus(window) else {
            return;
        };
        if let Some(surface) = focus.native().and_then(|native| native.surface()) {
            surface.set_cursor(arrow.as_ref());
        }
        // GTK creates the emoji search field only when its popup opens.
        if let Some(text) = focus.downcast_ref::<gtk::Text>() {
            install_beam(text, &beam);
        }
    });
}

fn install_beam(text: &gtk::Text, beam: &gdk::Cursor) {
    // Replace only GTK's named I-beam. This leaves "none" alone during
    // typing and skips our unnamed cursor on subsequent focus changes.
    let is_default =
        |text: &gtk::Text| text.cursor().and_then(|c| c.name()).as_deref() == Some("text");
    if is_default(text) {
        text.set_cursor(Some(beam));
        let beam = beam.clone();
        text.connect_cursor_notify(move |text| {
            if is_default(text) {
                text.set_cursor(Some(&beam));
            }
        });
    }
}
