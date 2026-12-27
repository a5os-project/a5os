use crate::{Edit, Viewer, document};
use adw::prelude::*;
use gtk::{gio, glib};
use std::rc::Rc;

impl Viewer {
    pub fn choose_file(self: &Rc<Self>, export: bool) {
        let window = self.window.upgrade().unwrap();
        let dialog = gtk::FileDialog::new();
        let filter = gtk::FileFilter::new();
        if export {
            let state = self.state.borrow();
            let stem = state.path.file_stem().unwrap_or_default().to_string_lossy();
            let suffix = if state.pages.is_some() {
                format!("Page {}", state.page)
            } else {
                "Copy".into()
            };
            dialog.set_title("Export PNG Copy");
            dialog.set_initial_name(Some(&format!("{stem} – {suffix}.png")));
            if let Some(parent) = state.path.parent() {
                dialog.set_initial_folder(Some(&gio::File::for_path(parent)));
            }
            filter.set_name(Some("PNG Image"));
            filter.add_mime_type("image/png");
        } else {
            dialog.set_title("Open Image or PDF");
            filter.set_name(Some("Images and PDFs"));
            let desktop = include_str!("../data/org.a5os.Preview.desktop");
            let types = desktop
                .lines()
                .find_map(|line| line.strip_prefix("MimeType="))
                .unwrap();
            for mime in types.split_terminator(';') {
                filter.add_mime_type(mime);
            }
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let viewer = self.clone();
        glib::spawn_future_local(async move {
            let result = if export {
                dialog.save_future(Some(&window)).await
            } else {
                dialog.open_future(Some(&window)).await
            };
            match result {
                Ok(file) if export => {
                    let Some(path) = file.path() else {
                        return viewer.error("Choose a local destination.");
                    };
                    let image = viewer.state.borrow().image.clone().unwrap();
                    let hold = window.application().unwrap().hold();
                    viewer.work(
                        move || image.export(&path),
                        move |viewer, ()| {
                            drop(hold);
                            viewer.state.borrow_mut().dirty = false;
                            viewer
                                .overlay
                                .add_toast(adw::Toast::new("PNG copy exported"));
                        },
                    );
                }
                Ok(file) => viewer.open_file(&file),
                Err(error)
                    if error.matches(gtk::DialogError::Dismissed)
                        || error.matches(gtk::DialogError::Cancelled) => {}
                Err(error) => viewer.error(error.message()),
            }
        });
    }

    pub fn resize(self: &Rc<Self>) {
        let window = self.window.upgrade().unwrap();
        let image = self.state.borrow().image.clone().unwrap();
        let ratio = image.height as f64 / image.width as f64;
        let width = gtk::SpinButton::with_range(
            1.,
            (document::MAX_SIDE as f64 / ratio.max(1.)).floor(),
            1.,
        );
        width.set_value(image.width as f64);
        width.set_numeric(true);
        width.set_activates_default(true);
        let dialog = adw::AlertDialog::new(
            Some("Resize Image"),
            Some("Set the width in pixels. The height adjusts to preserve proportions."),
        );
        dialog.set_extra_child(Some(&width));
        dialog.set_focus(Some(&width));
        dialog.add_responses(&[("cancel", "Cancel"), ("resize", "Resize")]);
        dialog.set_response_appearance("resize", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("resize"));
        let viewer = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&window)).await == "resize" {
                width.update();
                viewer.edit(Edit::Resize(width.value_as_int()));
            }
        });
    }

    pub fn show_text(&self, text: String) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dialog = adw::AlertDialog::new(Some("Recognized Text"), None);
        let view = gtk::TextView::builder()
            .editable(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(12)
            .right_margin(12)
            .build();
        view.buffer().set_text(&text);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&view)
            .min_content_height(200)
            .build();
        dialog.set_extra_child(Some(&scroller));
        dialog.add_responses(&[("close", "Close"), ("copy", "Copy Text")]);
        dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&window)).await == "copy" {
                window.clipboard().set_text(&text);
            }
        });
    }

    pub fn confirm_discard(self: &Rc<Self>, next: Option<&str>) {
        let window = self.window.upgrade().unwrap();
        let dialog = adw::AlertDialog::new(
            Some("Discard Changes?"),
            Some("Export a PNG copy to keep your edits. The original file is unchanged."),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("discard", "Discard")]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        let next = next.map(str::to_owned);
        let viewer = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&window)).await == "discard" {
                viewer.state.borrow_mut().dirty = false;
                if let Some(action) = next {
                    viewer.action(&action);
                } else {
                    window.close();
                }
            }
        });
    }
}
