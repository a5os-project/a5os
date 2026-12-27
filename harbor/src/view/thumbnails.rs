//! Optional GNOME desktop thumbnails. The factory uses the system thumbnailers
//! and the freedesktop cache. Missing libraries or unsupported types leave the
//! original file icon in place. No file path is interpolated into a command.
use gtk::{gio, glib, prelude::*};

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod native {
    use gtk::{gdk_pixbuf, gio, glib, glib::translate::from_glib_full, prelude::*};
    use libloading::Library;
    use std::{
        ffi::{CString, c_char, c_int},
        ptr,
        sync::OnceLock,
    };

    // libgnome-desktop-4.so.2 uses a 64-bit time_t on supported Linux targets.
    type Object = *mut glib::gobject_ffi::GObject;
    type Text = *const c_char;
    type Image = *mut gdk_pixbuf::ffi::GdkPixbuf;
    type Cancel = *mut gio::ffi::GCancellable;
    type Error = *mut *mut glib::ffi::GError;
    type New = unsafe extern "C" fn(c_int) -> Object;
    type Lookup = unsafe extern "C" fn(Object, Text, i64) -> *mut c_char;
    type Can = unsafe extern "C" fn(Object, Text, Text, i64) -> c_int;
    type Generate = unsafe extern "C" fn(Object, Text, Text, Cancel, Error) -> Image;
    type Save = unsafe extern "C" fn(Object, Image, Text, i64, Cancel, Error) -> c_int;

    pub(super) struct Factory {
        object: glib::Object,
        lookup: Lookup,
        can: Can,
        generate: Generate,
        save: Save,
        _library: Library,
    }

    // SAFETY: GNOME documents these four operations as thread-safe. The
    // factory is created on the main thread and held in a static. No other
    // GObject operations are exposed to workers. The library stays loaded.
    unsafe impl Sync for Factory {}
    unsafe impl Send for Factory {}

    impl Factory {
        pub(super) fn get() -> Option<&'static Self> {
            static FACTORY: OnceLock<Option<Factory>> = OnceLock::new();
            if !gtk::is_initialized_main_thread() {
                return None;
            }
            FACTORY.get_or_init(Self::load).as_ref()
        }

        fn load() -> Option<Self> {
            // SAFETY: symbols and signatures are for this SONAME only. The
            // constructor returns one owned GObject reference (size LARGE).
            unsafe {
                let lib = Library::new("libgnome-desktop-4.so.2").ok()?;
                let new = *lib
                    .get::<New>(b"gnome_desktop_thumbnail_factory_new")
                    .ok()?;
                let lookup = *lib
                    .get::<Lookup>(b"gnome_desktop_thumbnail_factory_lookup")
                    .ok()?;
                let can = *lib
                    .get::<Can>(b"gnome_desktop_thumbnail_factory_can_thumbnail")
                    .ok()?;
                let generate = *lib
                    .get::<Generate>(b"gnome_desktop_thumbnail_factory_generate_thumbnail")
                    .ok()?;
                let save = *lib
                    .get::<Save>(b"gnome_desktop_thumbnail_factory_save_thumbnail")
                    .ok()?;
                let raw = new(1);
                if raw.is_null() {
                    return None;
                }
                Some(Self {
                    object: from_glib_full(raw),
                    lookup,
                    can,
                    generate,
                    save,
                    _library: lib,
                })
            }
        }

        pub(super) fn render(&self, uri: &str, mime: &str, mtime: i64) -> Option<glib::GString> {
            let uri = CString::new(uri).ok()?;
            let mime = CString::new(mime).ok()?;
            let obj = self.object.as_ptr();
            // SAFETY: strings and the factory outlive these synchronous calls.
            // lookup and generate both return owned values. GLib accepts NULL
            // for optional cancellables and error outputs.
            unsafe {
                let lookup = || {
                    let path = (self.lookup)(obj, uri.as_ptr(), mtime);
                    if path.is_null() {
                        None
                    } else {
                        Some(from_glib_full(path))
                    }
                };
                if let Some(path) = lookup() {
                    return Some(path);
                }
                if (self.can)(obj, uri.as_ptr(), mime.as_ptr(), mtime) == 0 {
                    return None;
                }
                let raw = (self.generate)(
                    obj,
                    uri.as_ptr(),
                    mime.as_ptr(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
                if raw.is_null() {
                    return None;
                }
                let image: gdk_pixbuf::Pixbuf = from_glib_full(raw);
                if (self.save)(
                    obj,
                    image.as_ptr(),
                    uri.as_ptr(),
                    mtime,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ) == 0
                {
                    return None;
                }
                lookup()
            }
        }
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub(super) fn enqueue(icon: &gtk::Image, file: &gio::File, size: i32, mime: &str, mtime: i64) {
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
    };
    struct Job {
        icon: glib::WeakRef<gtk::Image>,
        uri: String,
        mime: String,
        size: i32,
        mtime: i64,
    }
    thread_local! {
        static QUEUE:RefCell<VecDeque<Job>>=const {RefCell::new(VecDeque::new())};
        static ACTIVE:Cell<usize>=const {Cell::new(0)};
    }
    let Some(factory) = native::Factory::get() else {
        return;
    };
    QUEUE.with_borrow_mut(|q| {
        if q.len() > 256 {
            q.retain(|job| job.icon.upgrade().is_some());
        }
        q.push_back(Job {
            icon: icon.downgrade(),
            uri: file.uri().to_string(),
            mime: mime.to_owned(),
            size,
            mtime,
        });
    });
    // Avoid launching a thumbnailer per entry in a folder full of documents.
    if ACTIVE.get() >= 2 {
        return;
    }
    ACTIVE.set(ACTIVE.get() + 1);
    glib::spawn_future_local(async move {
        while let Some(job) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
            if job.icon.upgrade().is_none() {
                continue;
            }
            let Job {
                icon,
                uri,
                mime,
                size,
                mtime,
            } = job;
            let result = gio::spawn_blocking(move || factory.render(&uri, &mime, mtime)).await;
            if let Ok(Some(path)) = result
                && let Some(icon) = icon.upgrade()
            {
                super::load_image(&icon, gio::File::for_path(path), size);
            }
        }
        ACTIVE.set(ACTIVE.get() - 1);
    });
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
pub(super) fn enqueue(_: &gtk::Image, _: &gio::File, _: i32, _: &str, _: i64) {}
