//! GTK 4 has no cross-desktop request for "Always on Top". Use the X11
//! window manager protocol when available, and explain the desktop control
//! elsewhere. Never fight the compositor by repeatedly raising the window.
use adw::prelude::*;
use gtk::{accessible::Property, gdk, glib};
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};

pub(super) fn install(window: &adw::ApplicationWindow, header: &adw::HeaderBar) {
    let display = gtk::prelude::WidgetExt::display(window);
    // SAFETY: the type check gates all calls into GDK's X11 backend.
    let supported = display.type_().name() == "GdkX11Display"
        && unsafe {
            gdk_x11_screen_supports_net_wm_hint(
                gdk_x11_display_get_screen(display.as_ptr()),
                c"_NET_WM_STATE_ABOVE".as_ptr(),
            ) != 0
        };
    if !supported {
        let help = a5os_ui::menu_button("view-pin-symbolic", "How to Keep on Top");
        let text = gtk::Label::builder()
            .label("Your desktop controls window stacking. Right-click the title bar or press Alt+Space and choose “Always on Top” if available.")
            .wrap(true).max_width_chars(32)
            .margin_top(10).margin_bottom(10).margin_start(10).margin_end(10).build();
        let popover = gtk::Popover::new();
        popover.set_child(Some(&text));
        help.set_popover(Some(&popover));
        header.pack_start(&help);
        return;
    }
    let pin = gtk::ToggleButton::builder()
        .icon_name("view-pin-symbolic")
        .css_classes(["a5os-icon-button", "flat"])
        .tooltip_text("Always on Top")
        .build();
    pin.update_property(&[Property::Label("Always on Top")]);
    header.pack_start(&pin);
    pin.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |pin| request(&window, pin.is_active())
    ));
    pin.set_active(true);
    window.connect_map(move |window| request(window, pin.is_active()));
}

// Xlib XClientMessageEvent. The XEvent union is 24 longs on both ABIs.
#[repr(C)]
struct Message {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    message_type: c_ulong,
    format: c_int,
    data: [c_long; 5],
    padding: [c_long; 12],
}

#[link(name = "X11")]
unsafe extern "C" {
    fn XSendEvent(
        display: *mut c_void,
        window: c_ulong,
        propagate: c_int,
        mask: c_long,
        event: *mut Message,
    ) -> c_int;
    fn gdk_x11_display_get_screen(display: *mut gdk::ffi::GdkDisplay) -> *mut c_void;
    fn gdk_x11_screen_supports_net_wm_hint(screen: *mut c_void, name: *const c_char) -> c_int;
    fn gdk_x11_display_get_xdisplay(display: *mut gdk::ffi::GdkDisplay) -> *mut c_void;
    fn gdk_x11_display_get_xrootwindow(display: *mut gdk::ffi::GdkDisplay) -> c_ulong;
    fn gdk_x11_surface_get_xid(surface: *mut gdk::ffi::GdkSurface) -> c_ulong;
    fn gdk_x11_get_xatom_by_name_for_display(
        display: *mut gdk::ffi::GdkDisplay,
        name: *const c_char,
    ) -> c_ulong;
}

fn request(window: &adw::ApplicationWindow, above: bool) {
    let Some(surface) = window.surface() else {
        return;
    };
    let display = surface.display();
    // SAFETY: install connects only on GdkX11Display. Both objects remain
    // alive on the GTK thread. XSendEvent copies the message synchronously.
    unsafe {
        let d = display.as_ptr();
        let display = gdk_x11_display_get_xdisplay(d);
        let atom = gdk_x11_get_xatom_by_name_for_display(d, c"_NET_WM_STATE_ABOVE".as_ptr());
        let mut msg = Message {
            kind: 33, // ClientMessage
            serial: 0,
            send_event: 1,
            display,
            window: gdk_x11_surface_get_xid(surface.as_ptr()),
            message_type: gdk_x11_get_xatom_by_name_for_display(d, c"_NET_WM_STATE".as_ptr()),
            format: 32,
            // EWMH: add/remove, first atom, second atom, application source.
            data: [above.into(), atom as c_long, 0, 1, 0],
            padding: [0; 12],
        };
        XSendEvent(
            display,
            gdk_x11_display_get_xrootwindow(d),
            0,
            (1 << 19) | (1 << 20),
            &mut msg,
        );
    }
}
